//! Permission modes that a CLI lists only in its `--help` text.
use agent_runtime::{Pipe, TargetExecutable};
use std::time::Duration;
use tokio::{io::AsyncReadExt, sync::OnceCell};

const LIMIT: u64 = 262_144;
const TIMEOUT: Duration = Duration::from_secs(10);

/// Read once per driver: an upgraded CLI gets a new driver, so the list
/// follows its version. A failed read is not remembered.
#[derive(Default)]
pub struct HelpModes(OnceCell<Vec<String>>);

impl HelpModes {
    /// `None` when the text is unavailable or not understood; callers then
    /// keep the modes they already know.
    pub async fn read(&self, executable: &TargetExecutable, env: &[&str]) -> Option<&[String]> {
        self.0
            .get_or_try_init(|| async { help(executable, env).await.ok_or(()) })
            .await
            .ok()
            .map(Vec::as_slice)
    }
}

async fn help(executable: &TargetExecutable, env: &[&str]) -> Option<Vec<String>> {
    let mut command = executable.command();
    command
        .arg("--help")
        .current_dir(executable.target.temp_directory())
        .stdio(Pipe::Null, Pipe::Piped, Pipe::Null)
        .without_terminal();
    for variable in env {
        command.inherit(variable);
    }
    // Its own task, so a caller that leaves cannot abandon the process.
    tokio::spawn(async move {
        let mut child = command.spawn().ok()?;
        let text = tokio::time::timeout(TIMEOUT, async {
            let mut bytes = Vec::new();
            let stdout = child.stdout.take()?;
            stdout.take(LIMIT).read_to_end(&mut bytes).await.ok()?;
            child.wait().await.ok()?.success().then_some(bytes)
        })
        .await
        .ok()
        .flatten();
        for delay in [1, 2, 4] {
            if child.terminate().await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(delay)).await;
        }
        parse(&String::from_utf8_lossy(&text?))
    })
    .await
    .ok()?
}

/// The closed value list of `--permission-mode`, as commander prints it
/// (`(choices: "a", "b")`) or clap does (`[possible values: a, b]`).
fn parse(help: &str) -> Option<Vec<String>> {
    let option = help
        .match_indices("--permission-mode")
        .map(|(at, name)| &help[at + name.len()..])
        .find(|rest| rest.starts_with([' ', '=']))?;
    // Stop at the next option, so its values are never read as modes.
    let end = option
        .match_indices('\n')
        .map(|(at, _)| at)
        .find(|at| option[at + 1..].trim_start().starts_with('-'))
        .unwrap_or(option.len());
    let option = &option[..end];
    let (list, close) = [("choices:", ')'), ("possible values:", ']')]
        .into_iter()
        .find_map(|(open, close)| Some((option.split_once(open)?.1, close)))?;
    let values: Vec<String> = list
        .split_once(close)?
        .0
        .split(',')
        .map(|value| value.trim().trim_matches('"').to_owned())
        .collect();
    let valid = |value: &String| {
        !value.is_empty()
            && value.len() <= 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    };
    (values.len() > 1 && values.iter().all(valid)).then_some(values)
}

#[cfg(test)]
mod tests {
    use super::parse;
    #[test]
    fn reads_both_help_styles_and_nothing_else() {
        // Claude Code 2.1.354.
        let claude = "  --permission-mode <mode>              Permission mode to use for the session\n                                        (choices: \"acceptEdits\", \"auto\",\n                                        \"bypassPermissions\", \"manual\",\n                                        \"dontAsk\", \"plan\")\n  --permission-prompts <target>         Who answers (choices: \"x\", \"y\")\n";
        assert_eq!(
            parse(claude).unwrap(),
            [
                "acceptEdits",
                "auto",
                "bypassPermissions",
                "manual",
                "dontAsk",
                "plan"
            ]
        );
        // Grok 2.0.25.
        let grok = "      --permission-mode <MODE>\n          Permission mode [possible values: default, acceptEdits, auto, dontAsk, bypassPermissions, plan]\n      --prompt-file <PATH>\n";
        assert_eq!(parse(grok).unwrap().len(), 6);
        for unknown in [
            "",
            "  --permission-mode <mode>  See the docs\n  --other <x>  (choices: \"a\", \"b\")\n",
            "  --permission-mode <mode>  (choices: \"a\", \"b\"",
            "  --permission-mode <mode>  (choices: see the docs, or ask)\n",
            "  --permission-modes  (choices: \"a\", \"b\")\n",
        ] {
            assert!(parse(unknown).is_none(), "{unknown}");
        }
    }
}
