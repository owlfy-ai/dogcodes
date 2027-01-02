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
    // A project inspection can generate many large tool updates. Bound both
    // the allocation per line and the whole wire stream, separately from text.
    const FRAME: u64 = 1024 * 1024;
    const TOTAL: usize = 16 * 1024 * 1024;
    let mut reader = BufReader::new(stdout);
    let mut bytes = 0;
    let mut line = String::new();
    let mut ended = false;
    let mut answered = false;
    loop {
        line.clear();
        let size = (&mut reader)
            .take(FRAME + 1)
            .read_line(&mut line)
            .await
            .map_err(|_| interrupted("read", bytes))?;
        if size == 0 {
            break;
        }
        bytes += size;
        if size as u64 > FRAME || bytes > TOTAL {
            return Err(interrupted("wire_limit", bytes));
        }
        if line.trim().is_empty() {
            continue;
        }
        if ended {
            return Err(interrupted("after_end", bytes));
        }
        let event: serde_json::Value =
            serde_json::from_str(&line).map_err(|_| interrupted("invalid_frame", bytes))?;
        match event["type"].as_str() {
            Some("text") => {
                let text = event["data"]
                    .as_str()
                    .ok_or_else(|| interrupted("invalid_text", bytes))?;
                answered |= !text.trim().is_empty();
                tx.send(Ok(DriverEvent::TextDelta {
                    item_id: "answer".into(),
                    text: text.to_owned(),
                }))
                .await
                .map_err(|_| unavailable())?;
            }
            Some("tool_call")
                if event["toolName"]
                    .as_str()
                    .is_some_and(driver_api::native_search) =>
            {
                tx.send(Ok(DriverEvent::Presentation {
                    item_id: "search".into(),
                    data: serde_json::json!({"type":"tool","name":"web_search"}),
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
            Some("error" | "end") if event["type"] == "error" || event["isError"] == true => {
                // Never log vendor payloads or classify a tool result as quota.
                agent_runtime::record_diagnostic("grok_bot_stream", "provider_error");
                if ["message", "error", "data"]
                    .iter()
                    .filter_map(|key| event[*key].as_str())
                    .any(driver_api::explicitly_reports_quota_exhaustion)
                {
                    return Err(DriverError::QuotaExhausted {
                        resets_at_unix: None,
                    });
                }
                return Err(unavailable());
            }
            Some("end") => {
                match event["stopReason"].as_str() {
                    Some("end_turn") => {}
                    Some("max_turns" | "max_tokens" | "length") => {
                        return Err(interrupted("generation_limit", bytes));
                    }
                    Some("tool_use" | "tool_calls") => {
                        return Err(interrupted("unfinished_tool", bytes));
                    }
                    _ => {
                        agent_runtime::record_diagnostic("grok_bot_stream", "stopped");
                        return Err(unavailable());
                    }
                }
                if event["toolCalls"]
                    .as_array()
                    .is_some_and(|calls| !calls.is_empty())
                {
                    return Err(interrupted("unfinished_tool", bytes));
                }
                ended = true;
            }
            None => return Err(interrupted("invalid_frame", bytes)),
            _ => {}
        }
    }
    if !ended {
        return Err(interrupted("missing_end", bytes));
    }
    if !answered {
        return Err(interrupted("empty", bytes));
    }
    Ok(())
}

fn interrupted(reason: &'static str, bytes: usize) -> DriverError {
    agent_runtime::record_diagnostic("grok_bot_stream", &format!("reason={reason} bytes={bytes}"));
    DriverError::Disconnected("incomplete Grok response".into())
}

pub(super) struct GrokText {
    executor: ExecutorRef,
    executable: TargetExecutable,
    handle: SessionHandle,
    pending: Mutex<Option<agent_runtime::TargetCommand>>,
    profile: Mutex<Option<tempfile::TempDir>>,
    directory: std::sync::OnceLock<std::path::PathBuf>,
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
            directory: Default::default(),
            started: std::sync::atomic::AtomicBool::default(),
            cancel: tokio::sync::watch::channel(false).0,
        }
    }
}

// The Bot has its own GROK_HOME. Never consult the account-wide session
// directory, or treat account quota as the usage of this conversation.
#[async_trait::async_trait]
impl driver_api::QuotaProvider for GrokText {
    fn executor(&self) -> &ExecutorRef {
        &self.executor
    }
    async fn read_quota(&self, _: Option<&str>) -> Result<driver_api::QuotaSnapshot, DriverError> {
        Err(unavailable())
    }
    async fn read_session_usage(
        &self,
        id: &str,
    ) -> Option<driver_api::usage::SessionUsageSnapshot> {
        if id != self.handle.native_session_id || !self.execution_target().is_local() {
            return None;
        }
        let home = self.profile.lock().ok()?.as_ref()?.path().to_owned();
        let directory = self.directory.get()?.clone();
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            super::request_usage::read_native("grok", &directory, &id, Some(&home))
        })
        .await
        .ok()
        .flatten()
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
    fn session_usage_provider(
        self: std::sync::Arc<Self>,
    ) -> Option<std::sync::Arc<dyn driver_api::QuotaProvider>> {
        Some(self)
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
        let search = server.is_some_and(driver_api::AppMcp::lead_search);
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
            self.directory
                .set(directory.into())
                .map_err(|_| unavailable())?;
            *self.profile.lock().expect("Grok profile") = Some(config);
            command.args([
                "--permission-mode",
                "dontAsk",
                "--allow",
                if search {
                    "mcp__dogcodes_orchestrator__*,web_search,web_fetch"
                } else {
                    "mcp__dogcodes_orchestrator__*"
                },
            ]);
        } else {
            command.args(["--deny", "*", "--max-turns", "1"]);
        }
        if !search {
            command.arg("--disable-web-search");
        }
        command
            .current_dir(agent_runtime::external_path(directory))
            .args([
                "--tools",
                if search { "web_search,web_fetch" } else { "" },
                "--no-memory",
                "--no-subagents",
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
                let wait = async { child.wait_with_output(0).await.map_err(|_| unavailable()) };
                let ((), (), output) = tokio::try_join!(send, read_answer(stdout, &tx), wait)?;
                if !output.status.success() {
                    agent_runtime::record_diagnostic("grok_bot_stream", "unsuccessful_exit");
                    return Err(unavailable());
                }
                Ok(DriverEvent::TurnCompleted {
                    summary: String::new(),
                })
            };
            let result = tokio::select! {
                result = run => result,
                _ = stop.changed() => Err(unavailable()),
                () = tx.closed() => return,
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
    async fn large_tool_updates_do_not_use_the_answer_budget() {
        let frame = serde_json::json!({"type":"tool_call_update","rawOutput":"x".repeat(120_000)})
            .to_string();
        let wire = format!(
            "{}{}\n{}\n",
            (frame + "\n").repeat(10),
            r#"{"type":"text","data":"done"}"#,
            r#"{"type":"end","stopReason":"end_turn"}"#
        );
        let (tx, mut rx) = mpsc::channel(2);
        read_answer(wire.as_bytes(), &tx).await.unwrap();
        assert!(matches!(rx.try_recv(), Ok(Ok(DriverEvent::TextDelta {text,..})) if text=="done"));
        assert!(rx.try_recv().is_err());
        let huge = "x".repeat(1_048_577);
        assert!(matches!(
            read_answer(huge.as_bytes(), &tx).await,
            Err(DriverError::Disconnected(_))
        ));
    }

    #[tokio::test]
    async fn distinguishes_quota_cancel_and_stream_loss() {
        let (tx, _) = mpsc::channel(2);
        let quota = br#"{"type":"error","message":"usage limit reached"}"#;
        assert!(matches!(
            read_answer(&quota[..], &tx).await,
            Err(DriverError::QuotaExhausted { .. })
        ));
        let cancel = br#"{"type":"end","stopReason":"cancelled"}"#;
        assert!(matches!(
            read_answer(&cancel[..], &tx).await,
            Err(DriverError::Protocol(_))
        ));
        let limit = br#"{"type":"end","stopReason":"max_turns"}"#;
        assert!(matches!(
            read_answer(&limit[..], &tx).await,
            Err(DriverError::Disconnected(_))
        ));
    }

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
