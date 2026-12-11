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
    /// Variables that authenticate the agent regardless of that directory.
    pub overriding_credentials: &'static [&'static str],
}

pub const CLAUDE_ACCOUNT: AccountEnvironment = AccountEnvironment {
    directory_variable: "CLAUDE_CONFIG_DIR",
    overriding_credentials: &[
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
    ],
};

pub const CODEX_ACCOUNT: AccountEnvironment = AccountEnvironment {
    directory_variable: "CODEX_HOME",
    overriding_credentials: &["OPENAI_API_KEY", "CODEX_API_KEY"],
};

/// Grok Build keeps its login in `$GROK_HOME/auth.json`.
pub const GROK_ACCOUNT: AccountEnvironment = AccountEnvironment {
    directory_variable: "GROK_HOME",
    overriding_credentials: &["XAI_API_KEY", "GROK_DEPLOYMENT_KEY"],
};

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
}
