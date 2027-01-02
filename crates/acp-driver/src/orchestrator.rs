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
        // These profiles use explicit CLI options. Incompatible releases
        // reject the launch rather than opening an ordinary coding session.
        "codebuddy" | "workbuddy" | "kiro" | "deepseek-harness" | "qoder" | "qoder-cn"
        | "minimax-code" | "grok" | "muse" => return true,
        _ => return false,
    };
    version.is_some_and(|v| agent_management::updates::newer(v, minimum) == Ok(false))
}

#[cfg(test)]
pub(super) fn prepare(
    provider: &str,
    directory: &str,
    system: &str,
) -> Result<SessionRequest, DriverError> {
    prepare_scoped(provider, directory, system, None)
}
pub(super) fn prepare_scoped(
    provider: &str,
    directory: &str,
    system: &str,
    server: Option<&driver_api::AppMcp>,
) -> Result<SessionRequest, DriverError> {
    let root = Path::new(directory);
    let unavailable =
        || DriverError::CapabilityUnavailable("isolated ACP configuration unavailable".into());
    if !root.is_absolute() {
        return Err(unavailable());
    }
    let scoped = server.is_some();
    let search = server.is_some_and(driver_api::AppMcp::lead_search);
    let request = SessionRequest {
        working_directory: directory.into(),
        app_mcps: server.cloned().into_iter().collect(),
        additional_directories: vec![],
        permission_mode: match provider {
            "opencode" | "kiro" => Some(NAME.into()),
            "muse" => Some("denyUnmatched".into()),
            "minimax-code" | "codebuddy" | "workbuddy" | "qoder" | "qoder-cn" => {
                Some("default".into())
            }
            _ => None,
        },
    };
    let (path, text) = match provider {
        "kiro" => (
            ".kiro/agents/dogcodes-orchestrator.json",
            serde_json::json!({
                "name":NAME,
                "tools":if search {vec!["@dogcodes_orchestrator","web_search"]} else if scoped {vec!["@dogcodes_orchestrator"]}else{vec![]},
                "allowedTools":if scoped {vec!["@dogcodes_orchestrator"]}else{vec![]},
                "includeMcpJson":false,
                "resources":[], "prompt":system
            })
            .to_string(),
        ),
        "deepseek-harness" => ("orchestrator.yml", deepseek_overlay(system, search)),
        "codebuddy" | "workbuddy" | "minimax-code" => {
            driver_api::orchestrator_instructions(directory, system)?;
            return Ok(request);
        }
        "qoder" | "qoder-cn" | "muse" => return Ok(request),
        // agy resolves tools as literal built-in components. ACP session/new
        // supplies the planner separately via mcpServers, even with tools: [].
        "antigravity" => (
            ".agents/agents/dogcodes-orchestrator.md",
            format!(
                "---\nname: {NAME}\ndescription: DogCodes assistant\ntools: [{web}]\n\
                 excludeDefaultComponents: true\nmainAgent: true\nsubagent: false\n\
                 commandExecutionPolicy: off\n---\n{system}",web=if search {"search_web"} else {""}
            ),
        ),
        // An empty allow list means all tools in Kimi. Name a nonexistent
        // tool instead. ACP loads the project override, ignoring --agent-file.
        "kimi" => (
            ".kimi-code/agents/agent.md",
            format!(
                "---\nname: agent\ndescription: DogCodes assistant\noverride: true\n\
                 tools: [\"{tool}\"]\n---\n{system}",tool=if search {r#"mcp__dogcodes_orchestrator__*","WebSearch","FetchURL"#}else if scoped {"mcp__dogcodes_orchestrator__*"}else{"dogcodes-no-tools"}
            ),
        ),
        "opencode" => {
            let mut config = serde_json::json!({
                "agent": {(NAME): {
                    "mode": "primary",
                    "description": "DogCodes assistant",
                    "prompt": system,
                    "permission": {"*": "deny"}
                }},
                "default_agent": NAME,
                "permission": {"*": "deny"}
            });
            if search {
                for key in ["websearch","webfetch"] {
                    config["permission"][key]="allow".into();
                    config["agent"][NAME]["permission"][key]="allow".into();
                }
            }
            if scoped {
                for key in ["dogcodes_orchestrator_*","mcp__dogcodes_orchestrator__*"] {
                    config["permission"][key]="allow".into();
                    config["agent"][NAME]["permission"][key]="allow".into();
                }
            }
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
    Ok(request)
}

// JSON values are a YAML subset. Never interpolate the Bot's persona into
// the profile syntax. This is a last-layer overlay, not a user setting.
fn deepseek_overlay(system: &str, search: bool) -> String {
    let mut patches: Vec<_> = [
        "tool-bash",
        "tool-pwsh",
        "tool-jobs",
        "tool-fs",
        "tool-fs-search",
        "agent-instructions",
        "tool-skill",
        "tool-subagent-control",
        "tool-subagent",
        "tool-subagent-fork",
        "tool-workflow",
        "tool-todo",
        "tool-goal",
        "tool-web",
        "mcp-resources",
        "plan-mode",
    ]
    .into_iter()
    .filter(|id| !search || *id != "tool-web")
    .map(|id| serde_json::json!({"id":id,"disabled":true}))
    .collect();
    patches.push(serde_json::json!({"id":"system-prompt","config":{"personaPrefix":system}}));
    serde_json::Value::Array(patches).to_string()
}

pub(super) struct Launch {
    pub args: Vec<String>,
    pub preamble: Option<String>,
    antigravity_planner: bool,
    search: bool,
    web_calls: std::sync::Mutex<std::collections::HashMap<String, &'static str>>,
}

impl Launch {
    // Notifications only. Never use a display title as permission to execute.
    pub(super) fn web_event(&self, call: &serde_json::Value) -> Option<&'static str> {
        if !self.search {
            return None;
        }
        let id = call["toolCallId"].as_str()?;
        let mut ids = self.web_calls.lock().expect("web calls");
        if call["sessionUpdate"] == "tool_call" {
            ids.remove(id);
            let name = call["title"].as_str().unwrap_or_default();
            if driver_api::native_fetch(name) {
                ids.insert(id.to_owned(), "web_fetch");
            } else if call["kind"] == "search" || driver_api::native_search(name) {
                ids.insert(id.to_owned(), "web_search");
            }
        }
        if matches!(call["status"].as_str(), Some("failed" | "completed")) {
            ids.remove(id)
        } else {
            ids.get(id).copied()
        }
    }
    // agy reports MCP calls as native execute events and asks permission
    // separately. Require the full server-qualified input on both paths.
    pub(super) fn accepts_planner_call(&self, call: &serde_json::Value) -> bool {
        if !self.antigravity_planner || call["kind"] != "execute" {
            return false;
        }
        let input = &call["rawInput"];
        let Some(name) = call["title"]
            .as_str()
            .and_then(|s| s.strip_prefix("MCP Tool "))
        else {
            return false;
        };
        !name.is_empty()
            && input.as_object().is_some_and(|v| v.len() == 3)
            && input["ServerName"] == "dogcodes_orchestrator"
            && input["ToolName"] == name
            && input["Arguments"].is_object()
    }

    pub(super) fn enable_planner(
        &mut self,
        provider: &str,
        mcp: &driver_api::AppMcp,
        directory: &str,
    ) -> Result<(), DriverError> {
        self.search = mcp.lead_search();
        match provider {
            "antigravity" => self.antigravity_planner = mcp.is_planner(),
            // This directory belongs to the auxiliary session, never the user's project.
            "muse" => self.args.push("--trust-workspace".into()),
            "codebuddy" | "workbuddy" | "qoder" | "qoder-cn" => {
                let config =
                    serde_json::json!({"mcpServers":{(mcp.name.clone()):mcp.server_config()}});
                let path = Path::new(directory).join("planner-mcp.json");
                fs::write(&path, config.to_string())
                    .map_err(|_| DriverError::Protocol("planner profile unavailable".into()))?;
                let Some(pos) = self.args.iter().position(|s| s == "--mcp-config") else {
                    return Err(DriverError::Protocol("missing strict MCP profile".into()));
                };
                self.args[pos + 1] = agent_runtime::external_path(path)
                    .to_string_lossy()
                    .into_owned();
                if self.search {
                    if let Some(i) = self.args.iter().position(|s| s == "--system-prompt") {
                        self.args[i+1]="Use DogCodes MCP and public web tools only. Follow the supplied system instructions.".into();
                    }
                    if let Some(i) = self.args.iter().position(|s| s == "--tools") {
                        self.args[i + 1] = "WebSearch,WebFetch".into();
                    }
                } else if let Some(i) = self.args.iter().position(|s| s == "--system-prompt") {
                    self.args[i+1]="Only the DogCodes orchestrator MCP is available. Follow the supplied system instructions.".into();
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn new(
        provider: &str,
        mut args: Vec<String>,
        cwd: &Path,
        model: Option<&str>,
        thinking: Option<&str>,
        system: &str,
    ) -> Result<Self, DriverError> {
        let mut preamble = None;
        let path = |name: &str| {
            agent_runtime::external_path(cwd.join(name))
                .to_string_lossy()
                .into_owned()
        };
        match provider {
            "antigravity" => args.extend(["--agent".into(), NAME.into(), "--sandbox".into()]),
            "muse" => {
                // Use a fresh memory-only ACP host with no coding tools. Never
                // inherit workspace trust, a project MCP or the worker profile.
                args.extend(
                    [
                        "--preset",
                        "empty",
                        "--disable-shell",
                        "--disable-write",
                        "--disable-request-user-input",
                        "--no-session-log",
                    ]
                    .map(String::from),
                );
                preamble = Some(system.to_owned());
            }
            "kiro" => {
                // Only the v2 ACP engine accepts a named main agent. Keep v3
                // for normal Kiro sessions, including their permission controls.
                args = ["acp", "--agent-engine", "v2", "--agent", NAME]
                    .map(String::from)
                    .into();
                // The legacy set_model RPC has no effort acknowledgement.
                if let Some(id) = model {
                    args.extend(["--model".into(), id.to_owned()]);
                }
                if let Some(id) = thinking {
                    args.extend(["--effort".into(), id.to_owned()]);
                }
            }
            "codebuddy" | "workbuddy" | "qoder" | "qoder-cn" => {
                args.extend(
                    [
                        "--tools",
                        "",
                        "--strict-mcp-config",
                        "--mcp-config",
                        r#"{"mcpServers":{}}"#,
                        "--settings",
                        r#"{"disableAllHooks":true}"#,
                    ]
                    .map(String::from),
                );
                if crate::codebuddy_cli(provider) {
                    args.extend([
                        "--system-prompt-file".into(),
                        path("bot-system.txt"),
                        "--no-session-persistence".into(),
                    ]);
                } else {
                    // Qoder only accepts a literal system prompt. Keep private
                    // persona/instructions in the first ACP message, off argv.
                    const INSTRUCTIONS: &str = "You are a text-only orchestrator. Follow the instructions preceding the DogCodes request JSON. Do not invoke native tools.";
                    preamble = Some(system.to_owned());
                    args.extend(
                        ["--setting-sources", "user", "--system-prompt", INSTRUCTIONS]
                            .map(String::from),
                    );
                }
            }
            "deepseek-harness" => args.extend(["--patch".into(), path("orchestrator.yml")]),
            "minimax-code" => args.extend([
                "--no-ptc".into(),
                "--system-prompt-file".into(),
                path("bot-system.txt"),
            ]),
            "kimi" | "opencode" => {}
            _ => {
                return Err(DriverError::CapabilityUnavailable(
                    "isolated ACP launch unavailable".into(),
                ));
            }
        }
        Ok(Self {
            args,
            preamble,
            antigravity_planner: false,
            search: false,
            web_calls: Default::default(),
        })
    }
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
    fn only_local_lead_profiles_expose_search() {
        let mut server = driver_api::AppMcp {
            name: "dogcodes_orchestrator".into(),
            command: "dogcodes".into(),
            args: vec![
                "--orchestrator-mcp".into(),
                "127.0.0.1:1".into(),
                "token".into(),
            ],
            directory: "/tmp".into(),
        };
        for local in [false, true] {
            if local {
                server.args.push("--lead-search".into());
            }
            assert_eq!(server.lead_search(), local);
            for (provider, path, tool) in [
                ("kimi", ".kimi-code/agents/agent.md", "WebSearch"),
                (
                    "antigravity",
                    ".agents/agents/dogcodes-orchestrator.md",
                    "search_web",
                ),
                ("opencode", "orchestrator.json", "websearch"),
            ] {
                let dir = tempfile::tempdir().unwrap();
                prepare_scoped(
                    provider,
                    dir.path().to_str().unwrap(),
                    "hello",
                    Some(&server),
                )
                .unwrap();
                let profile = fs::read_to_string(dir.path().join(path)).unwrap();
                assert_eq!(profile.contains(tool), local);
                assert!(!profile.contains("Bash"));
            }
        }
        server.args[3] = "--anything".into();
        assert!(!server.is_planner());
    }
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
