//! Runs an agent under one of its managed sign-ins.
//!
//! An agent keeps its login in one directory chosen by an environment variable
//! (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`). Wrapping the target makes every process the
//! agent starts, from readiness probes to quota reads, see that account's directory,
//! and hides variables that would otherwise sign it in as someone else.
use crate::{
    OwnedChild,
    target::{ExecutionTarget, ProcessRequest, SharedTarget, TargetExecutable, TerminalChild},
};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// How one agent product selects its sign-in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccountEnvironment {
    /// The variable naming the directory that holds the agent's login and settings.
    pub directory_variable: &'static str,
    /// For an agent that keeps its login outside that directory: the variable naming the
    /// login file, and where in the directory it goes.
    pub login_file: Option<(&'static str, &'static str)>,
    /// Variables the account always sets to the same value, whatever the agent inherits.
    pub fixed: &'static [(&'static str, &'static str)],
    /// Variables that authenticate the agent regardless of that directory.
    pub overriding_credentials: &'static [&'static str],
}

pub const CLAUDE_ACCOUNT: AccountEnvironment = AccountEnvironment {
    directory_variable: "CLAUDE_CONFIG_DIR",
    login_file: None,
    fixed: &[],
    overriding_credentials: &[
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
    ],
};

pub const CODEX_ACCOUNT: AccountEnvironment = AccountEnvironment {
    directory_variable: "CODEX_HOME",
    login_file: None,
    fixed: &[],
    overriding_credentials: &["OPENAI_API_KEY", "CODEX_API_KEY"],
};

/// Grok Build keeps its login in `$GROK_HOME/auth.json`.
pub const GROK_ACCOUNT: AccountEnvironment = AccountEnvironment {
    directory_variable: "GROK_HOME",
    login_file: None,
    fixed: &[],
    overriding_credentials: &["XAI_API_KEY", "GROK_DEPLOYMENT_KEY"],
};

/// `WorkBuddy` is the `CodeBuddy` CLI signed in to a `WorkBuddy` account. The CLI keeps its login
/// in a folder shared by every profile, so a profile of its own needs its own login file too;
/// otherwise `WorkBuddy` would run as whoever `CodeBuddy` is signed in as.
pub const WORKBUDDY_ACCOUNT: AccountEnvironment = AccountEnvironment {
    directory_variable: "CODEBUDDY_CONFIG_DIR",
    login_file: Some(("CODEBUDDY_AUTH_FILE_PATH", "auth/workbuddy.info")),
    fixed: &[("ACC_PRODUCT_CONFIG_V3", WORKBUDDY_PRODUCT)],
    overriding_credentials: &[
        "CODEBUDDY_API_KEY",
        "CODEBUDDY_AUTH_TOKEN",
        "ACC_PRODUCT_CONFIG_PATH",
        "ACC_PRODUCT_CONFIG_V2",
        "ACC_PRODUCT_CONFIG",
    ],
};

/// What makes the CLI `WorkBuddy` rather than `CodeBuddy`: `WorkBuddy`'s service in China, and
/// its login page (`www.workbuddy.cn/login?platform=workbuddy`), as `WorkBuddy`'s own bundled CLI
/// is configured. The CLI merges this over its built-in configuration, ahead of the region's.
pub const WORKBUDDY_PRODUCT: &str = r#"{"networkEnvironment":"internal","endpoint":"https://www.workbuddy.cn","authentication":{"attributes":{"platform":"workbuddy"}}}"#;

/// `WorkBuddy`'s CLI profile, inside the home folder of the machine it runs on.
pub const WORKBUDDY_PROFILE: &str = ".workbuddy-cli";

/// Where `WorkBuddy`'s CLI profile is on the machine that `target` runs processes on.
#[must_use]
pub fn workbuddy_directory(target: &dyn ExecutionTarget) -> Option<PathBuf> {
    let home = target
        .inherited("HOME")
        .or_else(|| target.inherited("USERPROFILE"))
        .filter(|home| !home.is_empty())?;
    Some(Path::new(&home).join(WORKBUDDY_PROFILE))
}

/// The `CodeBuddy` CLI as the `WorkBuddy` agent runs it, in `WorkBuddy`'s own profile. Unchanged
/// when the machine has no home folder to keep that profile in.
#[must_use]
pub fn as_workbuddy(executable: TargetExecutable) -> TargetExecutable {
    match workbuddy_directory(executable.target.as_ref()) {
        Some(directory) => with_account(executable, WORKBUDDY_ACCOUNT, &directory),
        None => executable,
    }
}

/// `file` inside `directory`, spelled with the separator the directory already uses, since
/// a remote machine's paths need not follow this one's.
#[must_use]
pub fn login_file_path(directory: &OsStr, file: &str) -> OsString {
    let separator = match directory.to_str() {
        Some(text) if text.contains('/') => "/",
        Some(text) if text.contains('\\') => "\\",
        _ => std::path::MAIN_SEPARATOR_STR,
    };
    let mut path = directory.to_owned();
    for part in file.split('/') {
        path.push(separator);
        path.push(part);
    }
    path
}

/// The environment a provider's accounts use, for providers that support them.
#[must_use]
pub fn account_environment(provider_id: &str) -> Option<AccountEnvironment> {
    match provider_id {
        "claude-code" => Some(CLAUDE_ACCOUNT),
        "codex" => Some(CODEX_ACCOUNT),
        "grok" => Some(GROK_ACCOUNT),
        _ => None,
    }
}

struct AccountTarget {
    inner: SharedTarget,
    environment: AccountEnvironment,
    directory: OsString,
}

/// What an account does to one variable of the agent's environment.
enum Override {
    Set(OsString),
    Hide,
}

impl AccountTarget {
    fn overrides(&self, name: &str) -> Option<Override> {
        if name == self.environment.directory_variable {
            return Some(Override::Set(self.directory.clone()));
        }
        if let Some((variable, file)) = self.environment.login_file
            && name == variable
        {
            return Some(Override::Set(login_file_path(&self.directory, file)));
        }
        if let Some((_, value)) = self.environment.fixed.iter().find(|(key, _)| *key == name) {
            return Some(Override::Set(OsString::from(value)));
        }
        // Windows variable names are case-insensitive.
        let hidden = self.environment.overriding_credentials.iter().any(|key| {
            if cfg!(windows) {
                key.eq_ignore_ascii_case(name)
            } else {
                *key == name
            }
        });
        hidden.then_some(Override::Hide)
    }
}

impl ExecutionTarget for AccountTarget {
    fn is_local(&self) -> bool {
        self.inner.is_local()
    }
    fn inherited(&self, name: &str) -> Option<OsString> {
        match self.overrides(name) {
            Some(Override::Set(value)) => Some(value),
            Some(Override::Hide) => None,
            None => self.inner.inherited(name),
        }
    }
    fn temp_directory(&self) -> PathBuf {
        self.inner.temp_directory()
    }
    fn spawn(&self, request: ProcessRequest) -> io::Result<OwnedChild> {
        self.inner.spawn(request)
    }
    fn spawn_terminal(
        &self,
        request: ProcessRequest,
        cols: u16,
        rows: u16,
    ) -> io::Result<TerminalChild> {
        self.inner.spawn_terminal(request, cols, rows)
    }
    fn spawn_operation(&self) -> io::Result<OwnedChild> {
        self.inner.spawn_operation()
    }
    fn login_environment(&self) -> BTreeMap<OsString, OsString> {
        let mut environment = self.inner.login_environment();
        environment.retain(|name, _| {
            name.to_str()
                .is_none_or(|name| self.overrides(name).is_none())
        });
        if !environment.is_empty() {
            environment.insert(
                OsString::from(self.environment.directory_variable),
                self.directory.clone(),
            );
            if let Some((variable, file)) = self.environment.login_file {
                environment.insert(
                    OsString::from(variable),
                    login_file_path(&self.directory, file),
                );
            }
            for (variable, value) in self.environment.fixed {
                environment.insert(OsString::from(variable), OsString::from(value));
            }
        }
        environment
    }
    fn app_tool_command(
        &self,
        command: &str,
        args: &[String],
    ) -> io::Result<(String, Vec<String>)> {
        self.inner.app_tool_command(command, args)
    }
    fn shim_program(&self) -> Option<String> {
        self.inner.shim_program()
    }
    fn runs_as_root(&self) -> bool {
        self.inner.runs_as_root()
    }
    fn managed_account(&self) -> bool {
        true
    }
}

/// The same executable, signed in with the account kept in `directory`.
#[must_use]
pub fn with_account(
    executable: TargetExecutable,
    environment: AccountEnvironment,
    directory: &Path,
) -> TargetExecutable {
    TargetExecutable {
        target: Arc::new(AccountTarget {
            inner: executable.target,
            environment,
            directory: OsStr::new(directory).to_owned(),
        }),
        path: executable.path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(BTreeMap<OsString, OsString>);
    impl ExecutionTarget for Fixed {
        fn is_local(&self) -> bool {
            true
        }
        fn inherited(&self, name: &str) -> Option<OsString> {
            self.0.get(OsStr::new(name)).cloned()
        }
        fn temp_directory(&self) -> PathBuf {
            std::env::temp_dir()
        }
        fn spawn(&self, _: ProcessRequest) -> io::Result<OwnedChild> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn login_environment(&self) -> BTreeMap<OsString, OsString> {
            self.0.clone()
        }
    }

    #[test]
    fn the_account_directory_wins_and_overriding_credentials_disappear() {
        let base = Fixed(
            [
                ("CLAUDE_CONFIG_DIR", "/elsewhere"),
                ("ANTHROPIC_API_KEY", "secret"),
                ("PATH", "/bin"),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
        );
        let executable = with_account(
            TargetExecutable::new(Arc::new(base), "/bin/claude"),
            CLAUDE_ACCOUNT,
            Path::new("/accounts/one"),
        );
        let target = &executable.target;
        assert_eq!(
            target.inherited("CLAUDE_CONFIG_DIR"),
            Some("/accounts/one".into())
        );
        assert_eq!(target.inherited("ANTHROPIC_API_KEY"), None);
        assert_eq!(target.inherited("PATH"), Some("/bin".into()));
        let login = target.login_environment();
        assert_eq!(
            login.get(OsStr::new("CLAUDE_CONFIG_DIR")),
            Some(&OsString::from("/accounts/one"))
        );
        assert!(!login.contains_key(OsStr::new("ANTHROPIC_API_KEY")));
        assert_eq!(executable.path, Path::new("/bin/claude"));
    }

    #[test]
    fn workbuddy_signs_in_with_its_own_login_file_in_its_own_profile() {
        let base = Fixed(
            [
                ("HOME", "/home/dev"),
                ("CODEBUDDY_CONFIG_DIR", "/home/dev/.codebuddy"),
                ("CODEBUDDY_AUTH_FILE_PATH", "/elsewhere.info"),
                ("CODEBUDDY_API_KEY", "secret"),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
        );
        let executable = as_workbuddy(TargetExecutable::new(Arc::new(base), "/bin/codebuddy"));
        let target = &executable.target;
        assert_eq!(
            target.inherited("CODEBUDDY_CONFIG_DIR"),
            Some("/home/dev/.workbuddy-cli".into())
        );
        assert_eq!(
            target.inherited("CODEBUDDY_AUTH_FILE_PATH"),
            Some("/home/dev/.workbuddy-cli/auth/workbuddy.info".into())
        );
        assert_eq!(target.inherited("CODEBUDDY_API_KEY"), None);
        assert_eq!(
            target.inherited("ACC_PRODUCT_CONFIG_V3"),
            Some(WORKBUDDY_PRODUCT.into())
        );
        assert!(WORKBUDDY_PRODUCT.contains(r#""endpoint":"https://www.workbuddy.cn""#));
        assert!(WORKBUDDY_PRODUCT.contains(r#""platform":"workbuddy""#));
        let login = target.login_environment();
        assert_eq!(
            login.get(OsStr::new("CODEBUDDY_AUTH_FILE_PATH")),
            Some(&OsString::from(
                "/home/dev/.workbuddy-cli/auth/workbuddy.info"
            ))
        );
    }

    #[test]
    fn a_login_file_follows_the_separator_of_its_directory() {
        assert_eq!(
            login_file_path(
                OsStr::new(r"C:\Users\dev\.workbuddy-cli"),
                "auth/workbuddy.info"
            ),
            OsString::from(r"C:\Users\dev\.workbuddy-cli\auth\workbuddy.info")
        );
    }
}
