//! Admission and publication of current-format native sessions.
use super::{
    AgentDriver, DriverError, SessionHandle, SessionRequest, SessionResumeCapability, SessionState,
    ZcodeDriver, context_from_snapshot, json, models, resume, scopes, session_id_from_snapshot,
    session_usage,
};
use std::sync::{Arc, atomic::Ordering};

impl ZcodeDriver {
    pub(super) async fn open(
        &self,
        id: Option<&str>,
        request: SessionRequest,
        model: Option<&str>,
        thinking: Option<&str>,
        system: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        let gate = id.map(|id| self.restore_gate(id));
        let _restore = match gate.as_ref() {
            Some(gate) => Some(gate.lock().await),
            None => None,
        };
        if let Some(id) = id {
            let resident = self.sessions.lock().expect("sessions").get(id).cloned();
            if let Some(state) = resident {
                let _admission = state.admission.lock().await;
                let original = state.handle();
                let closing = {
                    let _gate = state.close_result.lock().expect("session lifecycle");
                    let closing = state.closing.load(Ordering::Acquire)
                        || state.native.as_ref().is_some_and(|n| n.stopping());
                    if !closing && state.turn_active.load(Ordering::Acquire) {
                        return Err(DriverError::AutonomousTurnBusy);
                    }
                    closing
                };
                if !same_workspace(&state.workspace, &request.working_directory) {
                    return Err(DriverError::SessionIncompatible(
                        "ZCode session belongs to a different workspace".into(),
                    ));
                }
                let binding_changed = state
                    .binding
                    .lock()
                    .expect("session binding")
                    .as_ref()
                    .is_some_and(|old| {
                        old.app_mcps != request.app_mcps
                            || old.additional_directories != request.additional_directories
                    });
                // MCP changes require reopening this logical session. The shared
                // native worker and its other tasks remain alive.
                if closing || binding_changed {
                    self.retire(&state, &original).await?;
                } else {
                    if !same_workspace(&state.workspace, &request.working_directory) {
                        return Err(DriverError::SessionIncompatible(
                            "ZCode session belongs to a different workspace".into(),
                        ));
                    }
                    if model.is_some() || thinking.is_some() {
                        let mut attempt = self.attempt(&state, &original);
                        let mut guard = self.connection.lock().await;
                        let result = match guard.as_mut() {
                            Some(connection)
                                if state
                                    .native
                                    .as_ref()
                                    .is_some_and(|n| Arc::ptr_eq(n, &connection.native))
                                    && !connection.native.stopping() =>
                            {
                                models::transaction(
                                    connection,
                                    id,
                                    &state.workspace,
                                    model,
                                    thinking,
                                )
                                .await
                            }
                            _ => Err(DriverError::Disconnected(
                                "ZCode original worker is unavailable".into(),
                            )),
                        };
                        drop(guard);
                        match result {
                            Ok(_) => attempt.committed = true,
                            Err(error)
                                if driver_api::failure::kind(&error) == "selection_rejected" =>
                            {
                                attempt.committed = true;
                                return Err(error);
                            }
                            Err(error) => {
                                self.retire(&state, &original).await?;
                                attempt.committed = true;
                                return Err(error);
                            }
                        }
                    }
                    let _gate = state.close_result.lock().expect("session lifecycle");
                    state.validate(&original)?;
                    if state.closing.load(Ordering::Acquire)
                        || state.native.as_ref().is_some_and(|n| n.stopping())
                    {
                        return Err(DriverError::Disconnected("ZCode session is closing".into()));
                    }
                    let handle = SessionHandle::scoped(id.into());
                    *state.scope.lock().expect("session scope") = handle.clone();
                    state.turn_done.lock().expect("turn receipt").take();
                    return Ok(handle);
                }
            }
            // Rebinding and cold restoration both need the native resume RPC.
            if !self.can_attempt_cold_resume() {
                return Err(DriverError::ResumeUnsupported);
            }
        }
        let mut guard = self.ensure_connection().await?;
        let connection = guard.as_mut().expect("connection ensured");
        let mut native_attempt = scopes::NativeAttempt {
            native: connection.native.clone(),
            committed: false,
        };
        let workspace = &request.working_directory;
        let method = if id.is_some() {
            "session/resume"
        } else {
            "session/create"
        };
        let mut params = session_params(&request, system.is_some());
        if let Some(id) = id {
            params["sessionId"] = json!(id);
        }
        let created = match connection.request(method, params, None).await {
            Ok(created) => created,
            Err(DriverError::ResumeUnsupported) if connection.request_confirmed => {
                *self.resume_capability.lock().expect("resume capability") =
                    SessionResumeCapability::Unsupported;
                native_attempt.committed = true;
                return Err(DriverError::ResumeUnsupported);
            }
            Err(error)
                if matches!(
                    error,
                    DriverError::SessionMissing(_) | DriverError::SessionIncompatible(_)
                ) && connection.request_confirmed =>
            {
                // Native lookup or workspace validation rejected this ID before
                // attaching it. Preserve other sessions on this worker.
                native_attempt.committed = true;
                return Err(error);
            }
            Err(error) => {
                connection.native.request_close();
                connection.native.confirmed().await;
                native_attempt.committed = true;
                return Err(error);
            }
        };
        let Some(native_id) =
            session_id_from_snapshot(&created).filter(|id| !id.is_empty() && id.len() <= 512)
        else {
            connection.native.request_close();
            connection.native.confirmed().await;
            native_attempt.committed = true;
            return Err(DriverError::Protocol(
                "ZCode did not report a native session identity".into(),
            ));
        };
        // A response identifying foreign workspace/native work grants no authority
        // to configure or close it. Do not mutate it on validation rejection.
        native_attempt.committed = true;
        resume::validate(&created, id.unwrap_or(native_id), workspace)?;
        if id.is_some() {
            *self.resume_capability.lock().expect("resume capability") =
                SessionResumeCapability::Supported;
        }
        let handle = SessionHandle::scoped(native_id.into());
        let state = SessionState::new(
            handle.clone(),
            workspace.clone(),
            created.clone(),
            connection.native.clone(),
            system.map(str::to_owned),
        );
        *state.binding.lock().expect("session binding") = Some(request.clone());
        {
            let mut sessions = self.sessions.lock().expect("sessions");
            if sessions.contains_key(native_id) {
                return Err(DriverError::SessionIncompatible(
                    "ZCode native session is already owned".into(),
                ));
            }
            // No await between receiving the owned identity and this reservation.
            sessions.insert(native_id.into(), state.clone());
        }
        let mut attempt = self.attempt(&state, &handle);
        let result = async {
            connection
                .request(
                    "session/subscribe",
                    json!({"sessionId":native_id,"deliveryKind":"desktop-continuous"}),
                    None,
                )
                .await?;
            let verified =
                models::transaction(connection, native_id, workspace, model, thinking).await?;
            Ok(verified.unwrap_or_else(|| created.clone()))
        }
        .await;
        drop(guard);
        match result {
            Ok(snapshot) => {
                if let Some(context) = context_from_snapshot(&snapshot, &created) {
                    self.latest_context
                        .lock()
                        .expect("context")
                        .insert(native_id.into(), context);
                }
                self.usage
                    .set(native_id, session_usage::read(&snapshot, &created));
                attempt.committed = true;
                Ok(handle)
            }
            Err(error) => {
                self.retire(&state, &handle).await?;
                attempt.committed = true;
                Err(error)
            }
        }
    }
    async fn retire(
        &self,
        state: &Arc<SessionState>,
        handle: &SessionHandle,
    ) -> Result<(), DriverError> {
        let receipt = super::lifecycle::close_session(
            self.connection.clone(),
            self.sessions.clone(),
            handle.clone(),
            state.clone(),
            self.retired.clone(),
        )?;
        super::lifecycle::wait(receipt, super::REQUEST_TIMEOUT).await?;
        // Installation waits for the original table reservation to retire too.
        // Public passive proof may independently use positive original OS exit.
        state.logical_confirmed().await;
        Ok(())
    }
}
fn session_params(request: &SessionRequest, orchestrator: bool) -> serde_json::Value {
    // ZCode 0.17 supports a session-local denylist. Its bundled JS computer-use
    // entry would bypass the app's activity indicator, cancellation and audit.
    // Keep it blocked on resume even when the global switch removes our MCP.
    let workspace = &request.working_directory;
    let mut params = json!({
        "workspace":{"workspacePath":workspace,"workspaceKey":workspace},
        "additionalDirectories":request.additional_directories,
        "mcpServers":driver_api::AppMcp::native_servers(&request.app_mcps),
        "toolDenylist":["mcp__node_repl__js"]
    });
    if orchestrator {
        // A missing list is unrestricted. Only local interactive leads may search.
        params["toolAllowlist"] = if matches!(request.app_mcps.as_slice(),[s] if s.lead_search()) {
            json!(["mcp__dogcodes_orchestrator__*", "WebSearch", "WebFetch"])
        } else if matches!(request.app_mcps.as_slice(),[s] if s.is_planner()) {
            json!(["mcp__dogcodes_orchestrator__*"])
        } else {
            json!(["dogcodes-no-native-tools"])
        };
        params["titleGenerationEnabled"] = json!(false);
        params["dynamicWorkflowEnabled"] = json!(false);
        params["offPeakToolEnabled"] = json!(false);
        params["persistence"] = json!("deferred");
    }
    params
}

fn same_workspace(a: &str, b: &str) -> bool {
    a == b
        || std::path::Path::new(a)
            .canonicalize()
            .ok()
            .zip(std::path::Path::new(b).canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orchestrator_tool_restrictions_are_local_to_its_session() {
        let request = SessionRequest {
            working_directory: "/temp".into(),
            app_mcps: vec![],
            additional_directories: vec![],
            permission_mode: None,
        };
        let bot = session_params(&request, true);
        assert_eq!(bot["toolAllowlist"], json!(["dogcodes-no-native-tools"]));
        assert_eq!(bot["mcpServers"], json!([]));
        assert_eq!(bot["dynamicWorkflowEnabled"], false);
        assert_eq!(bot["offPeakToolEnabled"], false);
        assert_eq!(bot["titleGenerationEnabled"], false);
        assert_eq!(bot["persistence"], "deferred");
        let mut request = request;
        request.app_mcps.push(driver_api::AppMcp {
            name: "dogcodes_orchestrator".into(),
            command: "dogcodes".into(),
            args: vec![
                "--orchestrator-mcp".into(),
                "127.0.0.1:1".into(),
                "test".into(),
            ],
            directory: "/tmp".into(),
        });
        let scoped = session_params(&request, true);
        assert_eq!(
            scoped["toolAllowlist"],
            json!(["mcp__dogcodes_orchestrator__*"])
        );
        assert_eq!(scoped["mcpServers"][0]["name"], "dogcodes_orchestrator");
        request.app_mcps[0].args.push("--lead-search".into());
        assert_eq!(
            session_params(&request, true)["toolAllowlist"],
            json!(["mcp__dogcodes_orchestrator__*", "WebSearch", "WebFetch"])
        );
        assert!(
            session_params(&request, false)
                .get("toolAllowlist")
                .is_none()
        );
    }

    #[test]
    fn removing_computer_mcp_does_not_restore_bundled_desktop_control() {
        let mut request = SessionRequest {
            app_mcps: vec![],
            permission_mode: None,
            additional_directories: vec![],
            working_directory: "/work".into(),
        };
        assert_eq!(
            session_params(&request, false)["toolDenylist"],
            json!(["mcp__node_repl__js"])
        );
        request.app_mcps.push(driver_api::AppMcp {
            name: "dogcodes_cu_test".into(),
            command: "app".into(),
            args: vec!["--computer-mcp".into()],
            directory: "/work".into(),
        });
        let params = session_params(&request, false);
        assert_eq!(params["toolDenylist"], json!(["mcp__node_repl__js"]));
        assert_eq!(params["mcpServers"][0]["name"], "dogcodes_cu_test");
        request.app_mcps.clear();
        assert_eq!(session_params(&request, false)["mcpServers"], json!([]));
        assert_eq!(
            session_params(&request, false)["toolDenylist"],
            json!(["mcp__node_repl__js"])
        );
    }
}
