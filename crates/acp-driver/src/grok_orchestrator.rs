//! Grok's stdio server ignores the top-level system prompt and tool switches.
//! Use the local single-turn interface with an owned process and bounded output.
use super::{
    AgentDriver, DriverError, DriverEvent, DriverEventStream, ENV_ALLOWLIST, ExecutorRef,
    HubPromptRequest, Pipe, SessionHandle, SessionRequest, TargetExecutable,
};
use std::sync::Mutex;
use tokio::io::AsyncWriteExt;

pub(super) struct GrokText {
    executor: ExecutorRef,
    executable: TargetExecutable,
    handle: SessionHandle,
    pending: Mutex<Option<agent_runtime::TargetCommand>>,
    cancel: tokio::sync::watch::Sender<bool>,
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
        if let Some(mcp) = server {
            if !mcp.is_planner() {
                return Err(unavailable());
            }
            let config = std::path::Path::new(directory).join(".grok");
            std::fs::create_dir(&config).map_err(|_| unavailable())?;
            let text = format!(
                "[mcp_servers.dogcodes_orchestrator]\ncommand = {}\nargs = {}\nenabled = true\n",
                serde_json::json!(mcp.command),
                serde_json::json!(mcp.args)
            );
            std::fs::write(config.join("config.toml"), text).map_err(|_| unavailable())?;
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
                "json",
                "--system-prompt-file",
            ])
            .arg(agent_runtime::external_path(path))
            .stdio(Pipe::Piped, Pipe::Piped, Pipe::Null);
        for variable in ENV_ALLOWLIST {
            command.inherit(variable);
        }
        if let Some(id) = model {
            command.args(["--model", id]);
        }
        if let Some(id) = thinking {
            command.args(["--reasoning-effort", id]);
        }
        command.arg("-p");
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
        let command = self
            .pending
            .lock()
            .expect("Grok text session")
            .take()
            .ok_or_else(unavailable)?;
        let mut child = command.spawn().map_err(|_| unavailable())?;
        let mut input = child.stdin.take().ok_or_else(unavailable)?;
        let run = async {
            let send = async {
                input.write_all(request.prompt.as_bytes()).await?;
                input.shutdown().await?;
                drop(input);
                Ok::<(), std::io::Error>(())
            };
            let ((), output) = tokio::try_join!(send, child.wait_with_output(1024 * 1024))
                .map_err(|_| unavailable())?;
            if !output.status.success() {
                return Err(unavailable());
            }
            let result: serde_json::Value =
                serde_json::from_slice(&output.stdout).map_err(|_| unavailable())?;
            if result["stopReason"] != "end_turn"
                || result["isError"] == true
                || result["toolCalls"]
                    .as_array()
                    .is_some_and(|calls| !calls.is_empty())
            {
                return Err(unavailable());
            }
            result["text"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(unavailable)
        };
        let text = tokio::select! {
            result=run=>result?,
            _=stop.changed()=>return Err(unavailable()),
        };
        Ok(Box::pin(futures::stream::iter([
            Ok(DriverEvent::TextDelta {
                item_id: "answer".into(),
                text,
            }),
            Ok(DriverEvent::TurnCompleted {
                summary: String::new(),
            }),
        ])))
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
