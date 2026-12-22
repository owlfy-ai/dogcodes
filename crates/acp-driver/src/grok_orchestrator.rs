//! Grok's stdio server ignores the top-level system prompt and tool switches.
//! Use one owned process per turn, resuming the private native session by ID.
use super::{
    AgentDriver, DriverError, DriverEvent, DriverEventStream, ENV_ALLOWLIST, ExecutorRef,
    HubPromptRequest, Pipe, SessionHandle, SessionRequest, TargetExecutable,
};
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

type Events = mpsc::Sender<Result<DriverEvent, DriverError>>;

// streaming-json also carries thoughts, tool arguments and tool results. Only
// Grok's public text events belong to the assistant message.
async fn read_answer(stdout: impl AsyncRead + Unpin, tx: &Events) -> Result<(), DriverError> {
    const LIMIT: u64 = 1024 * 1024;
    let mut reader = BufReader::new(stdout.take(LIMIT + 1));
    let mut line = String::new();
    let mut ended = false;
    let mut answered = false;
    loop {
        line.clear();
        if reader
            .read_line(&mut line)
            .await
            .map_err(|_| unavailable())?
            == 0
        {
            break;
        }
        if reader.get_ref().limit() == 0 || ended {
            return Err(unavailable());
        }
        let event: serde_json::Value = serde_json::from_str(&line).map_err(|_| unavailable())?;
        match event["type"].as_str() {
            Some("text") => {
                let text = event["data"].as_str().ok_or_else(unavailable)?;
                answered |= !text.trim().is_empty();
                tx.send(Ok(DriverEvent::TextDelta {
                    item_id: "answer".into(),
                    text: text.to_owned(),
                }))
                .await
                .map_err(|_| unavailable())?;
            }
            // Grok can inspect a supplied directory with a native file
            // read, without going through the planner's inspect_project.
            Some("tool_call")
                if event["toolName"] == "read_file"
                    || matches!(event["kind"].as_str(), Some("read" | "search")) =>
            {
                tx.send(Ok(DriverEvent::Presentation {
                    item_id: "project-read".into(),
                    data: serde_json::json!({"type":"tool","name":"inspect_project"}),
                }))
                .await
                .map_err(|_| unavailable())?;
            }
            Some("end") => {
                if event["stopReason"] != "end_turn"
                    || event["isError"] == true
                    || event["toolCalls"]
                        .as_array()
                        .is_some_and(|calls| !calls.is_empty())
                {
                    return Err(unavailable());
                }
                ended = true;
            }
            Some("error") | None => return Err(unavailable()),
            _ => {}
        }
    }
    if !ended || !answered {
        return Err(unavailable());
    }
    Ok(())
}

pub(super) struct GrokText {
    executor: ExecutorRef,
    executable: TargetExecutable,
    handle: SessionHandle,
    pending: Mutex<Option<agent_runtime::TargetCommand>>,
    profile: Mutex<Option<tempfile::TempDir>>,
    cancel: tokio::sync::watch::Sender<bool>,
    started: std::sync::atomic::AtomicBool,
}

fn unavailable() -> DriverError {
    DriverError::Protocol("Grok text session unavailable".into())
}

impl GrokText {
    pub(super) fn new(executor: ExecutorRef, executable: TargetExecutable) -> Self {
        Self {
            executor,
            executable,
            handle: SessionHandle::scoped(uuid::Uuid::now_v7().to_string()),
            pending: Mutex::new(None),
            profile: Mutex::new(None),
            started: Default::default(),
            cancel: tokio::sync::watch::channel(false).0,
        }
    }
}

#[async_trait::async_trait]
impl AgentDriver for GrokText {
    fn executor(&self) -> &ExecutorRef {
        &self.executor
    }
    fn driver_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }
    fn execution_target(&self) -> agent_runtime::SharedTarget {
        self.executable.target.clone()
    }
    fn supports_orchestrator(&self) -> bool {
        self.execution_target().is_local()
    }
    fn supports_planning_mcp(&self) -> bool {
        self.supports_orchestrator()
    }
    async fn create_session(&self, _: SessionRequest) -> Result<SessionHandle, DriverError> {
        Err(unavailable())
    }
    async fn create_orchestrator_session(
        &self,
        directory: &str,
        model: Option<&str>,
        thinking: Option<&str>,
        system: &str,
    ) -> Result<SessionHandle, DriverError> {
        self.create_planning_session(directory, model, thinking, system, None)
            .await
    }
    async fn create_planning_session(
        &self,
        directory: &str,
        model: Option<&str>,
        thinking: Option<&str>,
        system: &str,
        server: Option<&driver_api::AppMcp>,
    ) -> Result<SessionHandle, DriverError> {
        if !self.supports_orchestrator() || *self.cancel.borrow() {
            return Err(unavailable());
        }
        let path = driver_api::orchestrator_instructions(directory, system)?;
        let mut command = self.executable.command();
        for variable in ENV_ALLOWLIST {
            command.inherit(variable);
        }
        if let Some(mcp) = server {
            if !mcp.is_planner() {
                return Err(unavailable());
            }
            // Grok skips project MCP in untrusted directories. Never persist
            // trust for a temporary path or edit the user's MCP registry.
            let config =
                planner_home(self.execution_target().as_ref()).map_err(|_| unavailable())?;
            let text = format!(
                "[mcp_servers.dogcodes_orchestrator]\ncommand = {}\nargs = {}\nenabled = true\n",
                serde_json::json!(mcp.command),
                serde_json::json!(mcp.args)
            );
            std::fs::write(config.path().join("config.toml"), text).map_err(|_| unavailable())?;
            command.env("GROK_HOME", config.path());
            *self.profile.lock().expect("Grok profile") = Some(config);
            command.args([
                "--permission-mode",
                "dontAsk",
                "--allow",
                "mcp__dogcodes_orchestrator__*",
            ]);
        } else {
            command.args(["--deny", "*"]);
        }
        command
            .current_dir(agent_runtime::external_path(directory))
            .args([
                "--tools",
                "",
                "--no-memory",
                "--no-subagents",
                "--disable-web-search",
                "--max-turns",
                if server.is_some() { "16" } else { "1" },
                "--output-format",
                "streaming-json",
                "--system-prompt-file",
            ])
            .arg(agent_runtime::external_path(path))
            .stdio(Pipe::Piped, Pipe::Piped, Pipe::Null);
        if let Some(id) = model {
            command.args(["--model", id]);
        }
        if let Some(id) = thinking {
            command.args(["--reasoning-effort", id]);
        }

        *self.pending.lock().expect("Grok text session") = Some(command);
        Ok(self.handle.clone())
    }
    async fn prompt(
        &self,
        handle: &SessionHandle,
        request: HubPromptRequest,
    ) -> Result<DriverEventStream, DriverError> {
        let mut stop = self.cancel.subscribe();
        if !self.handle.same_scope(handle)
            || *stop.borrow()
            || !request.attachments.is_empty()
            || !request.context.is_empty()
            || !request.additional_directories.is_empty()
            || request.permission_mode.is_some()
        {
            return Err(unavailable());
        }
        let mut command = self
            .pending
            .lock()
            .expect("Grok text session")
            .clone()
            .ok_or_else(unavailable)?;
        let resume = self.started.swap(true, std::sync::atomic::Ordering::AcqRel);
        command.args([
            if resume { "--resume" } else { "--session-id" },
            &self.handle.native_session_id,
            "-p",
        ]);
        let mut child = command.spawn().map_err(|_| unavailable())?;
        let mut input = child.stdin.take().ok_or_else(unavailable)?;
        let stdout = child.stdout.take().ok_or_else(unavailable)?;
        let (tx, rx) = mpsc::channel(32);
        tokio::spawn(async move {
            let run = async {
                let send = async {
                    input
                        .write_all(request.prompt.as_bytes())
                        .await
                        .map_err(|_| unavailable())?;
                    input.shutdown().await.map_err(|_| unavailable())?;
                    drop(input);
                    Ok(())
                };
                // Keep process-tree retirement and require both a valid end
                // event and a successful exit before committing the answer.
                let wait = async {
                    let output = child.wait_with_output(0).await.map_err(|_| unavailable())?;
                    if !output.status.success() {
                        return Err(unavailable());
                    }
                    Ok(())
                };
                tokio::try_join!(send, read_answer(stdout, &tx), wait)?;
                Ok(DriverEvent::TurnCompleted {
                    summary: String::new(),
                })
            };
            let result = tokio::select! {
                result = run => result,
                _ = stop.changed() => Err(unavailable()),
                _ = tx.closed() => return,
            };
            let _ = tx.send(result).await;
        });
        Ok(Box::pin(ReceiverStream::new(rx)))
    }
    async fn interrupt(&self, handle: &SessionHandle) -> Result<(), DriverError> {
        if !self.handle.same_scope(handle) {
            return Err(unavailable());
        }
        self.cancel.send_replace(true);
        self.pending.lock().expect("Grok text session").take();
        Ok(())
    }
    async fn shutdown(&self, handle: SessionHandle) -> Result<(), DriverError> {
        self.interrupt(&handle).await
    }
}

fn planner_home(target: &dyn agent_runtime::ExecutionTarget) -> std::io::Result<tempfile::TempDir> {
    use std::path::PathBuf;
    let mut builder = tempfile::Builder::new();
    builder.prefix("dogcodes-grok-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let profile = builder.tempdir()?;
    // Let the CLI use its own selected account. Do not read or copy tokens.
    let source = target
        .inherited("GROK_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            target
                .inherited("HOME")
                .or_else(|| target.inherited("USERPROFILE"))
                .map(|h| PathBuf::from(h).join(".grok"))
        });
    if let Some(auth) = source
        .map(|p| p.join("auth.json"))
        .filter(|p| p.is_absolute() && p.is_file())
    {
        let link = profile.path().join("auth.json");
        #[cfg(unix)]
        std::os::unix::fs::symlink(auth, link)?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(auth, link)?;
    }
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_public_text_and_a_file_read_indicator_cross_the_stream() {
        let input = br#"{"type":"thought","data":"private"}
{"type":"tool_call","toolName":"read_file","rawInput":"private"}
{"type":"tool_call_update","rawOutput":"private"}
{"type":"text","data":"answer"}
{"type":"end","stopReason":"end_turn"}
"#;
        let (tx, mut rx) = mpsc::channel(8);
        read_answer(&input[..], &tx).await.unwrap();
        assert!(
            matches!(rx.try_recv(), Ok(Ok(DriverEvent::Presentation { data, .. }))
            if data == serde_json::json!({"type":"tool","name":"inspect_project"}))
        );
        assert!(
            matches!(rx.try_recv(), Ok(Ok(DriverEvent::TextDelta { text, .. })) if text=="answer")
        );
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn never_completes_a_partial_failed_or_unresolved_answer() {
        for end in [
            "",
            r#"{"type":"error"}"#,
            r#"{"type":"end","stopReason":"cancelled"}"#,
            r#"{"type":"end","stopReason":"end_turn","isError":true}"#,
            r#"{"type":"end","stopReason":"end_turn","toolCalls":[{}]}"#,
        ] {
            let (tx, mut rx) = mpsc::channel(4);
            let input = format!("{}\n{end}", r#"{"type":"text","data":"part"}"#);
            assert!(read_answer(input.as_bytes(), &tx).await.is_err());
            assert!(
                matches!(rx.try_recv(), Ok(Ok(DriverEvent::TextDelta { text, .. })) if text == "part")
            );
            assert!(rx.try_recv().is_err());
        }
    }
}
