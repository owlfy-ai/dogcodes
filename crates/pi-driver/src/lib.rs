//! Pi's documented, long-lived RPC protocol (0.87+). No SDK subprocess wrapper.
mod events;
mod mcp;
mod metadata;
#[cfg(all(test, unix))]
mod metadata_tests;
mod request_usage;
#[cfg(test)]
mod retained_readiness_tests;
mod selection;
mod sessions;
mod steering;
mod transport;
use agent_domain::{ExecutorRef, ProviderId, QuestionAnswer};
use agent_runtime::TargetExecutable;
use async_trait::async_trait;
use driver_api::{
    AgentDriver, DriverError, DriverEventStream, ModelCatalog, PermissionCatalog, PromptRequest,
    SessionHandle, SessionRequest, SessionResumeCapability, attachments,
};
use serde_json::{Value, json};
use sessions::stale_scope;
use std::{collections::HashMap, fmt::Write, sync::Arc};
use tokio::sync::{Mutex, watch};
use tokio_stream::wrappers::UnboundedReceiverStream;
use transport::Connection;

#[derive(Clone)]
struct Session {
    connection: Arc<Connection>,
    workspace: SessionRequest,
}
struct PendingPromptDispatch {
    connection: Arc<Connection>,
    sent: bool,
}
impl Drop for PendingPromptDispatch {
    fn drop(&mut self) {
        if !self.sent {
            self.connection.request_close();
        }
    }
}
pub struct PiDriver {
    executor: ExecutorRef,
    executable: TargetExecutable,
    version: Option<String>,
    sessions: Mutex<HashMap<String, Session>>,
    stopping: watch::Sender<bool>,
    restore_gates: std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>,
    retired_handles: std::sync::Mutex<HashMap<String, SessionHandle>>,
    catalog_probe: Arc<Mutex<()>>,
    ready_connection: Arc<Mutex<Option<Connection>>>,
}
impl Drop for PiDriver {
    fn drop(&mut self) {
        self.stopping.send_replace(true);
    }
}
impl PiDriver {
    fn permissions(&self) -> PermissionCatalog {
        let mut modes = vec![(
            "native",
            "backendText.m0406c17d",
            "backendText.mb667b333",
            true,
        )];
        // Only expose the restricted tool list on a locally verified CLI generation.
        if self.runs_on_this_machine()
            && self
                .version
                .as_deref()
                .and_then(|s| semver::Version::parse(s.trim_start_matches('v')).ok())
                .is_some_and(|version| version >= semver::Version::new(1, 10, 0))
        {
            modes.push((
                "inspect",
                "permissionPicker.mode.read",
                "permissionPicker.description.piInspect",
                false,
            ));
        }
        PermissionCatalog::new("native", &modes)
    }
}
fn model_id(value: &Value) -> Option<String> {
    Some(format!(
        "{}/{}",
        value["provider"].as_str()?,
        value["id"].as_str()?
    ))
}
fn session_request(cwd: &str) -> SessionRequest {
    SessionRequest {
        working_directory: cwd.into(),
        additional_directories: vec![],
        app_mcps: vec![],
        permission_mode: None,
    }
}
impl PiDriver {
    pub fn new(
        installation: &str,
        executable: impl Into<TargetExecutable>,
        version: Option<String>,
    ) -> Result<Self, agent_domain::DomainError> {
        Ok(Self {
            executor: ExecutorRef {
                provider_id: ProviderId::parse("pi")?,
                installation_id: Some(installation.to_owned()),
                account_id: None,
            },
            executable: executable.into(),
            version,
            sessions: Mutex::new(HashMap::new()),
            stopping: watch::channel(false).0,
            restore_gates: std::sync::Mutex::new(HashMap::new()),
            retired_handles: std::sync::Mutex::new(HashMap::new()),
            catalog_probe: Arc::new(Mutex::new(())),
            ready_connection: Arc::new(Mutex::new(None)),
        })
    }
    async fn interrupt_with_timeout(
        &self,
        handle: &SessionHandle,
        timeout: std::time::Duration,
    ) -> Result<(), DriverError> {
        let connection = self.session_for(handle).await?.connection;
        if let Err(error) = connection.abort_turn(handle, timeout).await {
            // The result is uncertain. Retire this process and report failure;
            // never label an unconfirmed stop as a successful interruption.
            let retiring = connection.state.lock().expect("Pi state").disconnected;
            if retiring {
                let _ = self.retire(handle, &connection).await;
            }
            return Err(error);
        }
        Ok(())
    }
    pub async fn probe_ready(executable: impl Into<TargetExecutable>) -> Result<(), DriverError> {
        let executable = executable.into();
        let connection = Connection::spawn(
            &executable,
            &executable.target.temp_directory().to_string_lossy(),
            None,
            true,
        )?;
        let result = Self::check_ready(&connection).await;
        connection.close().await?;
        result
    }

    /// Keep the ephemeral readiness process for compatible default catalog
    /// query. A business session still needs its own cwd and persistent file.
    pub async fn connect_ready(
        installation: &str,
        executable: impl Into<TargetExecutable>,
        version: Option<String>,
    ) -> Result<Self, DriverError> {
        let driver = Self::new(installation, executable, version)
            .map_err(|_| DriverError::Protocol("invalid Pi installation".into()))?;
        let connection = Connection::spawn(
            &driver.executable,
            &driver.executable.target.temp_directory().to_string_lossy(),
            None,
            true,
        )?;
        connection.observe_owner(driver.stopping.subscribe());
        if let Err(error) = Self::check_ready(&connection).await {
            connection.close().await?;
            return Err(error);
        }
        *driver.ready_connection.lock().await = Some(connection);
        Ok(driver)
    }

    async fn check_ready(connection: &Connection) -> Result<(), DriverError> {
        connection.call(json!({"type":"get_state"})).await?;
        let models = connection
            .call(json!({"type":"get_available_models"}))
            .await?;
        if models["models"]
            .as_array()
            .is_none_or(std::vec::Vec::is_empty)
        {
            return Err(DriverError::NotConfigured(
                "Pi has no configured models; use pi /login or configure a provider".into(),
            ));
        }
        Ok(())
    }
    async fn connection(&self, id: &str) -> Result<Arc<Connection>, DriverError> {
        self.sessions
            .lock()
            .await
            .get(id)
            .map(|s| s.connection.clone())
            .ok_or_else(|| DriverError::SessionMissing("Pi session is not resident".into()))
    }
    async fn configure(
        connection: &Connection,
        model: Option<&str>,
        thinking: Option<&str>,
    ) -> Result<Value, DriverError> {
        selection::configure(connection, model, thinking).await
    }
    async fn open(
        &self,
        request: SessionRequest,
        resume: Option<&str>,
        model: Option<&str>,
        thinking: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        self.open_inner(request, resume, model, thinking, None)
            .await
    }
    async fn open_inner(
        &self,
        request: SessionRequest,
        resume: Option<&str>,
        model: Option<&str>,
        thinking: Option<&str>,
        system: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        self.permissions()
            .validate(request.permission_mode.as_deref())?;
        if request
            .app_mcps
            .iter()
            .any(|server| !match server.name.as_str() {
                "dogcodes_orchestrator" => {
                    (system.is_some() || server.lead_search())
                        && server.is_planner()
                        && self.supports_planning_mcp()
                }
                "dogcodes_phone" | "dogcodes_browser" => system.is_none(),
                name => {
                    self.supports_computer_mcp()
                        && name.starts_with("dogcodes_cu_")
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
                        && server.is_computer()
                }
            })
        {
            return Err(DriverError::CapabilityUnavailable(
                "Unsupported app MCP server for Pi".into(),
            ));
        }
        let gate = resume.map(|id| {
            self.restore_gates
                .lock()
                .expect("Pi restore gates")
                .entry(id.into())
                .or_default()
                .clone()
        });
        let _restoring = if let Some(gate) = &gate {
            Some(gate.lock().await)
        } else {
            None
        };
        let existing = if let Some(id) = resume {
            self.sessions.lock().await.get(id).cloned()
        } else {
            None
        };
        if let Some(session) = existing {
            let connection = &session.connection;
            let _admission = connection.admission.lock().await;
            let mcp_changed = session.workspace.app_mcps != request.app_mcps
                || (session.workspace.permission_mode.as_deref() == Some("inspect"))
                    != (request.permission_mode.as_deref() == Some("inspect"));
            if mcp_changed && {
                let state = connection.state.lock().expect("Pi state");
                state.turn.is_some() || state.cancelling
            } {
                return Err(DriverError::Protocol("Pi session is busy".into()));
            }
            if connection.state.lock().expect("Pi state").disconnected || mcp_changed {
                let original = connection.handle().ok_or_else(stale_scope)?;
                connection.request_close();
                connection.confirmed().await;
                self.retire(&original, connection).await?;
            } else {
                if session.workspace != request {
                    return Err(DriverError::CapabilityUnavailable(
                        "Pi workspace changed; rebuild the session".into(),
                    ));
                }
                {
                    let state = connection.state.lock().expect("Pi state");
                    if state.turn.is_some() || state.cancelling {
                        return Err(DriverError::Protocol("Pi session is busy".into()));
                    }
                }
                let state = match Self::configure(connection, model, thinking).await {
                    Ok(state) => state,
                    Err(error) => {
                        let retiring = connection.state.lock().expect("Pi state").disconnected;
                        if retiring {
                            connection.confirmed().await;
                        }
                        return Err(error);
                    }
                };
                let id = resume.expect("existing session has a native id");
                if state["sessionFile"].as_str() != Some(id) {
                    connection.request_close();
                    connection.confirmed().await;
                    return Err(DriverError::SessionIncompatible(
                        "Pi changed the session during reuse".into(),
                    ));
                }
                return connection.handoff(id);
            }
        }
        // On another machine the agent itself reports a missing session file.
        if let Some(id) = resume
            && self.executable.target.is_local()
            && (!std::path::Path::new(id).is_absolute() || !std::path::Path::new(id).is_file())
        {
            return Err(DriverError::SessionMissing(
                "Pi session file is missing".into(),
            ));
        }
        let extension = mcp::Extension::prepare(&self.executable.target, &request.app_mcps).await?;
        let allowed_tools = if system.is_some() && extension.is_some() {
            Some("mcp__dogcodes_orchestrator__*".into())
        } else {
            (request.permission_mode.as_deref() == Some("inspect")).then(|| {
                let mut names = String::from("read,grep,find,ls");
                for mcp in &request.app_mcps {
                    let _ = write!(names, ",mcp__{}__*", mcp.name);
                }
                names
            })
        };
        let connection = Arc::new(Connection::spawn_with_extension(
            &self.executable,
            &request.working_directory,
            resume,
            system.is_some(),
            extension,
            system,
            allowed_tools.as_deref(),
        )?);
        connection.observe_owner(self.stopping.subscribe());
        let result = Self::configure(&connection, model, thinking).await;
        let state = match result {
            Ok(state) => state,
            Err(error) => {
                connection.request_close();
                connection.confirmed().await;
                return Err(error);
            }
        };
        // Pi intentionally has no session file in --no-session mode.
        let Some(id) = (if system.is_some() {
            Some(format!("bot-{}", uuid::Uuid::now_v7()))
        } else {
            state["sessionFile"]
                .as_str()
                .filter(|path| {
                    // A path on the server, which `Path` would judge by this machine's rules.
                    std::path::Path::new(path).is_absolute() || path.starts_with('/')
                })
                .map(str::to_owned)
        }) else {
            connection.request_close();
            connection.confirmed().await;
            return Err(DriverError::Protocol(
                "Pi did not provide a persistent session file".into(),
            ));
        };
        if resume.is_some_and(|expected| expected != id) {
            connection.request_close();
            connection.confirmed().await;
            return Err(DriverError::SessionIncompatible(
                "Pi restored a different session".into(),
            ));
        }
        let mut sessions = self.sessions.lock().await;
        if sessions.contains_key(&id) {
            drop(sessions);
            connection.request_close();
            connection.confirmed().await;
            return Err(DriverError::SessionIncompatible(
                "Pi returned an already owned session file".into(),
            ));
        }
        let handle = match connection.handoff(&id) {
            Ok(handle) => handle,
            Err(error) => {
                drop(sessions);
                connection.request_close();
                connection.confirmed().await;
                return Err(error);
            }
        };
        sessions.insert(
            id,
            Session {
                connection,
                workspace: request,
            },
        );
        Ok(handle)
    }
}

#[async_trait]
impl AgentDriver for PiDriver {
    fn supports_orchestrator(&self) -> bool {
        self.executable.target.is_local()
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
    fn reusable_planning_session(&self) -> bool {
        self.supports_planning_mcp()
    }
    fn supports_planning_mcp(&self) -> bool {
        self.supports_phone_mcp() && self.execution_target().is_local()
    }
    async fn create_planning_session(
        &self,
        directory: &str,
        model: Option<&str>,
        thinking: Option<&str>,
        system: &str,
        server: Option<&driver_api::AppMcp>,
    ) -> Result<SessionHandle, DriverError> {
        if server.is_some_and(|s| !s.is_planner() || !self.supports_planning_mcp()) {
            return Err(DriverError::CapabilityUnavailable(
                "invalid planning capability".into(),
            ));
        }
        self.open_inner(
            SessionRequest {
                app_mcps: server.cloned().into_iter().collect(),
                ..session_request(directory)
            },
            None,
            model,
            thinking,
            Some(system),
        )
        .await
    }
    fn execution_target(&self) -> agent_runtime::SharedTarget {
        self.executable.target.clone()
    }
    fn executor(&self) -> &ExecutorRef {
        &self.executor
    }
    fn driver_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }
    fn native_agent_version(&self) -> Option<&str> {
        self.version.as_deref()
    }
    fn resume_capability(&self) -> SessionResumeCapability {
        SessionResumeCapability::Supported
    }
    fn supports_live_session_reuse(&self) -> bool {
        true
    }
    fn supports_app_mcp(&self) -> bool {
        false
    }
    fn supports_computer_mcp(&self) -> bool {
        self.runs_on_this_machine() && self.supports_phone_mcp()
    }
    fn supports_browser_mcp(&self) -> bool {
        self.supports_phone_mcp()
    }
    fn supports_phone_mcp(&self) -> bool {
        self.version
            .as_deref()
            .and_then(|s| semver::Version::parse(s.trim_start_matches('v')).ok())
            .is_some_and(|version| version >= semver::Version::new(0, 99, 0))
    }
    fn prepare_app_mcp(&self, mcp: driver_api::AppMcp) -> Result<driver_api::AppMcp, DriverError> {
        mcp.for_target(&self.executable.target)
    }
    fn runs_on_this_machine(&self) -> bool {
        self.executable.target.is_local()
    }
    async fn prepare_attachments(
        &self,
        items: &mut [agent_domain::PromptAttachment],
    ) -> Result<(), DriverError> {
        if self.executable.target.is_local() {
            return Ok(());
        }
        attachments::deliver_to_target(&self.executable.target, items).await
    }
    async fn permission_catalog(&self, _: Option<&str>) -> Result<PermissionCatalog, DriverError> {
        Ok(self.permissions())
    }
    async fn create_session(&self, request: SessionRequest) -> Result<SessionHandle, DriverError> {
        self.open(request, None, None, None).await
    }
    async fn create_selected_session(
        &self,
        request: SessionRequest,
        model: Option<&str>,
        thinking: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        self.open(request, None, model, thinking).await
    }
    async fn create_session_with_model(
        &self,
        request: SessionRequest,
        model: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        self.open(request, None, model, None).await
    }
    async fn resume_session(&self, id: &str, cwd: &str) -> Result<SessionHandle, DriverError> {
        self.open(session_request(cwd), Some(id), None, None).await
    }
    async fn resume_selected_session(
        &self,
        id: &str,
        request: SessionRequest,
        model: Option<&str>,
        thinking: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        self.open(request, Some(id), model, thinking).await
    }
    async fn resume_workspace_session(
        &self,
        id: &str,
        request: SessionRequest,
        model: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        self.open(request, Some(id), model, None).await
    }
    async fn model_catalog(&self) -> Result<ModelCatalog, DriverError> {
        self.model_catalog_in_workspace(None, None).await
    }
    async fn model_catalog_for(&self, model: Option<&str>) -> Result<ModelCatalog, DriverError> {
        self.model_catalog_in_workspace(model, None).await
    }
    async fn model_catalog_in_workspace(
        &self,
        model: Option<&str>,
        workspace: Option<&str>,
    ) -> Result<ModelCatalog, DriverError> {
        metadata::read(self, model, workspace).await
    }

    async fn prompt(
        &self,
        handle: &SessionHandle,
        request: PromptRequest,
    ) -> Result<DriverEventStream, DriverError> {
        self.permissions()
            .validate(request.permission_mode.as_deref())?;
        let session = self.session_for(handle).await?;
        let connection = session.connection.clone();
        let _admission = connection.admission.lock().await;
        connection.validate_scope(handle)?;
        if (session.workspace.permission_mode.as_deref() == Some("inspect"))
            != (request.permission_mode.as_deref() == Some("inspect"))
            || session.workspace.working_directory != request.working_directory
            || session.workspace.additional_directories != request.additional_directories
        {
            return Err(DriverError::SessionIncompatible(
                "Pi workspace does not match the active session".into(),
            ));
        }
        attachments::validate(&request.attachments).await?;
        let mut message = String::new();
        for context in &request.context {
            let _ = write!(
                message,
                "[dogcodes {:?} {} sha256={}]\n{}\n\n",
                context.kind,
                context.artifact_id,
                context.payload_sha256,
                String::from_utf8_lossy(&context.content)
            );
        }
        if !request.additional_directories.is_empty() {
            let _ = write!(
                message,
                "Additional project directories (paths only): {}\n\n",
                json!(request.additional_directories)
            );
        }
        let mut images = vec![];
        for item in &request.attachments {
            if attachments::is_image(item) {
                images.push(json!({"type":"image","data":attachments::image_data(item).await?,"mimeType":item.mime_type}));
            } else {
                message.push_str(attachments::file_text(item)["text"].as_str().unwrap_or(""));
                message.push_str("\n\n");
            }
        }
        message.push_str(&request.prompt);
        connection.settle_steering().await?;
        let (turn_id, receiver) = connection.begin_turn(handle)?;
        // Cancellation while queued for stdin must not strand the local turn
        // claim, even if no byte of this prompt has reached the pipe yet.
        let mut dispatch = PendingPromptDispatch {
            connection: connection.clone(),
            sent: false,
        };
        let accepted = connection
            .request(&mut json!({"type":"prompt","message":message,"images":images}))
            .await?;
        dispatch.sent = true;
        // Return the event stream immediately. A preflight extension can ask a
        // question before the prompt response; waiting here would deadlock it.
        let dispatched = connection.clone();
        tokio::spawn(async move {
            if let Err(error) = accepted
                .await
                .unwrap_or_else(|_| Err(transport::disconnected()))
            {
                let retiring = {
                    let mut state = dispatched.state.lock().expect("Pi state");
                    if state.turn.as_ref().is_some_and(|turn| turn.id == turn_id) {
                        state.fail(&error);
                        true
                    } else {
                        false
                    }
                };
                if retiring {
                    dispatched.request_close();
                }
            }
        });
        Ok(Box::pin(UnboundedReceiverStream::new(receiver)))
    }
    async fn turn_steering(
        &self,
        handle: &SessionHandle,
    ) -> Option<Arc<dyn driver_api::TurnSteering>> {
        let connection = self.session_for(handle).await.ok()?.connection;
        let turn = {
            let state = connection.state.lock().expect("Pi state");
            if !state.scope.as_ref()?.same_scope(handle) || state.cancelling {
                return None;
            }
            state.turn.as_ref()?.id
        };
        Some(Arc::new(steering::Sender { connection, turn }))
    }

    async fn interrupt(&self, handle: &SessionHandle) -> Result<(), DriverError> {
        self.interrupt_with_timeout(handle, std::time::Duration::from_secs(30))
            .await
    }

    async fn respond_to_question(
        &self,
        handle: &SessionHandle,
        id: &str,
        answer: QuestionAnswer,
    ) -> Result<(), DriverError> {
        let connection = self.session_for(handle).await?.connection;
        let _admission = connection.admission.lock().await;
        connection.validate_scope(handle)?;
        let response = {
            let mut state = connection.state.lock().expect("Pi state");
            let turn = state
                .turn
                .as_mut()
                .ok_or_else(|| DriverError::Protocol("Pi turn already ended".into()))?;
            let dialog = turn
                .dialogs
                .get(id)
                .ok_or_else(|| DriverError::Protocol("Pi question already closed".into()))?;
            dialog
                .form
                .validate(&answer)
                .map_err(DriverError::Protocol)?;
            let response = if answer.cancelled {
                json!({"type":"extension_ui_response","id":id,"cancelled":true})
            } else if dialog.method == "confirm" {
                json!({"type":"extension_ui_response","id":id,"confirmed":answer.values["answer"]})
            } else {
                json!({"type":"extension_ui_response","id":id,"value":answer.values["answer"]})
            };
            turn.dialogs.remove(id);
            response
        };
        connection.write(&response).await
    }
    async fn current_session_handle(&self, id: &str) -> Option<SessionHandle> {
        self.sessions
            .lock()
            .await
            .get(id)
            .and_then(|s| s.connection.handle())
    }

    async fn shutdown_proof(
        &self,
        handle: &SessionHandle,
    ) -> Option<driver_api::SessionShutdownProof> {
        let sessions = self.sessions.lock().await;
        if let Some(session) = sessions.get(&handle.native_session_id) {
            session.connection.validate_scope(handle).ok()?;
            let original = session.connection.clone();
            return Some(Box::pin(async move { original.confirmed().await }));
        }
        self.retired_handles
            .lock()
            .expect("Pi retired scopes")
            .get(&handle.native_session_id)
            .filter(|old| old.same_scope(handle))
            .map(|_| Box::pin(async {}) as driver_api::SessionShutdownProof)
    }

    async fn shutdown(&self, handle: SessionHandle) -> Result<(), DriverError> {
        let connection = {
            let sessions = self.sessions.lock().await;
            if let Some(session) = sessions.get(&handle.native_session_id) {
                // Fence reuse synchronously, without waiting behind its write.
                let mut state = session.connection.state.lock().expect("Pi state");
                if !state
                    .scope
                    .as_ref()
                    .is_some_and(|old| old.same_scope(&handle))
                {
                    return Err(stale_scope());
                }
                state.fail(&transport::disconnected());
                session.connection.clone()
            } else {
                return if self
                    .retired_handles
                    .lock()
                    .expect("Pi retired scopes")
                    .get(&handle.native_session_id)
                    .is_some_and(|old| old.same_scope(&handle))
                {
                    Ok(())
                } else {
                    Err(stale_scope())
                };
            }
        };
        self.retire(&handle, &connection).await
    }
}

#[cfg(all(test, unix))]
mod cleanup_tests;
#[cfg(all(test, unix))]
mod scope_tests;
#[cfg(all(test, unix))]
mod tests;

#[async_trait]
impl driver_api::QuotaProvider for PiDriver {
    fn executor(&self) -> &ExecutorRef {
        &self.executor
    }
    async fn read_quota(
        &self,
        _id: Option<&str>,
    ) -> Result<driver_api::QuotaSnapshot, DriverError> {
        Err(DriverError::CapabilityUnavailable(
            "Pi does not report subscription quotas".into(),
        ))
    }
    async fn read_session_usage(
        &self,
        id: &str,
    ) -> Option<driver_api::usage::SessionUsageSnapshot> {
        let connection = self.connection(id).await.ok()?;
        let value = connection.read_stats().await.ok()?;
        let mut usage = driver_api::usage::pi(&value);
        {
            let state = connection.state.lock().ok()?;
            usage.cache_hit_rate_percent = state.latest_cache_hit;
            usage.request_usage = Some(state.request_usage.clone());
        }
        usage.has_data().then_some(usage)
    }
}
