//! Desktop LAN capability boundary. Only typed, project-bound operations reach
//! the existing services. Never deserialize a method name from a peer into RPC.
use super::super::{ServiceControl, dispatch, remote::device_actor};
use super::{Error, Reply, Result, Shared, catalog, chat, decode_key};
use crate::review::service::ReviewCall;
use agent_protocol::ArtifactReadRequest;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "args",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Operation {
    Capabilities,
    Subagent(String),
    Attachment {
        item: String,
        index: usize,
        offset: usize,
    },
    Answer {
        expected: u64,
        response: agent_protocol::RespondToApproval,
    },
    TaskState,
    Devices(super::access::Device),
    Browser(Value),
    Phone(Value),
    ForkTarget(String),
    Terminal(super::access::Terminal),
    RunAnalyze(Value),
    RunEdit(Value),
    #[serde(rename = "runOperation")]
    RunReceipt(Value),
    Wait(u64),
    Directory(Value),
    Find(Value),
    Roots,
    Preview(Value),
    WatchDirectory(Value),
    WatchChanges,
    Artifact(ArtifactReadRequest),
    Fork(agent_core::task_fork::ForkRequest),
    ForkReceipt(String),
    Review(Box<ReviewCall>),
    Reviews,
    ReviewExecutors,
    ReviewSource {
        run: String,
        file: String,
    },
    ReviewStart(agent_core::turn_review::ReviewRequest),
    ReviewCancel(String),
    Repair(crate::review_repairs::RepairCall),
    Runs,
}

impl Shared {
    pub(super) async fn runtime(
        &self,
        peer: &str,
        link: &str,
        project: &str,
        task: &str,
        op: Operation,
    ) -> Result<Reply> {
        let control = self.control.upgrade().ok_or(Error::Disabled)?;
        let wait = matches!(
            op,
            Operation::Devices(_)
                | Operation::Wait(_)
                | Operation::Browser(_)
                | Operation::Phone(_)
                | Operation::Terminal(_)
                | Operation::WatchChanges
                | Operation::WatchDirectory(_)
        );
        let mut gate = if wait {
            None
        } else {
            Some(self.project_gate.read().await)
        };
        let grant = self
            .state
            .lock()
            .await
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == link)
            .cloned()
            .ok_or(Error::Denied)?;
        let snapshot = catalog::snapshot(&self.core).await?;
        let row = chat::checked_task(&snapshot, &grant, project, task)?;
        // Pull is inbound only. Sync and workflow continuation can both push.
        let git = match &op {
            Operation::Review(call) if call.task_id().as_deref() == Some(task) => match &**call {
                ReviewCall::GitAction(req) => match req.action.as_str() {
                    "commit" => Some("git commit"),
                    "push" => Some("git push"),
                    "sync" => Some("git pull + git push"),
                    _ => None,
                },
                ReviewCall::GitAdvance { .. } => Some("git push"),
                _ => None,
            },
            _ => None,
        };
        if let Some(action) = git
            && !grant.trusted
        {
            let p = catalog::projects(&snapshot)
                .find(|p| p.id == project)
                .ok_or(Error::Denied)?;
            // Never hold the project lock while waiting for a person.
            drop(gate.take());
            if self
                .consent(peer, &grant, &p, super::access::Device::Git, action.into())
                .await
                .is_err()
            {
                return Ok(Reply::Runtime(json!({"error":"GitConsentDenied"})));
            }
            gate = Some(self.project_gate.read().await);
            let current = catalog::snapshot(&self.core).await?;
            chat::checked_task(&current, &grant, project, task)?;
            if self.state.lock().await.config.grants.get(peer) != Some(&grant)
                || !catalog::projects(&current).any(|entry| entry == p)
            {
                return Err(Error::Denied);
            }
        }
        // A paired desktop may choose among the host's advertised agents,
        // never a separate sign-in or an installation on a third computer.
        let executor = match &op {
            Operation::ReviewStart(r) => Some(r.executor.clone()),
            Operation::Review(call) => match &**call {
                ReviewCall::StartProjectReview(v) => Some(
                    serde_json::from_value(v["executor"].clone()).map_err(|_| Error::Invalid)?,
                ),
                ReviewCall::CommitSummary { executor, .. } => Some(executor.clone()),
                _ => None,
            },
            Operation::RunAnalyze(v) if !v["executor"].is_null() => {
                Some(serde_json::from_value(v["executor"].clone()).map_err(|_| Error::Invalid)?)
            }
            Operation::Repair(crate::review_repairs::RepairCall::Start { target, .. }) => {
                target.clone()
            }
            _ => None,
        };
        if let Some(e) = executor
            && !chat::executors(&self.core, &snapshot, project)
                .await?
                .contains(&e)
        {
            return Err(Error::AgentUnavailable);
        }
        let response = match op {
            Operation::Answer { expected, response } => {
                if !grant.delegate || response.task_id.as_str() != task {
                    return Err(Error::Denied);
                }
                let state = self.state.lock().await;
                if state.config.grants.get(peer) != Some(&grant) {
                    return Err(Error::Denied);
                }
                let mut command = agent_protocol::CommandEnvelope::local(
                    agent_protocol::CoreCommand::RespondToApproval(response.clone()),
                );
                command.actor = device_actor(&decode_key(peer)?).map_err(|_| Error::Denied)?;
                command.expected_stream_version = Some(expected);
                command.idempotency_key = format!(
                    "lan:approval:{link}:{task}:{}:{}",
                    response.turn_id, response.requested_at_sequence
                );
                self.core
                    .execute(command)
                    .await
                    .map(|_| Value::Null)
                    .map_err(|_| "Conflict".to_owned())
            }
            Operation::ForkTarget(id) => {
                let target = snapshot
                    .tasks
                    .iter()
                    .find(|t| {
                        t.task_id.as_str() == id
                            && t.forked_from.as_ref().is_some_and(|f| f.as_str() == task)
                    })
                    .ok_or(Error::Denied)?;
                let p = catalog::projects(&snapshot)
                    .find(|p| p.id == target.project_id.as_str() && grant.can_operate(p))
                    .ok_or(Error::Denied)?;
                Ok(json!(p))
            }
            Operation::TaskState => Ok(
                json!({"version":row.stream_version,"running":row.active_primary_run.is_some(),"sequence":snapshot.last_sequence}),
            ),
            Operation::Devices(device) => {
                let p = catalog::projects(&snapshot)
                    .find(|p| p.id == project)
                    .ok_or(Error::Denied)?;
                self.allow_device(peer, &grant, &p, task, device).await
            }
            Operation::Browser(mut v) => {
                let p = catalog::projects(&snapshot)
                    .find(|p| p.id == project)
                    .ok_or(Error::Denied)?;
                let lease = self
                    .state
                    .lock()
                    .await
                    .access
                    .lease(link, &p, task, super::access::Device::Browser)
                    .ok_or(Error::Denied)?;
                let kind = v["type"].as_str().ok_or(Error::Invalid)?;
                if !matches!(
                    kind,
                    "status"
                        | "frame"
                        | "resize"
                        | "navigate"
                        | "history"
                        | "takeover"
                        | "release"
                        | "pointer"
                        | "click"
                        | "scroll"
                        | "key"
                        | "type"
                        | "move"
                        | "new_tab"
                        | "close_tab"
                        | "switch_tab"
                        | "screenshot"
                        | "dialog"
                        | "close"
                        | "inspect_frame"
                        | "inspect_point"
                        | "annotate"
                        | "recording"
                        | "tabs"
                        | "find"
                        | "selection"
                ) {
                    return Err(Error::Denied);
                }
                if kind == "navigate"
                    && !v["url"].as_str().is_some_and(|u| {
                        u.starts_with("http://") || u.starts_with("https://") || u == "about:blank"
                    })
                {
                    return Err(Error::Denied);
                }
                v["paired"] = json!(true);
                let data = self
                    .core
                    .browser_use(&task.parse().map_err(|_| Error::Invalid)?, v)
                    .await;
                if lease.has_changed().is_err() {
                    return Err(Error::Denied);
                }
                data
            }
            Operation::Phone(mut v) => {
                let p = catalog::projects(&snapshot)
                    .find(|p| p.id == project)
                    .ok_or(Error::Denied)?;
                let lease = self
                    .state
                    .lock()
                    .await
                    .access
                    .lease(link, &p, task, super::access::Device::Phone)
                    .ok_or(Error::Denied)?;
                let kind = v["type"].as_str().ok_or(Error::Invalid)?;
                if !matches!(
                    kind,
                    "status"
                        | "list"
                        | "settings"
                        | "testIme"
                        | "frame"
                        | "select"
                        | "boot"
                        | "openDevice"
                        | "discover"
                        | "act"
                        | "apps"
                        | "manual"
                        | "close"
                        | "stop"
                        | "inspect"
                ) || !v["target"].is_null()
                {
                    return Err(Error::Denied);
                }
                if kind == "act"
                    && !matches!(
                        v["action"]["type"].as_str(),
                        Some(
                            "gesture"
                                | "touch"
                                | "text"
                                | "key"
                                | "rotate"
                                | "appearance"
                                | "launch"
                                | "terminate"
                                | "openUrl"
                                | "tap"
                                | "longPress"
                                | "fill"
                                | "install"
                                | "prepareInspector"
                                | "textSize"
                                | "location"
                                | "clearLocation"
                                | "permission"
                                | "push"
                                | "setting"
                        )
                    )
                {
                    return Err(Error::Denied);
                }
                v["expectedTarget"] = Value::Null;
                let data = self
                    .core
                    .phone_use(&task.parse().map_err(|_| Error::Invalid)?, v)
                    .await;
                if lease.has_changed().is_err() {
                    return Err(Error::Denied);
                }
                data
            }
            Operation::Terminal(cmd) => {
                let selected = catalog::projects(&snapshot)
                    .find(|p| p.id == project)
                    .ok_or(Error::Denied)?;
                Box::pin(self.terminal(&control, peer, &grant, &selected, task, cmd)).await
            }
            Operation::Wait(version) => {
                let row = chat::checked_task(&snapshot, &grant, project, task)?;
                if row.stream_version == version {
                    let mut events = self
                        .core
                        .subscribe(snapshot.last_sequence)
                        .await
                        .map_err(|_| Error::Storage)?;
                    if !events.replay.iter().any(|e| e.stream.stream_id == task) {
                        let _ = timeout(Duration::from_secs(15), async {
                            while let Ok(e) = events.live.recv().await {
                                if e.stream.stream_id == task {
                                    break;
                                }
                            }
                        })
                        .await;
                    }
                }
                Ok(json!(true))
            }
            _ => Box::pin(self.run_operation(&control, peer, project, task, op)).await,
        };
        drop(gate);
        if !self
            .state
            .lock()
            .await
            .config
            .grants
            .get(peer)
            .is_some_and(|v| {
                v == &grant
                    || (v.id == grant.id
                        && v.trusted == grant.trusted
                        && v.approved == grant.approved
                        && v.all_projects == grant.all_projects
                        && v.terminal == super::access::Policy::Allow)
            })
        {
            return Err(Error::Denied);
        }
        Ok(Reply::Runtime(match response {
            Ok(data) => json!({"data":data}),
            Err(message) => json!({"error":message.chars().take(1024).collect::<String>()}),
        }))
    }

    async fn run_operation(
        &self,
        c: &Arc<ServiceControl>,
        peer: &str,
        project: &str,
        task: &str,
        op: Operation,
    ) -> std::result::Result<Value, String> {
        let core = &self.core;
        let denied = || "Denied".to_string();
        let scoped = |v: &Value| {
            if v["taskId"] == task {
                Ok(())
            } else {
                Err(denied())
            }
        };
        let actor = device_actor(&decode_key(peer).map_err(|_| denied())?)?;
        let analyze = matches!(op, Operation::RunAnalyze(_));
        let preview = matches!(op, Operation::Preview(_));
        match op {
            Operation::Capabilities => {
                let snapshot = catalog::snapshot(core).await.map_err(|_| denied())?;
                let route = catalog::projects(&snapshot)
                    .find(|p| p.id == project)
                    .ok_or_else(denied)?;
                Ok(
                    json!({"protocol":2,"execution":if route.target.is_some() {"ssh"} else {"local"},"platform":if route.target.is_some() { "ssh" } else { std::env::consts::OS },"features":["changes","files","fork","reviews","artifacts","runs","terminal","browser","phone","quota","attachments","activity","paging","subagent"]}),
                )
            }
            Operation::Subagent(item) => {
                let records = core
                    .subagent_history(&task.parse().map_err(|_| denied())?, &item)
                    .await
                    .map_err(|_| denied())?;
                Ok(Value::Array(
                    records
                        .into_iter()
                        .filter_map(chat::activity_summary)
                        .collect(),
                ))
            }
            Operation::Attachment {
                item,
                index,
                offset,
            } => {
                super::attachments::read(core, c.attachments.clone(), task, &item, index, offset)
                    .await
            }
            Operation::Find(v) => {
                scoped(&v)?;
                crate::remote_workspace::workspace(
                    core,
                    &c.targets,
                    "workspace_find_files",
                    json!([task, v["query"], v["hideNoise"]]),
                )
                .await
            }
            Operation::Directory(v) | Operation::Preview(v) => {
                scoped(&v)?;
                let method = if preview {
                    "workspace_preview"
                } else {
                    "workspace_directory"
                };
                let args = json!({"taskId":task,"root":v["root"],"path":v["path"]});
                crate::remote_workspace::workspace(core, &c.targets, method, args).await
            }
            Operation::Roots => {
                crate::remote_workspace::workspace(core, &c.targets, "workspace_roots", json!(task))
                    .await
            }
            Operation::WatchDirectory(v) => {
                scoped(&v)?;
                let mut stream = super::super::workspace::Watching::open(
                    core,
                    &c.targets,
                    &c.workspace_watchers,
                    serde_json::from_value(v).map_err(|_| denied())?,
                )
                .await?;
                Ok(json!(
                    timeout(Duration::from_secs(12), stream.next())
                        .await
                        .is_ok()
                ))
            }
            Operation::WatchChanges => {
                let mut stream = c
                    .review
                    .changes
                    .open(Arc::new(core.clone()), task.to_string())
                    .await?;
                // The initial invalidation is for a new view. Long polls
                // reopen the subscription while the view already has data.
                stream.next().await?;
                Ok(json!(
                    timeout(Duration::from_secs(12), stream.next())
                        .await
                        .is_ok()
                ))
            }
            Operation::Artifact(req) if req.task_id.as_str() == task => {
                let chunk = core
                    .read_artifact(&actor, &req)
                    .await
                    .map_err(|e| e.to_string())?;
                if !matches!(
                    chunk.metadata.media_type.as_str(),
                    "application/vnd.dogcodes.turn-changes.v1+json"
                        | "application/vnd.dogcodes.turn-changes.v2+json"
                        | "application/vnd.dogcodes.workspace-content"
                        | "application/vnd.dogcodes.git-diff.v1.patch"
                ) {
                    return Err(denied());
                }
                Ok(json!(chunk))
            }
            Operation::Fork(req) if req.task_id.as_str() == task => {
                dispatch(core, "fork_task", json!([req])).await
            }
            Operation::ForkReceipt(new) => dispatch(core, "fork_receipt", json!([task, new])).await,
            Operation::Review(call) if call.task_id().as_deref() == Some(task) => {
                use ReviewCall as R;
                match &*call {
                    R::CommitSummary { .. }
                    | R::Query(_)
                    | R::Lease(_)
                    | R::File { .. }
                    | R::History { .. }
                    | R::Branches { .. }
                    | R::WorkspacePath { .. }
                    | R::Preview { .. }
                    | R::Index { .. }
                    | R::Discard { .. }
                    | R::Ignore { .. }
                    | R::UndoFiles(_)
                    | R::UndoStatus { .. }
                    | R::Undo { .. }
                    | R::BatchFiles { .. }
                    | R::FileClose { .. }
                    | R::FileOperation { .. }
                    | R::GitAction(_)
                    | R::GitOperation { .. }
                    | R::GitClose { .. }
                    | R::GitAdvance { .. }
                    | R::StartProjectReview(_)
                    | R::Operations(_) => {}
                    _ => return Err(denied()),
                }
                crate::review::git_credentials::for_someone_away(crate::remote_workspace::review(
                    core, &c.targets, &c.review, *call,
                ))
                .await
            }
            Operation::Reviews => dispatch(core, "turn_reviews", json!([task])).await,
            Operation::ReviewExecutors => {
                let snapshot = catalog::snapshot(core).await.map_err(|_| denied())?;
                let route = catalog::projects(&snapshot)
                    .find(|p| p.id == project)
                    .ok_or_else(denied)?;
                let executors = core.review_executors().await.map_err(|_| denied())?;
                Ok(json!(
                    executors
                        .into_iter()
                        .filter(|e| e.account_id.is_none()
                            && snapshot
                                .installations
                                .iter()
                                .any(|i| i.target_id == route.target
                                    && Some(i.installation_id.as_str())
                                        == e.installation_id.as_deref()))
                        .collect::<Vec<_>>()
                ))
            }
            Operation::ReviewSource { run, file } => {
                dispatch(core, "review_source", json!([task, run, file])).await
            }
            Operation::ReviewStart(request)
                if request.task_id.as_str() == task && request.executor.account_id.is_none() =>
            {
                dispatch(core, "start_turn_review", json!([request])).await
            }
            Operation::ReviewCancel(run) => {
                dispatch(core, "cancel_turn_review", json!([task, run])).await
            }
            Operation::Repair(call) if call.task_id().as_str() == task => {
                c.repairs.call_scoped(core, call, actor, true).await
            }
            Operation::RunAnalyze(v) | Operation::RunEdit(v) => {
                scoped(&v)?;
                let method = if analyze {
                    "project_runs_analyze"
                } else {
                    "project_run_edit"
                };
                let result =
                    crate::project_runs::dispatch(core, &c.project_runs, &c.terminals, method, v)
                        .await?;
                Ok(result)
            }
            Operation::RunReceipt(v) => {
                scoped(&v)?;
                crate::project_runs::dispatch(
                    core,
                    &c.project_runs,
                    &c.terminals,
                    "project_run_operation",
                    json!([task, v["operationId"]]),
                )
                .await
            }
            Operation::Runs => {
                crate::project_runs::dispatch(
                    core,
                    &c.project_runs,
                    &c.terminals,
                    "project_runs",
                    json!(task),
                )
                .await
            }
            _ => Err(denied()),
        }
    }
}
