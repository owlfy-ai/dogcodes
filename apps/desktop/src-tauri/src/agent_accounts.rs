//! Where each managed agent account keeps its sign-in, and what it is signed in as.
//!
//! An account is a native config directory under this app's data directory:
//! `agent-accounts/<provider>/<account>/home`, used as `CLAUDE_CONFIG_DIR` or
//! `CODEX_HOME`. The path comes from validated IDs only, so a client can never point
//! an agent at a directory of its choosing. A marker file names the owning account;
//! nothing is created inside or removed from a directory whose marker disagrees.
use agent_core::agent_accounts::{is_account_id, supports_accounts};
use agent_protocol::AgentAccounts;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const ROOT: &str = "agent-accounts";
const MARKER: &str = ".dogcodes-account";

static DATA_DIRECTORY: OnceLock<PathBuf> = OnceLock::new();

/// Called once per process with the app data directory the service also uses.
pub(crate) fn install(data_directory: &Path) {
    let _ = DATA_DIRECTORY.set(data_directory.to_owned());
}

fn root() -> Option<PathBuf> {
    DATA_DIRECTORY.get().map(|directory| directory.join(ROOT))
}

/// The account's native config directory. It is not created here.
pub(crate) fn home(provider_id: &str, account_id: &str) -> Option<PathBuf> {
    if !supports_accounts(provider_id) || !is_account_id(account_id) {
        return None;
    }
    Some(root()?.join(provider_id).join(account_id).join("home"))
}

fn owned_by(account_directory: &Path, account_id: &str) -> bool {
    fs::read_to_string(account_directory.join(MARKER))
        .is_ok_and(|marker| marker.trim() == account_id)
}

/// Create the account's directory, private to this user, and share the person's own
/// agent settings with it. Sign-in state stays separate.
pub(crate) fn ensure_home(provider_id: &str, account_id: &str) -> io::Result<PathBuf> {
    let home = home(provider_id, account_id).ok_or(io::ErrorKind::InvalidInput)?;
    let account_directory = home.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if account_directory.exists() {
        if !owned_by(account_directory, account_id) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "account directory has another owner",
            ));
        }
    } else {
        create_private_directory(account_directory)?;
        fs::write(account_directory.join(MARKER), format!("{account_id}\n"))?;
    }
    if !home.exists() {
        create_private_directory(&home)?;
    }
    share_settings(provider_id, &home);
    Ok(home)
}

fn create_private_directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Settings, instructions and extensions from the person's own agent directory. Login
/// state, history and caches are deliberately absent.
fn shared_entries(provider_id: &str) -> &'static [&'static str] {
    match provider_id {
        "claude-code" => &[
            "settings.json",
            "CLAUDE.md",
            "agents",
            "commands",
            "skills",
            "plugins",
            "hooks",
            "output-styles",
        ],
        "codex" => &["config.toml", "AGENTS.md", "prompts", "skills", "rules"],
        "grok" => &["config.toml", "AGENTS.md", "skills", "hooks", "vendor"],
        _ => &[],
    }
}

fn user_agent_directory(provider_id: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    match provider_id {
        "claude-code" => Some(home.join(".claude")),
        "codex" => Some(home.join(".codex")),
        "grok" => Some(home.join(".grok")),
        _ => None,
    }
}

/// Link what is missing; an entry the account already has is its own and stays.
fn share_settings(provider_id: &str, home: &Path) {
    let Some(source) = user_agent_directory(provider_id) else {
        return;
    };
    for name in shared_entries(provider_id) {
        let from = source.join(name);
        let to = home.join(name);
        if !from.exists() || fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(&from, &to);
        // Windows symlinks need extra rights; give files a copy and leave folders out.
        #[cfg(windows)]
        if from.is_file() {
            let _ = fs::copy(&from, &to);
        }
    }
}

/// Remove directories of accounts no longer listed. Only called with a list that was
/// actually read, so an unavailable store never deletes anyone's sign-in.
pub(crate) fn remove_unlisted(accounts: &AgentAccounts) {
    if let Some(root) = root() {
        remove_unlisted_under(&root, accounts);
    }
}

fn remove_unlisted_under(root: &Path, accounts: &AgentAccounts) {
    let listed = accounts
        .accounts
        .iter()
        .map(|account| (account.provider_id.as_str(), account.account_id.as_str()))
        .collect::<BTreeSet<_>>();
    for provider in agent_core::agent_accounts::SUPPORTED_PROVIDERS {
        let Ok(entries) = fs::read_dir(root.join(provider)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(account_id) = name.to_str() else {
                continue;
            };
            let directory = entry.path();
            if !is_account_id(account_id)
                || listed.contains(&(*provider, account_id))
                || !owned_by(&directory, account_id)
                || entry.file_type().is_ok_and(|kind| kind.is_symlink())
            {
                continue;
            }
            forget_keychain_login(provider, &directory.join("home"));
            let _ = fs::remove_dir_all(&directory);
        }
    }
}

/// Claude Code on macOS keeps a config directory's login in a Keychain item named after
/// the directory; removing the directory alone would leave that credential behind.
#[cfg(target_os = "macos")]
fn forget_keychain_login(provider_id: &str, home: &Path) {
    if provider_id != "claude-code" {
        return;
    }
    let service = claude_keychain_service(home);
    let _ = std::process::Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-s", &service])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(not(target_os = "macos"))]
fn forget_keychain_login(_provider_id: &str, _home: &Path) {}

/// Claude Code 2.1+: `Claude Code-credentials-` and the first 8 hex digits of the
/// SHA-256 of the configured directory, exactly as the variable spells it.
#[cfg(any(target_os = "macos", test))]
fn claude_keychain_service(home: &Path) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(home.to_string_lossy().as_bytes());
    format!("Claude Code-credentials-{}", &hex::encode(digest)[..8])
}

/// Start an execution driver for each signed-in account of `installation`, alongside the
/// one for the agent's own login. An account that is not signed in starts nothing; it
/// becomes available after its login and the next refresh. Already running accounts
/// keep their driver, and so their live sessions, unless `replace` is set (re-login).
pub(crate) async fn register_account_drivers(
    core: &std::sync::Arc<agent_core::Core>,
    installation: &agent_protocol::InstallationSummary,
    replace: bool,
) {
    let Some(environment) = agent_runtime::account_environment(&installation.provider_id) else {
        return;
    };
    if installation.target_id.is_some() {
        return;
    }
    let Ok(snapshot) = core.agent_accounts().await else {
        return;
    };
    remove_unlisted(&snapshot.accounts);
    let registered = core.registered_executors().await;
    let accounts = snapshot
        .accounts
        .accounts
        .into_iter()
        .filter(|account| account.provider_id == installation.provider_id)
        .filter(|account| {
            replace
                || !registered.iter().any(|executor| {
                    executor.account_id.as_deref() == Some(account.account_id.as_str())
                        && executor.installation_id.as_deref()
                            == Some(installation.installation_id.as_str())
                })
        });
    let starts = accounts.filter_map(|account| {
        let home = ensure_home(&account.provider_id, &account.account_id).ok()?;
        identity(&account.provider_id, &home)?;
        Some(start_account_driver(
            installation,
            environment,
            account.account_id,
            home,
        ))
    });
    for driver in futures_util::future::join_all(starts)
        .await
        .into_iter()
        .flatten()
    {
        core.register_driver(driver.0.clone()).await;
        core.warm_agent_catalogs(driver.0.executor()).await;
        core.register_quota_provider(std::sync::Arc::new(
            agent_core::agent_accounts::IdleAccountQuota::new(driver.1),
        ))
        .await;
    }
}

type AccountDriver = (
    std::sync::Arc<dyn driver_api::AgentDriver>,
    std::sync::Arc<dyn driver_api::QuotaProvider>,
);

async fn start_account_driver(
    installation: &agent_protocol::InstallationSummary,
    environment: agent_runtime::AccountEnvironment,
    account_id: String,
    home: PathBuf,
) -> Option<AccountDriver> {
    let executable = agent_runtime::TargetExecutable::local(&installation.executable);
    match installation.provider_id.as_str() {
        "codex" => {
            let driver = codex_driver::CodexDriver::connect_ready(
                agent_runtime::with_account(executable, environment, &home),
                installation.installation_id.to_string(),
                installation.version.clone()?,
            )
            .await
            .ok()?
            .with_account_id(Some(account_id));
            let driver = std::sync::Arc::new(driver);
            Some((driver.clone(), driver))
        }
        "claude-code" => {
            let driver = claude_driver::ClaudeDriver::connect_ready_as(
                &installation.provider_id,
                installation.installation_id.as_str(),
                executable,
                installation.version.clone(),
                driver_api::SessionResumeCapability::Supported,
                Some((account_id, &home)),
            )
            .await
            .ok()?;
            let driver = std::sync::Arc::new(driver);
            Some((driver.clone(), driver))
        }
        "grok" => {
            let launch = acp_driver::AcpLaunch {
                executable: agent_runtime::with_account(executable, environment, &home),
                args: launch_args(&installation.provider_id),
            };
            let driver = acp_driver::AcpDriver::connect_ready(
                &installation.provider_id,
                installation.installation_id.as_str(),
                launch,
                installation.version.clone(),
            )
            .await
            .ok()?
            .with_account_id(Some(account_id));
            let driver = std::sync::Arc::new(driver);
            Some((driver.clone(), driver))
        }
        _ => None,
    }
}

/// The arguments that start the agent's ACP server, from its built-in manifest.
fn launch_args(provider_id: &str) -> Vec<String> {
    crate::BUILTIN_AGENT_MANIFESTS
        .iter()
        .filter_map(|source| agent_registry::ProviderManifest::parse_toml(source).ok())
        .find(|manifest| manifest.id.as_str() == provider_id)
        .map(|manifest| manifest.discovery.launch_args)
        .unwrap_or_default()
}

/// The accounts as the agent page shows them: the saved list, who each one is signed in
/// as, and whether it can take work now.
#[derive(Clone, Debug, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccountsView {
    pub revision: u64,
    pub accounts: Vec<AgentAccountView>,
    /// Who each agent's own login (not a managed account) is signed in as, so menus can
    /// tell it apart from the managed accounts of the same agent.
    #[serde(default)]
    pub default_logins: Vec<DefaultLoginView>,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultLoginView {
    pub provider_id: String,
    pub email: Option<String>,
    pub organization: Option<String>,
    pub plan: Option<String>,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccountView {
    pub account_id: String,
    pub provider_id: String,
    pub label: Option<String>,
    pub email: Option<String>,
    pub organization: Option<String>,
    pub plan: Option<String>,
    /// A login was found in the account's directory.
    pub signed_in: bool,
    /// An execution driver runs for it, so conversations and quota can use it.
    pub ready: bool,
}

pub(crate) async fn view(core: &agent_core::Core) -> Result<AgentAccountsView, String> {
    let snapshot = core.agent_accounts().await.map_err(|e| e.to_string())?;
    let registered = core.registered_executors().await;
    let accounts = snapshot
        .accounts
        .accounts
        .into_iter()
        .map(|account| {
            let identity = home(&account.provider_id, &account.account_id)
                .and_then(|home| identity(&account.provider_id, &home));
            let ready = registered
                .iter()
                .any(|executor| executor.account_id.as_deref() == Some(&account.account_id));
            let identity_known = identity.is_some();
            let identity = identity.unwrap_or_default();
            AgentAccountView {
                ready,
                signed_in: identity_known,
                email: identity.email,
                organization: identity.organization,
                plan: identity.plan,
                account_id: account.account_id,
                provider_id: account.provider_id,
                label: account.label,
            }
        })
        .collect();
    let default_logins = ["claude-code", "codex", "grok"]
        .into_iter()
        .filter_map(|provider_id| {
            let identity = default_identity(provider_id)?;
            Some(DefaultLoginView {
                provider_id: provider_id.to_owned(),
                email: identity.email,
                organization: identity.organization,
                plan: identity.plan,
            })
        })
        .collect();
    Ok(AgentAccountsView {
        revision: snapshot.revision,
        accounts,
        default_logins,
    })
}

/// Who the agent's own login is signed in as, read where the agent itself keeps it:
/// Claude Code's `.claude.json` in its config directory or the home directory, and
/// Codex's `auth.json` in `CODEX_HOME` or `~/.codex`.
fn default_identity(provider_id: &str) -> Option<AccountIdentity> {
    let custom = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let user_home = || {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
    };
    let home = match provider_id {
        "claude-code" => custom("CLAUDE_CONFIG_DIR").or_else(user_home)?,
        "codex" => custom("CODEX_HOME").or_else(|| Some(user_home()?.join(".codex")))?,
        "grok" => custom("GROK_HOME").or_else(|| Some(user_home()?.join(".grok")))?,
        _ => return None,
    };
    identity(provider_id, &home)
}

/// After an account is added, signed in or removed. `replace` restarts running
/// accounts too, so a new login takes the place of the old one.
pub(crate) async fn refresh(
    core: &std::sync::Arc<agent_core::Core>,
    provider_id: &str,
    replace: bool,
) -> Result<AgentAccountsView, String> {
    let snapshot = core.bootstrap().await.map_err(|e| e.to_string())?;
    for installation in snapshot.installations.iter().filter(|installation| {
        installation.target_id.is_none()
            && installation.provider_id == provider_id
            && installation.status != agent_protocol::InstallationStatus::UnsupportedVersion
    }) {
        register_account_drivers(core, installation, replace).await;
    }
    view(core).await
}

/// Who an account is signed in as, read from its own directory. Never a credential.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountIdentity {
    pub email: Option<String>,
    pub organization: Option<String>,
    pub plan: Option<String>,
}

pub(crate) fn identity(provider_id: &str, home: &Path) -> Option<AccountIdentity> {
    match provider_id {
        "claude-code" => claude_identity(home),
        "codex" => codex_identity(home),
        "grok" => grok_identity(home),
        _ => None,
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    // Settings and auth files are small; refuse anything that is not.
    (bytes.len() <= 8 * 1024 * 1024)
        .then(|| serde_json::from_slice(&bytes).ok())
        .flatten()
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn claude_identity(home: &Path) -> Option<AccountIdentity> {
    let state = read_json(&home.join(".claude.json"))?;
    let account = state.get("oauthAccount")?;
    Some(AccountIdentity {
        email: text(&account["emailAddress"]),
        organization: text(&account["organizationName"]),
        plan: None,
    })
    .filter(|identity| identity.email.is_some())
}

fn codex_identity(home: &Path) -> Option<AccountIdentity> {
    use base64::Engine;
    let auth = read_json(&home.join("auth.json"))?;
    let token = auth["tokens"]["id_token"].as_str()?;
    let payload = token.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload.trim_end_matches('='))
            .ok()?,
    )
    .ok()?;
    let openai = &claims["https://api.openai.com/auth"];
    Some(AccountIdentity {
        email: text(&claims["email"]),
        organization: None,
        plan: text(&openai["chatgpt_plan_type"]),
    })
    .filter(|identity| identity.email.is_some())
}

/// `auth.json` maps each sign-in (`<issuer>::<id>`) to its session; any one with an
/// email names the account.
fn grok_identity(home: &Path) -> Option<AccountIdentity> {
    let auth = read_json(&home.join("auth.json"))?;
    auth.as_object()?
        .values()
        .find_map(|login| text(&login["email"]))
        .map(|email| AccountIdentity {
            email: Some(email),
            organization: None,
            plan: None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_protocol::AgentAccount;

    const ID: &str = "acc_0123456789abcdef0123456789abcdef";

    #[test]
    fn homes_come_only_from_valid_ids() {
        install(Path::new("/data"));
        assert_eq!(
            home("codex", ID),
            Some(PathBuf::from(format!(
                "/data/agent-accounts/codex/{ID}/home"
            )))
        );
        assert_eq!(home("codex", "acc_../x"), None);
        assert_eq!(home("opencode", ID), None);
    }

    #[test]
    fn reads_who_each_agent_is_signed_in_as() {
        use base64::Engine;
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            directory.path().join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"a@example.com","organizationName":"Team"}}"#,
        )
        .unwrap();
        let claude = identity("claude-code", directory.path()).unwrap();
        assert_eq!(claude.email.as_deref(), Some("a@example.com"));
        assert_eq!(claude.organization.as_deref(), Some("Team"));

        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            br#"{"email":"b@example.com","https://api.openai.com/auth":{"chatgpt_plan_type":"plus"}}"#,
        );
        fs::write(
            directory.path().join("auth.json"),
            format!(r#"{{"tokens":{{"id_token":"h.{claims}.s"}}}}"#),
        )
        .unwrap();
        let codex = identity("codex", directory.path()).unwrap();
        assert_eq!(codex.email.as_deref(), Some("b@example.com"));
        assert_eq!(codex.plan.as_deref(), Some("plus"));

        fs::write(
            directory.path().join("auth.json"),
            r#"{"https://auth.x.ai::id":{"key":"fixture","email":"c@example.com"}}"#,
        )
        .unwrap();
        let grok = identity("grok", directory.path()).unwrap();
        assert_eq!(grok.email.as_deref(), Some("c@example.com"));
        fs::write(
            directory.path().join("auth.json"),
            r#"{"https://auth.x.ai::id":{"key":"fixture"}}"#,
        )
        .unwrap();
        assert!(identity("grok", directory.path()).is_none());
    }

    #[test]
    fn keychain_names_follow_claude_code() {
        let service = claude_keychain_service(Path::new("/tmp/x"));
        assert!(service.starts_with("Claude Code-credentials-"));
        assert_eq!(service.len(), "Claude Code-credentials-".len() + 8);
    }

    #[test]
    fn only_owned_unlisted_directories_are_removed() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join(ROOT).join("codex");
        let kept = root.join(ID);
        let gone = root.join("acc_ffffffffffffffffffffffffffffffff");
        let foreign = root.join("acc_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee");
        for (directory, marker) in [
            (&kept, ID),
            (&gone, "acc_ffffffffffffffffffffffffffffffff"),
            (&foreign, "someone-else"),
        ] {
            fs::create_dir_all(directory.join("home")).unwrap();
            fs::write(directory.join(MARKER), marker).unwrap();
        }
        let accounts = AgentAccounts {
            accounts: vec![AgentAccount {
                account_id: ID.into(),
                provider_id: "codex".into(),
                label: None,
            }],
        };
        remove_unlisted_under(&data.path().join(ROOT), &accounts);
        assert!(kept.exists());
        assert!(!gone.exists());
        assert!(foreign.exists());
    }
}
