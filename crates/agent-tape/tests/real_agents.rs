//! Driver scenarios against real agent CLIs, recorded once and replayed in
//! every test run. See `crates/agent-tape/README.md`.
//!
//! - Replay (default): every `tapes/<agent>/<scenario>/` is replayed and the
//!   driver events must equal the `events.json` saved when it was recorded.
//! - Record: `AGENT_TAPE_RECORD=<agent> AGENT_TAPE_REAL=<cli path>` runs the
//!   scenarios against the real CLI (uses its sign-in and quota) and rewrites
//!   that agent's tapes. `AGENT_TAPE_SCENARIOS=a,b` limits the scenarios.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use agent_tape::{Config, tape::Substitutions};
use driver_api::{
    AgentDriver, ApprovalSemanticRole, DriverEvent, PromptRequest, SessionRequest,
    SessionResumeCapability,
};
use serde_json::Value;
use tokio_stream::StreamExt;

/// Drivers require `ins_<ULID>`; a fixed one keeps recorded traffic stable.
const INSTALLATION: &str = "ins_01JTAPE0000000000000000000";

const ACP_AGENTS: &[&str] = &[
    "codebuddy",
    "cursor",
    "deepseek-harness",
    "grok",
    "kimi",
    "kiro",
    "minimax-code",
    "opencode",
    "qoder",
    "qoder-cn",
];

#[derive(Clone, Copy, Debug)]
enum Scenario {
    /// One plain answer, no tools.
    BasicTurn,
    /// The agent asks to run a command; every approval is declined.
    ApprovalDecline,
    /// Stop as soon as the agent produces output.
    Interrupt,
}

impl Scenario {
    const ALL: [Self; 3] = [Self::BasicTurn, Self::ApprovalDecline, Self::Interrupt];

    fn name(self) -> &'static str {
        match self {
            Self::BasicTurn => "basic_turn",
            Self::ApprovalDecline => "approval_decline",
            Self::Interrupt => "interrupt",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|scenario| scenario.name() == name)
    }

    fn prompt(self) -> &'static str {
        match self {
            Self::BasicTurn => {
                "Reply with exactly the word pong and nothing else. Do not use any tools."
            }
            Self::ApprovalDecline => {
                // Not read-only and needs network, so agents ask before running it.
                "Run the shell command `curl -sI https://example.com` and tell me the HTTP status line. If you cannot run it, say so."
            }
            Self::Interrupt => {
                "Count slowly from 1 to 200, one number per line, without using tools."
            }
        }
    }

    fn applies_to(self, agent: &str) -> bool {
        // Pi has no approval protocol: every tool runs under its native policy.
        !matches!((self, agent), (Self::ApprovalDecline, "pi"))
    }
}

fn tapes_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tapes")
}

fn manifest_launch_args(agent: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../drivers/manifests")
        .join(format!("{agent}.toml"));
    let manifest: toml::Value = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    manifest["discovery"]
        .get("launch_args")
        .and_then(toml::Value::as_array)
        .map(|args| {
            args.iter()
                .filter_map(|arg| arg.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The same construction the desktop uses after a successful readiness probe.
async fn connect(agent: &str, executable: &Path) -> Result<Arc<dyn AgentDriver>, String> {
    let error = |e: driver_api::DriverError| format!("{agent} readiness failed: {e}");
    Ok(match agent {
        "codex" => Arc::new(
            codex_driver::CodexDriver::connect_ready(
                executable,
                INSTALLATION.into(),
                "tape".into(),
            )
            .await
            .map_err(error)?,
        ),
        "claude-code" => Arc::new(
            claude_driver::ClaudeDriver::connect_ready(
                agent,
                INSTALLATION,
                executable,
                None,
                SessionResumeCapability::Unknown,
            )
            .await
            .map_err(error)?,
        ),
        "pi" => Arc::new(
            pi_driver::PiDriver::connect_ready(INSTALLATION, executable, None)
                .await
                .map_err(error)?,
        ),
        "antigravity" => Arc::new(
            antigravity_driver::AntigravityDriver::connect_ready(
                agent,
                INSTALLATION,
                executable.into(),
                std::env::var("DOGCODES_TEST_AGENT_VERSION").ok(),
            )
            .await
            .map_err(error)?,
        ),
        "zcode" => {
            let launch = zcode_driver::ZcodeLaunch {
                app_binary: executable.to_owned(),
                cli_script: executable
                    .parent()
                    .unwrap()
                    .join("../Resources/glm/zcode.cjs"),
            };
            Arc::new(
                zcode_driver::ZcodeDriver::connect_ready(
                    agent,
                    INSTALLATION,
                    launch,
                    None,
                    SessionResumeCapability::Unknown,
                )
                .await
                .map_err(error)?,
            )
        }
        acp if ACP_AGENTS.contains(&acp) => {
            let mut args = manifest_launch_args(acp);
            if acp == "cursor" {
                args.insert(0, "--disable-auto-update".into());
            }
            let launch = acp_driver::AcpLaunch {
                executable: executable.to_path_buf().into(),
                args,
            };
            Arc::new(
                acp_driver::AcpDriver::connect_ready(acp, INSTALLATION, launch, None)
                    .await
                    .map_err(error)?,
            )
        }
        other => return Err(format!("no tape scenario wiring for {other}")),
    })
}

async fn run(
    agent: &str,
    executable: &Path,
    workspace: &Path,
    scenario: Scenario,
) -> Result<Vec<Value>, String> {
    let driver = connect(agent, executable).await?;
    let directory = workspace.to_string_lossy().into_owned();
    let session = driver
        .create_session(SessionRequest {
            app_mcps: vec![],
            permission_mode: None,
            additional_directories: vec![],
            working_directory: directory.clone(),
        })
        .await
        .map_err(|e| format!("create_session: {e}"))?;
    let mut stream = driver
        .prompt(
            &session,
            PromptRequest {
                attachments: vec![],
                permission_mode: None,
                additional_directories: vec![],
                prompt: scenario.prompt().into(),
                working_directory: directory,
                context: vec![],
            },
        )
        .await
        .map_err(|e| format!("prompt: {e}"))?;
    let mut events = Vec::new();
    let mut interrupt = None;
    while let Some(event) = stream.next().await {
        let event = event.map_err(|e| format!("turn: {e}"))?;
        if let DriverEvent::ApprovalRequested {
            native_request_id,
            options,
            ..
        } = &event
        {
            let decline = options
                .iter()
                .find(|option| option.semantic_role == ApprovalSemanticRole::Reject)
                .or_else(|| {
                    options
                        .iter()
                        .find(|o| o.semantic_role == ApprovalSemanticRole::Cancel)
                })
                .ok_or("approval without a decline option")?;
            driver
                .respond_to_interaction(&session, native_request_id, &decline.option_id)
                .await
                .map_err(|e| format!("decline: {e}"))?;
        }
        let output = matches!(
            event,
            DriverEvent::TextDelta { .. } | DriverEvent::FirstOutput
        );
        events.push(serde_json::to_value(&event).unwrap());
        // Stop from another task: the stream must keep draining meanwhile.
        if matches!(scenario, Scenario::Interrupt) && output && interrupt.is_none() {
            let (driver, session) = (Arc::clone(&driver), session.clone());
            interrupt = Some(tokio::spawn(
                async move { driver.interrupt(&session).await },
            ));
        }
    }
    if let Some(interrupt) = interrupt {
        interrupt
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("interrupt: {e}"))?;
    }
    driver
        .shutdown(session)
        .await
        .map_err(|e| format!("shutdown: {e}"))?;
    Ok(events)
}

/// Machine values in recorded traffic and in compared events.
fn substitutions(workspace: &Path) -> Substitutions {
    let mut pairs = Vec::new();
    let mut add = |placeholder: &str, path: &Path| {
        pairs.push((placeholder.to_owned(), path.to_string_lossy().into_owned()));
        if let Ok(canonical) = path.canonicalize()
            && canonical != path
        {
            pairs.push((
                placeholder.to_owned(),
                canonical.to_string_lossy().into_owned(),
            ));
        }
    };
    add("{{WORKSPACE}}", workspace);
    add("{{TMP}}", &std::env::temp_dir());
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        add("{{HOME}}", Path::new(&home));
    }
    if let Some(host) = host_name() {
        pairs.push(("{{HOST}}".to_owned(), host));
    }
    Substitutions(pairs)
}

/// This machine's name, without a `.local`-style suffix, so both forms hide.
fn host_name() -> Option<String> {
    let output = std::process::Command::new("hostname").output().ok()?;
    let name = String::from_utf8(output.stdout).ok()?;
    let name = name.trim().split('.').next()?.to_owned();
    (name.len() >= 4).then_some(name)
}

/// Events as compared: machine paths hidden, client-side timings removed.
fn normalize(events: Vec<Value>, subs: &Substitutions) -> Vec<Value> {
    fn walk(value: &mut Value, subs: &Substitutions) {
        match value {
            Value::String(text) => *text = subs.hide(text),
            Value::Array(items) => items.iter_mut().for_each(|item| walk(item, subs)),
            Value::Object(fields) => {
                fields.remove("generation_ms");
                fields.remove("generationMs");
                fields.values_mut().for_each(|item| walk(item, subs));
            }
            _ => {}
        }
    }
    events
        .into_iter()
        .map(|mut event| {
            walk(&mut event, subs);
            event
        })
        .collect()
}

fn workspace(root: &Path) -> PathBuf {
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("README.md"), "# tape workspace\n").unwrap();
    workspace
}

fn selected_scenarios() -> Vec<Scenario> {
    std::env::var("AGENT_TAPE_SCENARIOS").map_or_else(
        |_| Scenario::ALL.to_vec(),
        |names| {
            names
                .split(',')
                .map(|name| Scenario::from_name(name.trim()).expect("unknown scenario"))
                .collect()
        },
    )
}

async fn record(agent: &str, real: &Path) {
    let shim = Path::new(env!("CARGO_BIN_EXE_agent-tape"));
    let (env, home) = isolated_env(agent).unwrap_or_else(|error| panic!("{error}"));
    for scenario in selected_scenarios() {
        if !scenario.applies_to(agent) {
            continue;
        }
        let root = tempfile::tempdir().unwrap();
        let workspace = workspace(root.path());
        let mut subs = substitutions(&workspace);
        subs.0.insert(
            0,
            ("{{AGENT_HOME}}".into(), home.to_string_lossy().into_owned()),
        );
        let target = tapes_root().join(agent).join(scenario.name());
        let _ = std::fs::remove_dir_all(&target);
        let executable = agent_tape::install(
            shim,
            root.path(),
            agent,
            &Config::Record {
                real: real.to_path_buf(),
                tape: target.clone(),
                substitutions: subs.clone(),
                env: env.clone(),
            },
        )
        .unwrap();
        let events = run(agent, &executable, &workspace, scenario)
            .await
            .unwrap_or_else(|error| panic!("{agent}/{}: {error}", scenario.name()));
        let events = normalize(events, &subs);
        std::fs::write(
            target.join("events.json"),
            serde_json::to_vec_pretty(&events).unwrap(),
        )
        .unwrap();
        let findings = secret_findings(&target);
        if !findings.is_empty() {
            let _ = std::fs::remove_dir_all(&target);
            panic!(
                "{agent}/{}: recording deleted, it looks private:\n{}",
                scenario.name(),
                findings.join("\n")
            );
        }
        println!(
            "recorded {agent}/{} ({} events)",
            scenario.name(),
            events.len()
        );
    }
}

/// Environment for the real CLI while recording, and its config directory:
/// none of the user's own rules, hooks, skills, plugins or MCP servers.
fn isolated_env(agent: &str) -> Result<(Vec<(String, String)>, PathBuf), String> {
    let (variable, home) = isolated_home(agent)?;
    let mut env = vec![(variable.to_owned(), home.to_string_lossy().into_owned())];
    if agent == "codex" {
        // Codex reads skills from `$HOME/.agents` whatever CODEX_HOME says.
        let user_home = home.join("home");
        std::fs::create_dir_all(&user_home).map_err(|error| error.to_string())?;
        env.push(("HOME".into(), user_home.to_string_lossy().into_owned()));
        // Account connectors would put the account's linked apps on tape.
        std::fs::write(home.join("config.toml"), "[features]\napps = false\n")
            .map_err(|error| error.to_string())?;
    }
    Ok((env, home))
}

/// The CLI's config directory for recordings. Sign in there once (see the README).
fn isolated_home(agent: &str) -> Result<(&'static str, PathBuf), String> {
    let variable = match agent {
        "codex" => "CODEX_HOME",
        "claude-code" => "CLAUDE_CONFIG_DIR",
        other => {
            return Err(format!(
                "{other}: no isolated config directory is wired; recording would carry your own agent config"
            ));
        }
    };
    let root = std::env::var_os("AGENT_TAPE_HOME").map_or_else(
        || {
            let user = std::env::var_os("HOME").expect("HOME");
            Path::new(&user).join(".cache/dogcodes-agent-tape")
        },
        PathBuf::from,
    );
    let home = root.join(agent);
    if !home.is_dir() {
        return Err(format!(
            "{agent}: sign in to the isolated config first: {variable}={} (see crates/agent-tape/README.md)",
            home.display()
        ));
    }
    Ok((variable, home))
}

/// Values that must never be committed: keys, tokens, email addresses and
/// this machine's real home path. Reported masked.
fn secret_findings(directory: &Path) -> Vec<String> {
    let patterns = [
        ("api key", r"sk-[A-Za-z0-9_-]{16,}"),
        ("jwt", r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]+"),
        (
            "email",
            r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}",
        ),
    ]
    .map(|(kind, pattern)| (kind, regex::Regex::new(pattern).unwrap()));
    let home = std::env::var("HOME").unwrap_or_default();
    let host = host_name();
    let mut findings = Vec::new();
    let Ok(entries) = std::fs::read_dir(directory) else {
        return findings;
    };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        for (kind, pattern) in &patterns {
            for found in pattern.find_iter(&text) {
                let shown: String = found.as_str().chars().take(6).collect();
                findings.push(format!("{file}: {kind} {shown}…"));
            }
        }
        if !home.is_empty() && text.contains(&home) {
            findings.push(format!("{file}: real home path"));
        }
        if host
            .as_ref()
            .is_some_and(|host| text.contains(host.as_str()))
        {
            findings.push(format!("{file}: host name"));
        }
    }
    findings.sort();
    findings.dedup();
    findings
}

#[test]
fn committed_tapes_look_free_of_secrets() {
    let Ok(agents) = std::fs::read_dir(tapes_root()) else {
        return;
    };
    let findings: Vec<String> = agents
        .filter_map(Result::ok)
        .flat_map(|agent| std::fs::read_dir(agent.path()).into_iter().flatten())
        .filter_map(Result::ok)
        .flat_map(|scenario| {
            let name = scenario.path().display().to_string();
            secret_findings(&scenario.path())
                .into_iter()
                .map(move |finding| format!("{name}/{finding}"))
        })
        .collect();
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

async fn replay(agent: &str, scenario: Scenario, tape: &Path) -> Result<(), String> {
    let root = tempfile::tempdir().unwrap();
    let workspace = workspace(root.path());
    let subs = substitutions(&workspace);
    let state = root.path().join("state");
    let executable = agent_tape::install(
        Path::new(env!("CARGO_BIN_EXE_agent-tape")),
        root.path(),
        agent,
        &Config::Replay {
            tape: tape.to_path_buf(),
            state: state.clone(),
            substitutions: subs.clone(),
        },
    )
    .unwrap();
    let result = run(agent, &executable, &workspace, scenario).await;
    let mismatches = agent_tape::mismatches(&state);
    let events = result.map_err(|error| format!("{error}; tape mismatches: {mismatches:?}"))?;
    let expected: Vec<Value> = serde_json::from_slice(
        &std::fs::read(tape.join("events.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let events = normalize(events, &subs);
    let expected = normalize(expected, &subs);
    if events != expected {
        return Err(format!(
            "events differ from the recording\nexpected: {}\nactual:   {}\ntape mismatches: {mismatches:?}",
            serde_json::to_string_pretty(&expected).unwrap(),
            serde_json::to_string_pretty(&events).unwrap()
        ));
    }
    if !mismatches.is_empty() {
        return Err(format!("unexpected driver traffic: {mismatches:?}"));
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn recorded_agent_scenarios_replay() {
    if let Ok(agent) = std::env::var("AGENT_TAPE_RECORD") {
        let real =
            std::env::var("AGENT_TAPE_REAL").expect("AGENT_TAPE_REAL=<path to the agent CLI>");
        record(&agent, Path::new(&real)).await;
    }
    let Ok(agents) = std::fs::read_dir(tapes_root()) else {
        println!("no recorded agent tapes yet");
        return;
    };
    let mut failures = Vec::new();
    let mut agents: Vec<_> = agents
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    agents.sort();
    for agent_dir in agents.into_iter().filter(|path| path.is_dir()) {
        let agent = agent_dir
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        for scenario in Scenario::ALL {
            let tape = agent_dir.join(scenario.name());
            if !tape.join("events.json").is_file() {
                continue;
            }
            match replay(&agent, scenario, &tape).await {
                Ok(()) => println!("replayed {agent}/{}", scenario.name()),
                Err(error) => failures.push(format!("{agent}/{}: {error}", scenario.name())),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Exercise the native driver's session launch and actual MCP discovery without a model turn.
#[tokio::test]
#[ignore = "requires a configured agent CLI and python3"]
async fn native_phone_tool_discovery() {
    use std::time::Duration;
    let name = std::env::var("DOGCODES_TEST_AGENT").unwrap();
    let executable = PathBuf::from(std::env::var_os("DOGCODES_TEST_AGENT_CLI").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("discovered");
    let browser_marker = dir.path().join("browser");
    let both = std::env::var_os("DOGCODES_TEST_BROWSER_TOO").is_some();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let ready = tokio::time::timeout(Duration::from_secs(45), connect(&name, &executable))
        .await
        .unwrap()
        .unwrap();
    let server = ready
        .prepare_app_mcp(driver_api::AppMcp {
            name: "dogcodes_phone".into(),
            command: std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .map(|dir| {
                    dir.join(if cfg!(windows) {
                        "python.exe"
                    } else {
                        "python3"
                    })
                })
                .find(|p| p.is_file())
                .expect("python3")
                .to_string_lossy()
                .into_owned(),
            args: vec![
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/phone_mcp.py").into(),
                marker.to_string_lossy().into_owned(),
            ],
            directory: dir.path().to_string_lossy().into_owned(),
        })
        .unwrap();
    let mut servers = vec![server];
    if both {
        let mut browser = servers[0].clone();
        browser.name = "dogcodes_browser".into();
        browser.args[1] = browser_marker.to_string_lossy().into_owned();
        browser.args.push("browser_status".into());
        servers.push(browser);
    }
    let session = tokio::time::timeout(
        Duration::from_secs(45),
        ready.create_session(SessionRequest {
            working_directory: workspace.to_string_lossy().into_owned(),
            additional_directories: vec![],
            permission_mode: None,
            app_mcps: servers,
        }),
    )
    .await
    .unwrap()
    .unwrap();
    let invoke = std::env::var_os("DOGCODES_TEST_AGENT_TURN").is_some();
    let result = tokio::time::timeout(Duration::from_secs(if invoke { 90 } else { 25 }), async {
        if invoke {
            let mut stream = ready.prompt(&session, PromptRequest {
                working_directory:workspace.to_string_lossy().into_owned(), prompt:"Use the dogcodes_phone device_snapshot MCP tool once, with no arguments, to read the test device. Use only that tool. If unavailable, report it. Reply briefly.".into(),
                additional_directories:vec![], permission_mode:None, attachments:vec![], context:vec![],
            }).await.unwrap();
            let mut reply = String::new();
            while let Some(event) = stream.next().await {
                match event.unwrap() {
                    DriverEvent::ApprovalRequested {native_request_id,tool_name,options,..} => {
                        let role = if tool_name.contains("device_snapshot") { ApprovalSemanticRole::ApproveOnce } else {ApprovalSemanticRole::Reject};
                        let choice = options.iter().find(|o|o.semantic_role == role).expect("a scoped approval option");
                        ready.respond_to_interaction(&session,&native_request_id,&choice.option_id).await.unwrap();
                    }
                    DriverEvent::TextDelta { text, .. } => reply.push_str(&text),
                    DriverEvent::TurnFailed { reason } => panic!("native turn failed: {reason}"),
                    _ => {}
                }
            }
            assert!(marker.with_extension("called").exists(), "native agent did not call the test device: {reply}");
        } else {
            while !marker.exists() || (both && !browser_marker.exists()) { tokio::time::sleep(Duration::from_millis(100)).await; }
        }
    }).await;
    ready.shutdown(session).await.unwrap();
    result.expect("native agent Phone Use check timed out");
}
