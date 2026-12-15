//! Open authentication in the user's native client, never in a background probe.
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
enum LoginTarget {
    App(PathBuf),
    Cli(PathBuf, &'static [&'static str]),
    /// A CLI the desktop app bundles as a Node script, run by the app's own
    /// Electron binary in node mode: (Electron executable, script, arguments).
    NodeScript(PathBuf, PathBuf, &'static [&'static str]),
    /// The vendor's official install command, run in a terminal so the user sees it work.
    Install(String),
}

/// The CLI script a desktop app bundles, from the provider's built-in manifest.
/// `None` for a standalone CLI that runs directly.
fn bundled_script(provider: &str, executable: &Path) -> Option<PathBuf> {
    let manifest = crate::BUILTIN_AGENT_MANIFESTS
        .iter()
        .filter_map(|source| agent_registry::ProviderManifest::parse_toml(source).ok())
        .find(|manifest| manifest.id.as_str() == provider)?;
    manifest.bundled_script_for(executable)
}

fn login_target(
    provider: &str,
    executable: &Path,
    home: Option<&Path>,
) -> Result<LoginTarget, String> {
    let args: &[&str] = match provider {
        "codex" | "grok" | "kimi" | "muse" | "kiro" | "qoder" | "qoder-cn" | "minimax-code" => {
            &["login"]
        }
        "claude-code" | "opencode" => &["auth", "login"],
        "antigravity" | "zcode" | "codebuddy" | "workbuddy" | "pi" | "deepseek-harness" => &[],
        _ => return Err("backendText.mb577082e".into()),
    };
    if !executable.is_absolute() || !executable.is_file() {
        return Err("backendText.m6142282c".into());
    }
    // Signing in to a Qoder desktop app does not sign in its CLI, so the
    // CLI's own login runs in a terminal; an app-bundled runtime needs node mode.
    if matches!(provider, "qoder" | "qoder-cn")
        && let Some(script) = bundled_script(provider, executable)
    {
        if !script.is_file() {
            return Err("backendText.m6142282c".into());
        }
        return Ok(LoginTarget::NodeScript(executable.into(), script, args));
    }
    // Only GUI providers should open their app bundle. Codex/OpenCode can ship
    // a CLI inside an app but still need to authenticate that exact CLI.
    if matches!(provider, "zcode" | "antigravity") {
        let canonical = executable
            .canonicalize()
            .map_err(|_| "backendText.mfc624e76")?;
        if let Some(bundle) = canonical
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
        {
            return Ok(LoginTarget::App(bundle.into()));
        }
        if provider == "antigravity" {
            let candidates = home
                .map(|h| h.join("Applications/Antigravity.app"))
                .into_iter()
                .chain([PathBuf::from("/Applications/Antigravity.app")]);
            if let Some(bundle) = candidates.into_iter().find(|p| p.is_dir()) {
                return Ok(LoginTarget::App(bundle));
            }
        }
    }
    Ok(LoginTarget::Cli(executable.into(), args))
}

/// A login for one managed account: the CLI signs in inside the account's own directory,
/// with nothing in the environment that could stand in for that login.
pub(crate) struct AccountLogin {
    environment: agent_runtime::AccountEnvironment,
    directory: PathBuf,
}

#[cfg(unix)]
fn with_account_environment(
    command: String,
    account: Option<&AccountLogin>,
) -> Result<String, String> {
    let Some(account) = account else {
        return Ok(command);
    };
    let directory = account.directory.to_str().ok_or("backendText.ma627abbe")?;
    if directory.chars().any(char::is_control) {
        return Err("backendText.m8a8abc7a".into());
    }
    let unset =
        account
            .environment
            .overriding_credentials
            .iter()
            .fold(String::new(), |mut unset, name| {
                let _ = write!(unset, "-u {name} ");
                unset
            });
    let login_file = account
        .environment
        .login_file
        .map(|(variable, file)| {
            let path = agent_runtime::login_file_path(account.directory.as_os_str(), file);
            format!("{variable}={} ", shell_quote(&path.to_string_lossy()))
        })
        .unwrap_or_default();
    let fixed =
        account
            .environment
            .fixed
            .iter()
            .fold(String::new(), |mut fixed, (variable, value)| {
                let _ = write!(fixed, "{variable}={} ", shell_quote(value));
                fixed
            });
    // `env` keeps this valid in bash, zsh, sh and fish alike.
    Ok(format!(
        "env {unset}{}={} {login_file}{fixed}{command}",
        account.environment.directory_variable,
        shell_quote(directory)
    ))
}

#[cfg(windows)]
fn windows_account_environment(account: &AccountLogin) -> String {
    let quote = |value: &str| format!("'{}'", value.replace('\'', "''"));
    let mut script = account.environment.overriding_credentials.iter().fold(
        String::new(),
        |mut script, name| {
            let _ = write!(
                script,
                "Remove-Item Env:{name} -ErrorAction SilentlyContinue; "
            );
            script
        },
    );
    let _ = write!(
        script,
        "$env:{}={}; ",
        account.environment.directory_variable,
        quote(&account.directory.to_string_lossy())
    );
    if let Some((variable, file)) = account.environment.login_file {
        let path = agent_runtime::login_file_path(account.directory.as_os_str(), file);
        let _ = write!(
            script,
            "$env:{variable}={}; ",
            quote(&path.to_string_lossy())
        );
    }
    for (variable, value) in account.environment.fixed {
        let _ = write!(script, "$env:{variable}={}; ", quote(value));
    }
    script
}

#[cfg(unix)]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(unix)]
fn cli_command(executable: &Path, args: &[&str]) -> Result<String, String> {
    let path = executable.to_str().ok_or("backendText.ma627abbe")?;
    // Terminal commands may be entered in different shells; reject control
    // characters and quote every argument, including spaces and shell syntax.
    if path.chars().any(char::is_control) {
        return Err("backendText.m8a8abc7a".into());
    }
    Ok(std::iter::once(path)
        .chain(args.iter().copied())
        .map(shell_quote)
        .collect::<Vec<_>>()
        .join(" "))
}

/// The terminal command line for a CLI login, in POSIX shell syntax.
#[cfg(unix)]
fn unix_login_command(target: LoginTarget) -> Result<String, String> {
    match target {
        LoginTarget::Cli(executable, args) => cli_command(&executable, args),
        LoginTarget::NodeScript(executable, script, args) => {
            // On macOS this is the background helper, so no Dock icon appears.
            let node = agent_runtime::electron_node_executable(&executable)
                .map_err(|_| "backendText.m6142282c")?;
            let script = script.to_str().ok_or("backendText.ma627abbe")?;
            if script.chars().any(char::is_control) {
                return Err("backendText.m8a8abc7a".into());
            }
            let arguments: Vec<&str> = std::iter::once(script)
                .chain(args.iter().copied())
                .collect();
            // `env` keeps the assignment valid in bash, zsh, sh and fish alike.
            Ok(format!(
                "env ELECTRON_RUN_AS_NODE=1 {}",
                cli_command(&node, &arguments)?
            ))
        }
        // The user's shell may not be POSIX (fish), and the installer is.
        LoginTarget::Install(script) => Ok(format!("/bin/sh -c {}", shell_quote(&script))),
        LoginTarget::App(_) => Err("backendText.m63ce5eae".into()),
    }
}

/// What the terminal says once the command is over.
#[cfg(unix)]
fn finished(target: &LoginTarget) -> &'static str {
    if matches!(target, LoginTarget::Install(_)) {
        "Install finished. Return to dog.codes and detect again."
    } else {
        "Login finished. Return to dog.codes and detect again."
    }
}

// Linux spawns its terminal directly and never waits on a launcher.
#[cfg(any(target_os = "macos", windows))]
async fn launch(mut command: tokio::process::Command) -> Result<(), String> {
    command.kill_on_drop(true);
    let status = tokio::time::timeout(std::time::Duration::from_secs(15), command.status())
        .await
        .map_err(|_| "backendText.m9b9bea62")?
        .map_err(|_| "backendText.m13537f48")?;
    if status.success() {
        Ok(())
    } else {
        Err("backendText.m8e99e9a6".into())
    }
}

#[cfg(target_os = "macos")]
async fn open_target(target: LoginTarget, account: Option<&AccountLogin>) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let mut open = tokio::process::Command::new("/usr/bin/open");
    match target {
        LoginTarget::App(bundle) => {
            open.arg("-a").arg(bundle);
            launch(open).await
        }
        target @ (LoginTarget::Cli(..) | LoginTarget::NodeScript(..) | LoginTarget::Install(_)) => {
            let finished = finished(&target);
            let command = with_account_environment(unix_login_command(target)?, account)?;
            let context = agent_registry::DiscoveryContext::from_current_process();
            let shell = crate::terminal_installation::user_shell(&context)
                .await
                .filter(|p| {
                    matches!(
                        p.file_name().and_then(|n| n.to_str()),
                        Some("bash" | "zsh" | "sh" | "fish")
                    )
                })
                .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
            // A .command file opens Terminal without Apple Events permissions.
            // Start a login shell so Node-based CLIs inherit the user's PATH.
            let mut script = tempfile::Builder::new()
                .prefix("dogcodes-login-")
                .suffix(".command")
                .tempfile()
                .map_err(|_| "backendText.m18b6ac8c")?;
            writeln!(script, "#!/bin/sh\n/bin/rm -f -- \"$0\"\ncd \"$HOME\" || exit 1\n{} -lic {}\nprintf '\\n{finished}\\n'",
                shell_quote(&shell.to_string_lossy()), shell_quote(&command))
                .map_err(|_| "backendText.m94803045")?;
            script
                .as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o700))
                .map_err(|_| "backendText.mdc9f649a")?;
            let (_, path) = script.keep().map_err(|_| "backendText.m1c64d5bb")?;
            open.arg("-a").arg("Terminal").arg(&path);
            let result = launch(open).await;
            if result.is_err() {
                let _ = std::fs::remove_file(path);
            }
            result
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
// Same async signature as the macOS and Windows variants the caller awaits.
#[allow(clippy::unused_async)]
async fn open_target(target: LoginTarget, account: Option<&AccountLogin>) -> Result<(), String> {
    let finished = finished(&target);
    let command = with_account_environment(unix_login_command(target)?, account)?;
    let script = format!(
        "cd \"$HOME\" && {command}; printf '\\n{finished} Press Enter to close.'; read reply"
    );
    for (terminal, flag) in [
        ("x-terminal-emulator", "-e"),
        ("gnome-terminal", "--"),
        ("konsole", "-e"),
        ("xterm", "-e"),
    ] {
        let mut launcher = tokio::process::Command::new(terminal);
        launcher.args([flag, "/bin/sh", "-lc", &script]);
        if launcher.spawn().is_ok() {
            return Ok(());
        }
    }
    Err("backendText.m5ab1e7dc".into())
}

#[cfg(windows)]
fn windows_cli_command(executable: &Path, args: &[&str]) -> String {
    let quote = |value: &str| format!("'{}'", value.replace('\'', "''"));
    std::iter::once(
        agent_runtime::external_path(executable)
            .to_string_lossy()
            .into_owned(),
    )
    .chain(args.iter().map(ToString::to_string))
    .map(|s| quote(&s))
    .collect::<Vec<_>>()
    .join(" ")
}

#[cfg(windows)]
async fn open_target(target: LoginTarget, account: Option<&AccountLogin>) -> Result<(), String> {
    use base64::Engine;
    let (environment, command) = match target {
        LoginTarget::Cli(executable, args) => ("", windows_cli_command(&executable, args)),
        LoginTarget::NodeScript(executable, script, args) => {
            let script = script.to_string_lossy();
            let arguments: Vec<&str> = std::iter::once(&*script)
                .chain(args.iter().copied())
                .collect();
            (
                "$env:ELECTRON_RUN_AS_NODE='1'; ",
                windows_cli_command(&executable, &arguments),
            )
        }
        LoginTarget::Install(command) => ("", command),
        LoginTarget::App(_) => return Err("backendText.m63ce5eae".into()),
    };
    let account = account.map(windows_account_environment).unwrap_or_default();
    let script = format!("Set-Location $HOME; {account}{environment}& {command}");
    let encoded = base64::engine::general_purpose::STANDARD.encode(
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    // Only the login terminal started below should be visible, not this launcher.
    let mut launcher = agent_runtime::background_command("powershell.exe");
    launcher.args([
        "-NoProfile",
        "-Command",
        &format!(
            "Start-Process powershell.exe -ArgumentList '-NoExit','-EncodedCommand','{encoded}'"
        ),
    ]);
    launch(launcher).await
}

#[tauri::command]
pub async fn open_agent_login(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::DesktopState>,
    installation_id: String,
    account_id: Option<String>,
) -> Result<(), String> {
    crate::require_main_artifact_window(window.label())?;
    // The renderer provides only an ID, never a path or an arbitrary command.
    let installation = state
        .core
        .bootstrap()
        .await?
        .installations
        .into_iter()
        // A path on a server means nothing to this machine's terminal.
        .find(|i| i.installation_id.to_string() == installation_id && i.target_id.is_none())
        .ok_or("backendText.updateInstallationGone")?;
    if installation.version.as_deref() == Some("demo") {
        return Err("backendText.me015b290".into());
    }
    let context = agent_registry::DiscoveryContext::from_current_process();
    let target = login_target(
        installation.provider_id.as_str(),
        Path::new(&installation.executable),
        context.home_dir.as_deref(),
    )?;
    let account = match account_id {
        Some(account_id) => {
            Some(account_login(&state, &installation.provider_id, account_id).await?)
        }
        None => workbuddy_login(&installation.provider_id, context.home_dir.as_deref()),
    };
    open_target(target, account.as_ref()).await
}

/// Agents whose CLI this machine installs from the agent page, by running the vendor's own
/// command in a terminal. `WorkBuddy`'s desktop app does not ship a CLI that can be driven, so
/// someone with only the app still needs `CodeBuddy`'s CLI.
const TERMINAL_INSTALLS: &[&str] = &["workbuddy"];

#[cfg(unix)]
fn install_target(provider: &str) -> Option<LoginTarget> {
    agent_management::install::script(provider).map(LoginTarget::Install)
}

/// npm is `CodeBuddy`'s documented install on Windows; its shell script is POSIX only.
#[cfg(windows)]
fn install_target(provider: &str) -> Option<LoginTarget> {
    agent_management::updates::package(provider)
        .map(|package| LoginTarget::Install(format!("npm install -g {package}")))
}

#[tauri::command]
pub async fn open_agent_install(
    window: tauri::WebviewWindow,
    provider_id: String,
) -> Result<(), String> {
    crate::require_main_artifact_window(window.label())?;
    // The renderer only names an agent; what runs is fixed here.
    let target = TERMINAL_INSTALLS
        .contains(&provider_id.as_str())
        .then(|| install_target(&provider_id))
        .flatten()
        .ok_or("backendText.installNotOnServers")?;
    open_target(target, None).await
}

/// `WorkBuddy` signs the `CodeBuddy` CLI in inside `WorkBuddy`'s own profile, so `CodeBuddy`'s
/// login stays as it is.
fn workbuddy_login(provider: &str, home: Option<&Path>) -> Option<AccountLogin> {
    if provider != "workbuddy" {
        return None;
    }
    Some(AccountLogin {
        environment: agent_runtime::WORKBUDDY_ACCOUNT,
        directory: home?.join(agent_runtime::WORKBUDDY_PROFILE),
    })
}

/// Only an account the service lists, in the directory the service derives for it.
async fn account_login(
    state: &crate::DesktopState,
    provider_id: &str,
    account_id: String,
) -> Result<AccountLogin, String> {
    let listed = state
        .core
        .agent_accounts()
        .await?
        .accounts
        .into_iter()
        .any(|account| account.account_id == account_id && account.provider_id == provider_id);
    let environment = agent_runtime::account_environment(provider_id);
    let (true, Some(environment)) = (listed, environment) else {
        return Err("agentUi.accountGone".into());
    };
    let directory = crate::agent_accounts::ensure_home(provider_id, &account_id)
        .map_err(|_| "agentUi.accountUnavailable")?;
    Ok(AccountLogin {
        environment,
        directory,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_login_quotes_a_plain_path_without_changing_the_selected_installation() {
        let identity = Path::new(r"\\?\C:\用户\Agent's directory\agent.cmd");
        assert_eq!(
            windows_cli_command(identity, &["auth", "login"]),
            r"'C:\用户\Agent''s directory\agent.cmd' 'auth' 'login'"
        );
        assert!(identity.to_string_lossy().starts_with(r"\\?\"));
    }

    #[cfg(unix)]
    #[test]
    fn workbuddy_installs_codebuddys_cli_with_the_official_command_under_sh() {
        let command = unix_login_command(install_target("workbuddy").unwrap()).unwrap();
        assert!(command.starts_with("/bin/sh -c 'set -e; "));
        assert!(command.contains("npm install -g @tencent-ai/codebuddy-code"));
        assert!(command.contains("https://www.codebuddy.cn/cli/install.sh"));
        assert!(!TERMINAL_INSTALLS.contains(&"; rm -rf /"));
    }

    #[cfg(unix)]
    #[test]
    fn workbuddy_signs_in_to_its_own_login_file_and_codebuddy_to_its_usual_one() {
        let home = Path::new("/home/dev");
        let login = workbuddy_login("workbuddy", Some(home)).unwrap();
        assert_eq!(
            with_account_environment("'/bin/codebuddy'".into(), Some(&login)).unwrap(),
            format!(
                "env -u CODEBUDDY_API_KEY -u CODEBUDDY_AUTH_TOKEN -u ACC_PRODUCT_CONFIG_PATH \
                 -u ACC_PRODUCT_CONFIG_V2 -u ACC_PRODUCT_CONFIG \
                 CODEBUDDY_CONFIG_DIR='/home/dev/.workbuddy-cli' \
                 CODEBUDDY_AUTH_FILE_PATH='/home/dev/.workbuddy-cli/auth/workbuddy.info' \
                 ACC_PRODUCT_CONFIG_V3='{}' '/bin/codebuddy'",
                agent_runtime::WORKBUDDY_PRODUCT
            )
        );
        assert!(workbuddy_login("codebuddy", Some(home)).is_none());
    }

    #[test]
    fn routes_native_login_commands_without_protocol_arguments() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for (provider, args) in [
            ("codex", vec!["login"]),
            ("grok", vec!["login"]),
            ("muse", vec!["login"]),
            ("kimi", vec!["login"]),
            ("kiro", vec!["login"]),
            ("claude-code", vec!["auth", "login"]),
            ("opencode", vec!["auth", "login"]),
            ("codebuddy", vec![]),
            ("workbuddy", vec![]),
            ("pi", vec![]),
            ("deepseek-harness", vec![]),
        ] {
            let LoginTarget::Cli(path, actual_args) =
                login_target(provider, file.path(), None).unwrap()
            else {
                panic!("CLI provider must open a terminal");
            };
            assert_eq!(path, file.path());
            assert_eq!(actual_args, args);
        }
        assert!(login_target("unknown", file.path(), None).is_err());
        assert!(login_target("grok", Path::new("/missing/grok"), None).is_err());
        assert!(login_target("grok", Path::new("grok"), None).is_err());
    }

    #[test]
    fn qoder_signs_in_its_bundled_cli_through_electron_node_mode() {
        for (provider, app, sdk, cli) in [
            ("qoder-cn", "Qoder CN", "qoder-cn-agent-sdk", "qoderclicn"),
            ("qoder", "Qoder", "qoder-agent-sdk", "qodercli"),
        ] {
            let root = tempfile::tempdir().unwrap();
            let executable = root.path().join(format!("{app}/{app}.exe"));
            std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
            std::fs::write(&executable, "").unwrap();
            // Without the bundled runtime there is nothing to sign in.
            assert!(login_target(provider, &executable, None).is_err());
            let script = agent_runtime::electron_resources_directory(&executable)
                .unwrap()
                .join(format!(
                    "app.asar.unpacked/node_modules/@qoder-ai/{sdk}/dist/_worker/qoder-worker-runtime.obf.mjs"
                ));
            std::fs::create_dir_all(script.parent().unwrap()).unwrap();
            std::fs::write(&script, "").unwrap();
            assert_eq!(
                login_target(provider, &executable, None).unwrap(),
                LoginTarget::NodeScript(executable.clone(), script.clone(), &["login"])
            );
            // The standalone CLI signs in directly.
            let standalone = root.path().join(format!("bin/{cli}.exe"));
            std::fs::create_dir_all(standalone.parent().unwrap()).unwrap();
            std::fs::write(&standalone, "").unwrap();
            assert_eq!(
                login_target(provider, &standalone, None).unwrap(),
                LoginTarget::Cli(standalone.clone(), &["login"])
            );
        }
        #[cfg(unix)]
        assert_eq!(
            unix_login_command(LoginTarget::NodeScript(
                "/Apps/Qoder CN".into(),
                "/Apps/resources/cli.mjs".into(),
                &["login"]
            ))
            .unwrap(),
            "env ELECTRON_RUN_AS_NODE=1 '/Apps/Qoder CN' '/Apps/resources/cli.mjs' 'login'"
        );
    }

    #[test]
    fn standalone_qoder_editions_sign_in_through_their_cli() {
        let root = tempfile::tempdir().unwrap();
        for (provider, name) in [("qoder", "qoder"), ("qoder-cn", "qodercn")] {
            let executable = root.path().join(name);
            std::fs::write(&executable, "").unwrap();
            assert_eq!(
                login_target(provider, &executable, None).unwrap(),
                LoginTarget::Cli(executable, &["login"])
            );
        }
    }

    #[test]
    fn opens_gui_bundle_but_keeps_bundled_codex_cli() {
        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("ZCode.app");
        let executable = bundle.join("Contents/MacOS/ZCode");
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::write(&executable, "").unwrap();
        assert_eq!(
            login_target("zcode", &executable, None).unwrap(),
            LoginTarget::App(bundle.canonicalize().unwrap())
        );
        assert_eq!(
            login_target("codex", &executable, None).unwrap(),
            LoginTarget::Cli(executable, &["login"])
        );
    }

    #[cfg(unix)]
    #[test]
    fn terminal_command_preserves_paths_without_evaluating_shell_syntax() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("agent ' $(exit 41) `exit 42` \\");
        std::fs::write(&path, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &cli_command(&path, &["auth", "login"]).unwrap()])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"auth\nlogin\n");
        assert!(cli_command(Path::new("/tmp/agent\nexit"), &[]).is_err());
    }
}
