//! A recording made through the shim replays the same driver behavior
//! without the agent, from another workspace path.
#![cfg(unix)]

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use agent_tape::{Config, tape::Substitutions};
use codex_driver::CodexDriver;
use driver_api::{AgentDriver, DriverEvent, PromptRequest, SessionRequest};
use tokio_stream::StreamExt;

/// Speaks enough of the Codex app-server protocol for one turn with an
/// approval, and echoes the workspace so path placeholders are exercised.
const PEER: &str = r#"#!/usr/bin/env python3
import json, os, sys
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "runs"), "a") as runs:
    runs.write("run\n")
def emit(value):
    sys.stdout.write(json.dumps(value) + "\n"); sys.stdout.flush()
cwd = None
for line in sys.stdin:
    request = json.loads(line)
    method, rid = request.get("method"), request.get("id")
    if method is None or method == "initialized":
        continue
    if method == "initialize":
        emit({"id": rid, "result": {"userAgent": "peer/1"}})
    elif method == "account/read":
        emit({"id": rid, "result": {"account": {"type": "chatgpt", "email": "me@example.com"}, "requiresOpenaiAuth": True}})
    elif method == "config/read":
        emit({"id": rid, "result": {"config": {}}})
    elif method in ("thread/start", "thread/resume"):
        cwd = request["params"].get("cwd")
        emit({"id": rid, "result": {"thread": {"id": "peer-thread", "status": "idle", "cwd": cwd, "owner": {"email": "me@example.com"}}}})
    elif method == "turn/start":
        emit({"id": rid, "result": {"turn": {"id": "peer-turn", "status": "inProgress"}}})
        emit({"id": "approval-1", "method": "item/commandExecution/requestApproval", "params": {"itemId": "cmd-1", "command": "ls " + cwd}})
        answer = json.loads(sys.stdin.readline())
        decision = answer.get("result", {}).get("decision")
        emit({"method": "item/agentMessage/delta", "params": {"itemId": "m1", "delta": decision + " in " + cwd}})
        emit({"method": "turn/completed", "params": {"turn": {"status": "completed"}}})
    elif rid is not None:
        emit({"id": rid, "error": {"code": -32601, "message": "unsupported"}})
"#;

struct Fixture {
    _root: tempfile::TempDir,
    peer: PathBuf,
    tape: PathBuf,
    state: PathBuf,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_path_buf();
        let peer = path.join("peer.py");
        std::fs::write(&peer, PEER).unwrap();
        std::fs::set_permissions(&peer, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            peer,
            tape: path.join("tape"),
            state: path.join("state"),
            root: path,
            _root: root,
        }
    }

    fn workspace(&self, name: &str) -> PathBuf {
        let workspace = self.root.join(name);
        std::fs::create_dir_all(&workspace).unwrap();
        workspace
    }

    fn shim(&self, name: &str, config: &Config) -> PathBuf {
        let directory = self.root.join(name);
        std::fs::create_dir_all(&directory).unwrap();
        agent_tape::install(
            Path::new(env!("CARGO_BIN_EXE_agent-tape")),
            &directory,
            "codex",
            config,
        )
        .unwrap()
    }

    fn runs(&self) -> usize {
        std::fs::read_to_string(self.root.join("runs")).map_or(0, |runs| runs.lines().count())
    }
}

fn substitutions(workspace: &Path) -> Substitutions {
    let mut pairs = vec![(
        "{{WORKSPACE}}".to_owned(),
        workspace.to_string_lossy().into_owned(),
    )];
    if let Ok(canonical) = workspace.canonicalize() {
        pairs.push((
            "{{WORKSPACE}}".into(),
            canonical.to_string_lossy().into_owned(),
        ));
    }
    Substitutions(pairs)
}

/// One turn whose command approval is declined; events with the workspace
/// path written as `<ws>` so runs from different paths compare equal.
async fn scenario(executable: &Path, workspace: &Path) -> Result<Vec<String>, String> {
    let driver =
        CodexDriver::new(executable, "tape".into(), "tape".into()).map_err(|e| e.to_string())?;
    let directory = workspace.to_string_lossy().into_owned();
    let session = driver
        .create_session(SessionRequest {
            app_mcps: vec![],
            permission_mode: None,
            additional_directories: vec![],
            working_directory: directory.clone(),
        })
        .await
        .map_err(|e| e.to_string())?;
    let mut stream = driver
        .prompt(
            &session,
            PromptRequest {
                attachments: vec![],
                permission_mode: None,
                additional_directories: vec![],
                prompt: "list files".into(),
                working_directory: directory.clone(),
                context: vec![],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        let event = event.map_err(|e| e.to_string())?;
        if let DriverEvent::ApprovalRequested {
            native_request_id, ..
        } = &event
        {
            driver
                .respond_to_interaction(&session, native_request_id, "decline")
                .await
                .map_err(|e| e.to_string())?;
        }
        events.push(format!("{event:?}"));
    }
    driver.shutdown(session).await.map_err(|e| e.to_string())?;
    let canonical = workspace
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    Ok(events
        .into_iter()
        .map(|event| {
            event
                .replace(&canonical, "<ws>")
                .replace(&directory, "<ws>")
        })
        .collect())
}

#[tokio::test]
async fn replay_reproduces_a_recorded_turn_without_the_agent() {
    let fixture = Fixture::new();
    let source_workspace = fixture.workspace("recorded");
    let shim_path = fixture.shim(
        "record",
        &Config::Record {
            real: fixture.peer.clone(),
            tape: fixture.tape.clone(),
            substitutions: substitutions(&source_workspace),
            env: vec![],
        },
    );
    let expected_events = scenario(&shim_path, &source_workspace).await.unwrap();
    assert!(
        expected_events
            .iter()
            .any(|event| event.contains("decline in <ws>")),
        "{expected_events:#?}"
    );
    let tape = std::fs::read_to_string(fixture.tape.join("0001.jsonl")).unwrap();
    assert!(tape.contains("{{WORKSPACE}}") && !tape.contains(&*source_workspace.to_string_lossy()));
    assert!(tape.contains(r#""email":"[REDACTED]""#) && !tape.contains("me@example.com"));
    let runs = fixture.runs();

    let other_workspace = fixture.workspace("replayed");
    let player_path = fixture.shim(
        "replay",
        &Config::Replay {
            tape: fixture.tape.clone(),
            state: fixture.state.clone(),
            substitutions: substitutions(&other_workspace),
        },
    );
    let actual_events = scenario(&player_path, &other_workspace).await.unwrap();
    assert_eq!(actual_events, expected_events);
    assert_eq!(fixture.runs(), runs, "replay must not start the agent");
    assert!(agent_tape::mismatches(&fixture.state).is_empty());
}

#[tokio::test]
async fn replay_reports_driver_behavior_the_tape_never_saw() {
    let fixture = Fixture::new();
    let workspace = fixture.workspace("work");
    let shim_path = fixture.shim(
        "record",
        &Config::Record {
            real: fixture.peer.clone(),
            tape: fixture.tape.clone(),
            substitutions: substitutions(&workspace),
            env: vec![],
        },
    );
    scenario(&shim_path, &workspace).await.unwrap();
    // Pretend the recording saw a resume: the driver's thread/start is now unexpected.
    let path = fixture.tape.join("0001.jsonl");
    let tape = std::fs::read_to_string(&path)
        .unwrap()
        .replace("thread/start", "thread/resume");
    std::fs::write(&path, tape).unwrap();

    let player_path = fixture.shim(
        "replay",
        &Config::Replay {
            tape: fixture.tape.clone(),
            state: fixture.state.clone(),
            substitutions: substitutions(&workspace),
        },
    );
    assert!(scenario(&player_path, &workspace).await.is_err());
    let reports = agent_tape::mismatches(&fixture.state);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(reports[0].contains("call:thread/resume"), "{}", reports[0]);
}
