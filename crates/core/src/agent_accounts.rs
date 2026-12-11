//! Extra sign-ins of an agent product, using the canonical event/ack transaction.
//!
//! The document only names accounts. Each account's native config directory is derived
//! from its IDs by the service, so a client can never point an agent at an arbitrary path.
use crate::{Core, CoreError};
use agent_protocol::{
    ActorRef, AgentAccount, AgentAccounts, AgentAccountsSnapshot, CommandEnvelope, CoreCommand,
};
use async_trait::async_trait;
use driver_api::{DriverError, QuotaProvider, QuotaSnapshot};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

pub const STREAM_ID: &str = "preferences.agent_accounts";
pub const EVENT_TYPE: &str = "preferences.agent_accounts.updated";

/// Agents whose sign-in lives in one directory chosen by an environment variable.
pub const SUPPORTED_PROVIDERS: &[&str] = &["claude-code", "codex", "grok"];
const MAX_ACCOUNTS: usize = 64;
const MAX_LABEL_CHARS: usize = 64;

impl Core {
    pub async fn agent_accounts(&self) -> Result<AgentAccountsSnapshot, CoreError> {
        Ok(self.repository.agent_accounts().await?)
    }

    /// Removed accounts stop taking new work at once; running sessions end on their own.
    pub(crate) async fn retire_removed_accounts(&self, accounts: &AgentAccounts) {
        let kept = accounts
            .accounts
            .iter()
            .map(|account| account.account_id.as_str())
            .collect::<BTreeSet<_>>();
        let stays = |executor: &agent_domain::ExecutorRef| {
            executor
                .account_id
                .as_deref()
                .is_none_or(|account| kept.contains(account))
        };
        self.drivers
            .write()
            .await
            .retain(|executor, _| stays(executor));
        self.quota_providers
            .write()
            .await
            .retain(|executor, _| stays(executor));
    }
}

/// How long an account nobody is working in keeps its last reading. Each read of a
/// Claude account starts its CLI, and its usage service rate-limits eagerly.
pub const IDLE_ACCOUNT_QUOTA_TTL: Duration = Duration::from_mins(5);
const IDLE_ACCOUNT_FAILURE_TTL: Duration = Duration::from_mins(1);

/// Reads a managed account's quota at an idle pace unless a conversation is using it
/// (a native session is named) or the person asked for a fresh reading.
pub struct IdleAccountQuota {
    inner: Arc<dyn QuotaProvider>,
    last: Mutex<Option<(Instant, Result<QuotaSnapshot, DriverError>)>>,
}

impl IdleAccountQuota {
    #[must_use]
    pub fn new(inner: Arc<dyn QuotaProvider>) -> Self {
        Self {
            inner,
            last: Mutex::new(None),
        }
    }
}

#[async_trait]
impl QuotaProvider for IdleAccountQuota {
    fn executor(&self) -> &agent_domain::ExecutorRef {
        self.inner.executor()
    }

    async fn read_quota(
        &self,
        native_session_id: Option<&str>,
    ) -> Result<QuotaSnapshot, DriverError> {
        self.read_quota_with_refresh(native_session_id, false).await
    }

    async fn read_session_usage(
        &self,
        native_session_id: &str,
    ) -> Option<driver_api::usage::SessionUsageSnapshot> {
        self.inner.read_session_usage(native_session_id).await
    }

    async fn read_quota_with_refresh(
        &self,
        native_session_id: Option<&str>,
        force: bool,
    ) -> Result<QuotaSnapshot, DriverError> {
        let mut last = self.last.lock().await;
        if !force
            && native_session_id.is_none()
            && let Some((at, result)) = last.as_ref()
        {
            let ttl = if result.is_ok() {
                IDLE_ACCOUNT_QUOTA_TTL
            } else {
                IDLE_ACCOUNT_FAILURE_TTL
            };
            if at.elapsed() < ttl {
                return result.clone();
            }
        }
        let result = self
            .inner
            .read_quota_with_refresh(native_session_id, force)
            .await;
        // A session-scoped reading carries that conversation's context; keep only account data.
        if native_session_id.is_none() {
            *last = Some((Instant::now(), result.clone()));
        }
        result
    }
}

/// `acc_` and 32 lowercase hex digits: safe as a path segment and a session key suffix.
#[must_use]
pub fn is_account_id(value: &str) -> bool {
    value.strip_prefix("acc_").is_some_and(|hex| {
        hex.len() == 32
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

#[must_use]
pub fn supports_accounts(provider_id: &str) -> bool {
    SUPPORTED_PROVIDERS.contains(&provider_id)
}

fn valid_account(account: &AgentAccount) -> bool {
    is_account_id(&account.account_id)
        && supports_accounts(&account.provider_id)
        && account.label.as_deref().is_none_or(|label| {
            !label.trim().is_empty()
                && label.chars().count() <= MAX_LABEL_CHARS
                && !label.chars().any(char::is_control)
        })
}

pub(crate) fn validate(
    accounts: &AgentAccounts,
    envelope: &CommandEnvelope<CoreCommand>,
) -> Result<(), CoreError> {
    if envelope.actor != ActorRef::LocalUser {
        return Err(CoreError::InvalidArgument(
            "Agent accounts require an authenticated local user".into(),
        ));
    }
    if envelope.expected_stream_version.is_none() {
        return Err(CoreError::InvalidArgument(
            "Agent accounts require the revision they replace".into(),
        ));
    }
    let ids = accounts
        .accounts
        .iter()
        .map(|account| account.account_id.as_str())
        .collect::<BTreeSet<_>>();
    if accounts.accounts.len() > MAX_ACCOUNTS
        || ids.len() != accounts.accounts.len()
        || !accounts.accounts.iter().all(valid_account)
    {
        return Err(CoreError::InvalidArgument(
            "Agent accounts are invalid".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, provider: &str, label: Option<&str>) -> AgentAccount {
        AgentAccount {
            account_id: id.into(),
            provider_id: provider.into(),
            label: label.map(str::to_owned),
        }
    }

    fn envelope(accounts: AgentAccounts) -> CommandEnvelope<CoreCommand> {
        let mut envelope = CommandEnvelope::local(CoreCommand::SetAgentAccounts(accounts));
        envelope.expected_stream_version = Some(0);
        envelope
    }

    struct Counting(agent_domain::ExecutorRef, std::sync::atomic::AtomicUsize);
    #[async_trait]
    impl QuotaProvider for Counting {
        fn executor(&self) -> &agent_domain::ExecutorRef {
            &self.0
        }
        async fn read_quota(&self, _: Option<&str>) -> Result<QuotaSnapshot, DriverError> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(QuotaSnapshot::default())
        }
    }

    #[tokio::test]
    async fn idle_accounts_are_read_at_an_idle_pace_unless_in_use_or_forced() {
        let inner = Arc::new(Counting(
            agent_domain::ExecutorRef {
                provider_id: agent_domain::ProviderId::parse("codex").unwrap(),
                installation_id: Some("ins".into()),
                account_id: Some("acc_0123456789abcdef0123456789abcdef".into()),
            },
            0.into(),
        ));
        let idle = IdleAccountQuota::new(inner.clone());
        let reads = || inner.1.load(std::sync::atomic::Ordering::SeqCst);
        idle.read_quota(None).await.unwrap();
        idle.read_quota(None).await.unwrap();
        assert_eq!(reads(), 1);
        idle.read_quota(Some("native")).await.unwrap();
        assert_eq!(reads(), 2);
        idle.read_quota_with_refresh(None, true).await.unwrap();
        assert_eq!(reads(), 3);
        idle.read_quota(None).await.unwrap();
        assert_eq!(reads(), 3);
        assert_eq!(idle.executor(), inner.executor());
    }

    #[test]
    fn account_ids_are_path_safe() {
        assert!(is_account_id("acc_0123456789abcdef0123456789abcdef"));
        for bad in [
            "acc_0123456789ABCDEF0123456789abcdef",
            "acc_../../0123456789abcdef0123456789",
            "0123456789abcdef0123456789abcdef",
            "acc_0123",
        ] {
            assert!(!is_account_id(bad), "{bad}");
        }
    }

    #[test]
    fn rejects_duplicates_unsupported_agents_and_bad_labels() {
        let id = "acc_0123456789abcdef0123456789abcdef";
        let ok = AgentAccounts {
            accounts: vec![account(id, "codex", Some("Work"))],
        };
        validate(&ok, &envelope(ok.clone())).unwrap();
        for bad in [
            vec![account(id, "codex", None), account(id, "claude-code", None)],
            vec![account(id, "opencode", None)],
            vec![account(id, "codex", Some("  "))],
            vec![account(id, "codex", Some("a\nb"))],
        ] {
            let accounts = AgentAccounts { accounts: bad };
            assert!(validate(&accounts, &envelope(accounts.clone())).is_err());
        }
        let mut unversioned = envelope(ok.clone());
        unversioned.expected_stream_version = None;
        assert!(validate(&ok, &unversioned).is_err());
    }
}
