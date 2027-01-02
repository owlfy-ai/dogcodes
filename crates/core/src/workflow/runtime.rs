//! One binding per user request, independent of the worker agent selection.
use super::{BotProfile, invalid};
use crate::{
    Core, CoreError,
    commit_summary::{TextError, TextPurpose, run_text_session_typed},
};
use agent_domain::ExecutorRef;
use agent_protocol::workflow::Supervision;
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::VecDeque, sync::Arc, time::Duration};

/// Cross-provider access requires explicit desktop consent. Approved is for
/// replaying a workflow's frozen account list, never a client-supplied profile.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Takeover {
    Off,
    #[default]
    SameProvider,
    Enabled,
    #[serde(skip)]
    Approved(Vec<ExecutorRef>),
}

fn same_account(a: &ExecutorRef, b: &ExecutorRef) -> bool {
    a.provider_id == b.provider_id && a.account_id == b.account_id
}
impl Takeover {
    pub(super) fn is_default(&self) -> bool {
        matches!(self, Self::SameProvider)
    }

    pub(super) fn allows(&self, primary: &ExecutorRef, other: &ExecutorRef) -> bool {
        if let Self::Approved(rows) = self {
            return rows.contains(other);
        }
        other.installation_id.is_some()
            && !same_account(primary, other)
            && match self {
                Self::SameProvider => primary.provider_id == other.provider_id,
                Self::Enabled => true,
                _ => false,
            }
    }
}

const MAX_TAKEOVERS: usize = 32;
pub(super) fn valid_takeovers(policy: &Supervision) -> bool {
    let pool = &policy.takeover_executors;
    pool.len() <= MAX_TAKEOVERS
        && (pool.is_empty() || policy.backup_executor.is_none())
        && pool.iter().enumerate().all(|(i, e)| {
            Takeover::Enabled.allows(&policy.executor, e)
                && !pool[..i].iter().any(|other| same_account(e, other))
        })
}

fn ranked(primary: &ExecutorRef, mut rows: Vec<(ExecutorRef, Option<u8>)>) -> Vec<ExecutorRef> {
    // Keep user-configured order for ties. Unknown quota is usable when
    // a provider does not expose counters. Never try a known exhausted account.
    rows.retain(|(_, remaining)| *remaining != Some(0));
    rows.sort_by_key(|(e, remaining)| (e.provider_id != primary.provider_id, Reverse(*remaining)));
    let mut pool = vec![];
    for (ex, _) in rows {
        if !pool.iter().any(|e| same_account(e, &ex)) {
            pool.push(ex);
        }
        if pool.len() == MAX_TAKEOVERS {
            break;
        }
    }
    pool
}

pub(super) struct OrchestratorRuntime {
    pub executor: ExecutorRef,
    takeover: Takeover,
    remaining: Option<VecDeque<ExecutorRef>>,
    pub(super) model: Option<String>,
    pub(super) thinking: Option<String>,
    pub(super) project_session: Option<driver_api::SessionRequest>,
    pub(super) server: Option<driver_api::AppMcp>,
    /// Shown to the model with every prompt of this turn.
    pub(super) images: Vec<agent_domain::PromptAttachment>,
    pub(super) driver: Arc<dyn driver_api::AgentDriver>,
}

impl Core {
    /// Snapshot identities (not quota) at authorization. An installation
    /// added later is not a participant of this workflow.
    pub(super) async fn takeover_pool(
        &self,
        primary: &ExecutorRef,
        policy: &Takeover,
    ) -> Vec<ExecutorRef> {
        if matches!(policy, Takeover::Off) {
            return vec![];
        }
        let eligible = self
            .orchestrator_candidates()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|e| policy.allows(primary, e))
            .map(|e| (e, None))
            .collect();
        ranked(primary, eligible)
    }

    /// Read each installation once, matching account identity exactly. The
    /// earliest reset is used only when no account can take over right now.
    pub(super) async fn takeover_choices(
        &self,
        primary: &ExecutorRef,
        policy: &Takeover,
    ) -> (Vec<ExecutorRef>, Option<i64>) {
        let eligible = self.takeover_pool(primary, policy).await;
        let installations = eligible
            .iter()
            .filter_map(|e| e.installation_id.as_deref())
            .collect::<std::collections::BTreeSet<_>>();
        let snapshots = futures::future::join_all(installations.into_iter().map(|id| async move {
            tokio::time::timeout(
                Duration::from_millis(1200),
                self.quota_snapshots_for(None, Some(id)),
            )
            .await
            .unwrap_or_default()
        }))
        .await;
        let now = chrono::Utc::now().timestamp_millis();
        let mut earliest = None;
        let rows = eligible
            .into_iter()
            .map(|executor| {
                let snapshot = snapshots
                    .iter()
                    .flatten()
                    .find(|q| {
                        q.provider_id == executor.provider_id.as_str()
                            && q.account_id == executor.account_id
                            && Some(q.installation_id.as_str())
                                == executor.installation_id.as_deref()
                    })
                    .and_then(|q| q.quota.as_ref());
                let left = snapshot.and_then(|q| super::routing::remaining(q, None, now));
                if let Some(q) = snapshot
                    && left == Some(0)
                {
                    // All exhausted windows must reset for this account.
                    let reset = q
                        .windows
                        .iter()
                        .filter(|w| w.scope.is_none() && w.used_percent.is_some_and(|p| p >= 100.0))
                        .filter_map(|w| super::coordinator::reset_time(w.resets_at_unix, now))
                        .max();
                    earliest = earliest.into_iter().chain(reset).min();
                }
                (executor, left)
            })
            .collect();
        (ranked(primary, rows), earliest)
    }

    pub(super) async fn orchestrator_candidates(&self) -> Result<Vec<ExecutorRef>, CoreError> {
        let mut rows = vec![];
        for ex in self.available_execution_candidates().await? {
            if let Ok(a) = self.admit_execution(&ex).await
                && a.execution().driver.supports_orchestrator()
                && a.execution().driver.supports_planning_mcp()
            {
                rows.push(ex);
            }
        }
        Ok(rows)
    }
}

/// Preserve the previous default for existing profiles. Never guess between
/// accounts for the same installation family.
pub(super) fn automatic(rows: &[ExecutorRef]) -> Option<&ExecutorRef> {
    let first = rows
        .iter()
        .find(|e| e.provider_id.as_str() == "claude-code")
        .or_else(|| rows.first())?;
    (rows
        .iter()
        .filter(|e| e.provider_id == first.provider_id)
        .count()
        == 1)
        .then_some(first)
}

impl OrchestratorRuntime {
    pub async fn resolve(core: &Core, profile: &BotProfile) -> Result<Self, CoreError> {
        let executor = match &profile.executor {
            Some(ex) => ex.clone(),
            None => automatic(&core.orchestrator_candidates().await?)
                .cloned()
                .ok_or_else(|| invalid("choose an orchestrator installation"))?,
        };
        let driver = core.admit_execution(&executor).await?.execution().driver;
        if !driver.supports_orchestrator() || !driver.supports_planning_mcp() {
            return Err(invalid("isolated orchestrator unavailable"));
        }
        if let Some(id) = &profile.model {
            let catalog = core
                .cached_model_catalog(&executor, Some(id), None, false)
                .await?;
            if !catalog.models.iter().any(|m| {
                &m.id == id
                    && m.unavailable_reason.is_none()
                    && profile
                        .thinking
                        .as_ref()
                        .is_none_or(|v| m.thinking_options.iter().any(|e| &e.id == v))
            }) {
                return Err(invalid("orchestrator model or effort unavailable"));
            }
        }
        Ok(Self {
            takeover: profile.takeover.clone(),
            remaining: None,
            executor,
            driver,
            project_session: None,
            server: None,
            images: vec![],
            model: profile.model.clone(),
            thinking: profile.thinking.clone(),
        })
    }

    // Memory recall and UI exploration have no durable ticket. Retry only this
    // tool-free inference, never a prior dispatch, click or tool action.
    pub async fn invoke_with_takeover(
        &mut self,
        core: &Core,
        prompt: String,
        system: String,
    ) -> Result<String, CoreError> {
        loop {
            let err = match self
                .invoke(core, prompt.clone(), system.clone(), None, None)
                .await
            {
                Err(err @ CoreError::Driver(driver_api::DriverError::QuotaExhausted { .. })) => err,
                result => return result,
            };
            if !self.take_over(core).await {
                return Err(err);
            }
        }
    }

    pub(super) async fn take_over(&mut self, core: &Core) -> bool {
        if self.remaining.is_none() {
            self.remaining = Some(
                core.takeover_choices(&self.executor, &self.takeover)
                    .await
                    .0
                    .into(),
            );
        }
        let mut remaining = self.remaining.take().unwrap_or_default();
        loop {
            let Some(executor) = remaining.pop_front() else {
                return false;
            };
            // Availability is checked again in case the user disabled
            // an installation between discovery and admission.
            if let Ok(mut next) = Self::resolve(
                core,
                &BotProfile {
                    executor: Some(executor),
                    takeover: Takeover::Off,
                    ..Default::default()
                },
            )
            .await
            {
                next.remaining = Some(remaining);
                next.images = std::mem::take(&mut self.images);
                *self = next;
                return true;
            }
        }
    }

    pub async fn invoke(
        &self,
        core: &Core,
        prompt: String,
        system: String,
        preview: Option<&super::bot::ReplyPreview>,
        resident: Option<&mut Option<crate::auxiliary_session::Session>>,
    ) -> Result<String, CoreError> {
        let execution = core.admit_execution(&self.executor).await?.execution();
        if !Arc::ptr_eq(&execution.driver, &self.driver) {
            return Err(invalid("orchestrator installation changed"));
        }
        Box::pin(run_text_session_typed(
            execution.driver,
            prompt,
            self.model.as_deref(),
            Some(execution.auxiliary_activity.lease(None)),
            TextPurpose::Bot {
                project: self.project_session.clone(),
                server: self.server.clone(),
                system,
                thinking: self.thinking.clone(),
                images: self.images.clone(),
            },
            preview.map(|p| &p.text),
            resident,
        ))
        .await
        .map_err(|e| match e {
            TextError::Quota(resets_at_unix) => {
                CoreError::Driver(driver_api::DriverError::QuotaExhausted { resets_at_unix })
            }
            TextError::Stale => CoreError::Driver(driver_api::DriverError::SessionMissing(
                "expired Bot session".into(),
            )),
            TextError::Incomplete => CoreError::Driver(driver_api::DriverError::Disconnected(
                "incomplete Bot stream".into(),
            )),
            TextError::Other(s) => CoreError::CapabilityUnavailable(s),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takeover_prefers_distinct_accounts_with_capacity_and_deduplicates_installations() {
        let ex = |name: &str, account: &str| ExecutorRef {
            provider_id: agent_domain::ProviderId::parse(name).unwrap(),
            installation_id: Some("local".into()),
            account_id: Some(account.into()),
        };
        let primary = ex("codex", "one");
        let mut duplicate = primary.clone();
        duplicate.installation_id = Some("copy".into());
        let unavailable = ex("codex", "two");
        let low = ex("codex", "three");
        let high = ex("codex", "four");
        let other = ex("claude-code", "one");
        assert!(!Takeover::Enabled.allows(&primary, &duplicate));
        assert!(!Takeover::SameProvider.allows(&primary, &other));
        assert!(Takeover::Enabled.allows(&primary, &other));
        let ranked = ranked(
            &primary,
            vec![
                (other.clone(), Some(100)),
                (unavailable, Some(0)),
                (low.clone(), Some(5)),
                (high.clone(), Some(83)),
                (high.clone(), None),
            ],
        );
        assert_eq!(ranked, vec![high, low, other]);
    }

    #[test]
    fn automatic_preserves_claude_and_never_guesses_between_accounts() {
        let ex = |name: &str, account: &str| ExecutorRef {
            provider_id: agent_domain::ProviderId::parse(name).unwrap(),
            installation_id: None,
            account_id: Some(account.into()),
        };
        let rows = [
            ex("codex", "one"),
            ex("claude-code", "two"),
            ex("claude-code", "three"),
        ];
        assert_eq!(automatic(&[]), None);
        assert_eq!(automatic(&rows[..1]), Some(&rows[0]));
        assert_eq!(automatic(&rows[..2]), Some(&rows[1]));
        assert_eq!(automatic(&rows), None);
        let mut old = serde_json::to_value(BotProfile::default()).unwrap();
        old.as_object_mut().unwrap().remove("thinking");
        assert!(
            serde_json::from_value::<BotProfile>(old)
                .unwrap()
                .thinking
                .is_none()
        );
    }
}
