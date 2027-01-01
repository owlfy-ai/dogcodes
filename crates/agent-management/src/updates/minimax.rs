use super::{ProcessSpec, command_failure};
use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::time::Duration;

const INTERRUPTED: &str = "backendText.updateCommandInterrupted";
const START_FAILED: &str = "backendText.updateCommandNoStart";

// MCode checks both stdin and stdout for a TTY. Without one it prints a manual
// command and exits successfully without staging or activating the release.
fn respond(mut reader: impl Read, mut writer: impl Write) -> std::io::Result<()> {
    const PROMPT: &[u8] = b"Install the update now? [y/N]";
    let mut buf = [0; 4096];
    let mut pending = Vec::new();
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        pending.extend_from_slice(&buf[..n]);
        if pending.windows(PROMPT.len()).any(|part| part == PROMPT) {
            writer.write_all(b"y\r")?;
            writer.flush()?;
            // Drain the spinner and npm output without answering further prompts.
            std::io::copy(&mut reader, &mut std::io::sink())?;
            return Ok(());
        }
        pending.drain(..pending.len().saturating_sub(PROMPT.len() - 1));
    }
}

struct Updater(Box<dyn Child + Send + Sync>);

impl Drop for Updater {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub(super) async fn update(spec: &ProcessSpec) -> Result<(), String> {
    spec.validate().map_err(|_| START_FAILED)?;
    let mut cmd = CommandBuilder::new(&spec.executable);
    cmd.args(&spec.args);
    if let Some(dir) = &spec.cwd {
        cmd.cwd(dir);
    }
    #[cfg(windows)]
    if spec.executable.extension().is_some_and(|ext| ext == "cmd") {
        // ConPTY needs an executable. Keep the installation path out of shell syntax.
        let system = std::env::var_os("SystemRoot").ok_or(START_FAILED)?;
        cmd = CommandBuilder::new(std::path::PathBuf::from(system).join("System32/cmd.exe"));
        cmd.cwd(spec.executable.parent().ok_or(START_FAILED)?);
        cmd.args(["/d", "/c", r".\mcode.cmd", "update"]);
    }
    cmd.env_clear();
    for key in &spec.env_allowlist {
        if let Some(value) = agent_runtime::inherited_variable(key) {
            cmd.env(key, value);
        }
    }
    for (key, value) in &spec.env_overrides {
        cmd.env(key, value);
    }
    let pair = native_pty_system()
        .openpty(PtySize::default())
        .map_err(|_| START_FAILED)?;
    let reader = pair.master.try_clone_reader().map_err(|_| START_FAILED)?;
    let writer = pair.master.take_writer().map_err(|_| START_FAILED)?;
    let mut child = Updater(pair.slave.spawn_command(cmd).map_err(|_| START_FAILED)?);
    drop(pair.slave);
    std::thread::Builder::new()
        .spawn(move || {
            let _ = respond(reader, writer);
        })
        .map_err(|_| INTERRUPTED)?;
    tokio::time::timeout(spec.timeout, async {
        loop {
            if let Some(status) = child.0.try_wait().map_err(|_| INTERRUPTED)? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(command_failure(
                        i32::try_from(status.exit_code()).ok(),
                        "",
                        "",
                    ))
                };
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| "backendText.updateCommandTimeout")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirms_only_the_install_prompt_once_across_reads() {
        let mut reply = Vec::new();
        let input = (&b"Install the update "[..]).chain(&b"now? [y/N]"[..]);
        respond(input, &mut reply).unwrap();
        assert_eq!(reply, b"y\r");
        reply.clear();
        respond(
            &b"Install the update now? [y/N] Install the update now? [y/N]"[..],
            &mut reply,
        )
        .unwrap();
        assert_eq!(reply, b"y\r");
        reply.clear();
        respond(&b"Remove the installation? [y/N]"[..], &mut reply).unwrap();
        assert!(reply.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unknown_prompt_times_out_without_confirmation() {
        let mut p = crate::updates::spec(
            std::path::Path::new("/bin/sh"),
            vec![
                "-c".into(),
                "printf 'Proceed? [y/N] '; read -r answer".into(),
            ],
            true,
        );
        p.timeout = Duration::from_millis(300);
        assert_eq!(
            update(&p).await.unwrap_err(),
            "backendText.updateCommandTimeout"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn native_update_has_a_terminal_and_checks_exit_status() {
        use crate::updates::{Plan, run_install, spec, tests::installation_for};
        let exe = std::path::Path::new("/bin/sh");
        let i = installation_for("minimax-code", exe, "0.9.3");
        let plan = Plan::Native("MiniMax Code");
        let script = r#"
            test -t 0 && test -t 1 && test "$CI" = 1 || exit 10
            printf 'Install the update now? [y/N] '
            read -r answer && test "$answer" = y || exit 11
        "#;
        for code in [0, 7] {
            let mut p = spec(
                exe,
                vec!["-c".into(), format!("{script}\nexit {code}")],
                true,
            );
            p.timeout = Duration::from_secs(5);
            let result = run_install(&i, &plan, p).await;
            if code == 0 {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err(), command_failure(Some(code), "", ""));
            }
        }
    }
}
