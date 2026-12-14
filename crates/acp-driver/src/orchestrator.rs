//! Per-request profiles for local ACP implementations. Never edit the user's
//! agent files, attach a project, or share a process with a worker.
use driver_api::{DriverError, SessionRequest};
use std::{fs, io::Write, path::Path};

pub(super) const NAME: &str = "dogcodes-orchestrator";

pub(super) fn supported(provider: &str, version: Option<&str>) -> bool {
    // Older CLIs may silently ignore the custom main agent.
    let minimum = match provider {
        "antigravity" => "1.5.30",
        "kimi" => "2.10.0",
        "opencode" => "2.5.1",
        _ => return false,
    };
    version.is_some_and(|v| agent_management::updates::newer(v, minimum) == Ok(false))
}

pub(super) fn prepare(
    provider: &str,
    directory: &str,
    system: &str,
) -> Result<SessionRequest, DriverError> {
    let root = Path::new(directory);
    let unavailable =
        || DriverError::CapabilityUnavailable("isolated ACP configuration unavailable".into());
    if !root.is_absolute() {
        return Err(unavailable());
    }
    let (path, text) = match provider {
        "antigravity" => (
            ".agents/agents/dogcodes-orchestrator.md",
            format!(
                "---\nname: {NAME}\ndescription: Private text only\ntools: []\n\
                 excludeDefaultComponents: true\nmainAgent: true\nsubagent: false\n\
                 commandExecutionPolicy: off\n---\n{system}"
            ),
        ),
        // An empty allow list means all tools in Kimi. Name a nonexistent
        // tool instead. ACP loads the project override, ignoring --agent-file.
        "kimi" => (
            ".kimi-code/agents/agent.md",
            format!(
                "---\nname: agent\ndescription: Private text only\noverride: true\n\
                 tools: [\"dogcodes-no-tools\"]\n---\n{system}"
            ),
        ),
        "opencode" => {
            let config = serde_json::json!({
                "agent": {(NAME): {
                    "mode": "primary",
                    "description": "Private text only",
                    "prompt": system,
                    "permission": {"*": "deny"}
                }},
                "default_agent": NAME,
                "permission": {"*": "deny"}
            });
            // Do not let the config loader expand user text as a file or env reference.
            let text = config
                .to_string()
                .replace("{env:", r"\u007benv:")
                .replace("{file:", r"\u007bfile:");
            ("orchestrator.json", text)
        }
        _ => return Err(unavailable()),
    };
    let path = root.join(path);
    if let Some(parent) = path.parent().filter(|p| *p != root) {
        fs::create_dir(parent.parent().ok_or_else(unavailable)?)
            .and_then(|()| fs::create_dir(parent))
            .map_err(|_| unavailable())?;
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|_| unavailable())?;
    Ok(SessionRequest {
        working_directory: directory.into(),
        app_mcps: vec![],
        additional_directories: vec![],
        permission_mode: (provider == "opencode").then(|| NAME.into()),
    })
}

pub(super) fn configure_opencode(command: &mut agent_runtime::TargetCommand, cwd: &Path) {
    command
        .env("OPENCODE_CONFIG", cwd.join("orchestrator.json"))
        .env("XDG_CONFIG_HOME", cwd);
    for key in [
        "OPENCODE_DISABLE_PROJECT_CONFIG",
        "OPENCODE_DISABLE_DEFAULT_PLUGINS",
        "OPENCODE_DISABLE_CLAUDE_CODE",
        "OPENCODE_DISABLE_AUTOUPDATE",
        "OPENCODE_DISABLE_EXTERNAL_SKILLS",
    ] {
        command.env(key, "true");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_profiles_are_private_and_never_overwrite_files() {
        for provider in ["kimi", "antigravity", "opencode"] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().to_str().unwrap();
            let request = prepare(provider, path, "text {env:TEST}").unwrap();
            assert!(request.app_mcps.is_empty() && request.additional_directories.is_empty());
            assert!(prepare(provider, path, "second").is_err());
            if provider == "kimi" {
                let text =
                    fs::read_to_string(dir.path().join(".kimi-code/agents/agent.md")).unwrap();
                assert!(text.contains("override: true\ntools: [\"dogcodes-no-tools\"]\n---"));
            }
            if provider == "antigravity" {
                let text =
                    fs::read_to_string(dir.path().join(".agents/agents/dogcodes-orchestrator.md"))
                        .unwrap();
                assert!(
                    text.contains("tools: []\nexcludeDefaultComponents: true\nmainAgent: true")
                );
                assert!(text.contains("commandExecutionPolicy: off\n---"));
            }
            if provider == "opencode" {
                let text = fs::read_to_string(dir.path().join("orchestrator.json")).unwrap();
                assert!(!text.contains("{env:"));
                let config: serde_json::Value = serde_json::from_str(&text).unwrap();
                assert_eq!(config["agent"][NAME]["permission"]["*"], "deny");
                assert_eq!(config["agent"][NAME]["prompt"], "text {env:TEST}");
            }
        }
        assert!(!supported("kimi", Some("2.9.0")));
        assert!(!supported("unknown", Some("9.0.0")));
        assert!(supported("kimi", Some("kimi 2.10.0")));
    }
}
