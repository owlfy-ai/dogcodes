//! A narrow admission path for paired computers. The host chooses the real
//! installation, account, project roots and permission defaults. No raw Core
//! commands, credentials or filesystem paths cross the LAN.
use super::{
    Core, Error, Grant, Result, Shared, catalog, decode_key,
    wire::{Active, MAX_REPLY, Reply},
};
use agent_domain::{ExecutorRef, RunState, TaskId};
use agent_protocol::{
    BootstrapSnapshot, CancelTurn, CommandEnvelope, CoreCommand, CreateTask, RenameTask, SubmitTurn,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Turn {
    pub operation: String,
    pub project: String,
    pub version: u64,
    pub task: Option<String>,
    pub expected: Option<u64>,
    pub provider: String,
    pub prompt: String,
    #[serde(default)]
    pub attachments: Vec<agent_protocol::AttachmentUploadRequest>,
    pub model: Option<String>,
    pub thinking: Option<String>,
}

pub(super) async fn executors(
    core: &Core,
    snapshot: &BootstrapSnapshot,
    project: &str,
) -> Result<Vec<ExecutorRef>> {
    let target = &snapshot
        .projects
        .iter()
        .find(|p| p.project_id.as_str() == project)
        .ok_or(Error::Denied)?
        .target_id;
    target_executors(core, snapshot, target).await
}

pub(super) async fn local_agents(core: &Core, snapshot: &BootstrapSnapshot) -> Result<Vec<String>> {
    Ok(target_executors(core, snapshot, &None)
        .await?
        .into_iter()
        .map(|e| e.provider_id.to_string())
        .collect())
}

async fn target_executors(
    core: &Core,
    snapshot: &BootstrapSnapshot,
    target: &Option<agent_domain::TargetId>,
) -> Result<Vec<ExecutorRef>> {
    Ok(core
        .available_execution_candidates()
        .await
        .map_err(|_| Error::Storage)?
        .into_iter()
        .filter(|e| {
            e.account_id.is_none()
                && e.provider_id.as_str() != "fake"
                && snapshot.installations.iter().any(|i| {
                    &i.target_id == target
                        && Some(i.installation_id.as_str()) == e.installation_id.as_deref()
                })
        })
        .collect())
}

pub(super) async fn agents(
    core: &Core,
    snapshot: &BootstrapSnapshot,
    project: &str,
) -> Result<Vec<String>> {
    let mut result = Vec::new();
    for executor in executors(core, snapshot, project).await? {
        let provider = executor.provider_id.to_string();
        if !result.contains(&provider) {
            result.push(provider);
        }
    }
    Ok(result)
}

// Query only the same installation the host would choose for a new turn.
// Never export login identity, installation paths or driver diagnostics.
pub(super) async fn quota(
    core: &Core,
    grant: &Grant,
    project: &str,
    task: Option<&str>,
    provider: &str,
) -> Result<Reply> {
    let snapshot = catalog::snapshot(core).await?;
    if !catalog::projects(&snapshot).any(|p| p.id == project && grant.can_operate(&p)) {
        return Err(Error::Denied);
    }
    let task = task
        .map(|id| checked_task(&snapshot, grant, project, id).map(|t| &t.task_id))
        .transpose()?;
    let executor = executors(core, &snapshot, project)
        .await?
        .into_iter()
        .find(|e| e.provider_id.as_str() == provider)
        .ok_or(Error::AgentUnavailable)?;
    let installation = executor
        .installation_id
        .as_deref()
        .ok_or(Error::AgentUnavailable)?;
    let quota = core
        .quota_snapshots_for(task, Some(installation))
        .await
        .into_iter()
        .find(|q| {
            q.provider_id == provider && q.installation_id == installation && q.account_id.is_none()
        })
        .and_then(|q| q.quota)
        .map(|mut q| {
            q.account = None;
            Box::new(q)
        });
    Ok(Reply::Quota(quota))
}

pub(super) async fn models(
    core: &Core,
    grant: &Grant,
    project: &str,
    provider: &str,
) -> Result<Reply> {
    let snapshot = catalog::snapshot(core).await?;
    if !catalog::projects(&snapshot).any(|p| p.id == project && grant.can_operate(&p)) {
        return Err(Error::Denied);
    }
    let executor = executors(core, &snapshot, project)
        .await?
        .into_iter()
        .find(|e| e.provider_id.as_str() == provider)
        .ok_or(Error::AgentUnavailable)?;
    let catalog = core
        .cached_model_catalog(&executor, None, None, false)
        .await
        .map_err(|_| Error::AgentUnavailable)?;
    Ok(Reply::Models(catalog))
}

pub(super) enum TaskEdit {
    Cancel { run: String },
    Rename { expected: u64, title: String },
}

impl Shared {
    pub(super) async fn edit_task(
        &self,
        peer: &str,
        link: &str,
        project: &str,
        task: &str,
        edit: TaskEdit,
    ) -> Result<Reply> {
        let _gate = self.project_gate.read().await;
        let state = self.state.lock().await;
        let grant = state
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == link)
            .ok_or(Error::Denied)?;
        let snapshot = catalog::snapshot(&self.core).await?;
        let task = checked_task(&snapshot, grant, project, task)?;
        let (payload, reply) = match edit {
            TaskEdit::Cancel { run } => {
                let active = task
                    .active_primary_run
                    .as_ref()
                    .filter(|r| r.run_id.as_str() == run)
                    .ok_or(Error::Conflict)?;
                (
                    CoreCommand::CancelTurn(CancelTurn {
                        task_id: task.task_id.clone(),
                        turn_id: active.turn_id.clone(),
                        run_id: active.run_id.clone(),
                    }),
                    Reply::Cancelled,
                )
            }
            TaskEdit::Rename { expected, title } => {
                if task.stream_version != expected {
                    return Err(Error::Conflict);
                }
                (
                    CoreCommand::RenameTask(RenameTask {
                        task_id: task.task_id.clone(),
                        title,
                    }),
                    Reply::Renamed,
                )
            }
        };
        let mut command = CommandEnvelope::local(payload);
        command.actor =
            super::super::remote::device_actor(&decode_key(peer)?).map_err(|_| Error::Denied)?;
        command.expected_stream_version = Some(task.stream_version);
        self.core
            .execute(command)
            .await
            .map_err(|_| Error::Conflict)?;
        Ok(reply)
    }

    // A project with no chat needs an owner-side task for immutable review
    // receipts. Never send a primary prompt or let a peer choose a task ID.
    pub(super) async fn consult_task(
        &self,
        peer: &str,
        link: &str,
        project: &str,
        version: u64,
        provider: &str,
    ) -> Result<TaskId> {
        let _gate = self.project_gate.read().await;
        let state = self.state.lock().await;
        let grant = state
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == link)
            .ok_or(Error::Denied)?;
        let snapshot = catalog::snapshot(&self.core).await?;
        let route = catalog::projects(&snapshot)
            .find(|p| p.id == project && p.version == version && grant.can_operate(p))
            .ok_or(Error::Denied)?;
        let executor = executors(&self.core, &snapshot, &route.id)
            .await?
            .into_iter()
            .find(|e| e.provider_id.as_str() == provider)
            .ok_or(Error::AgentUnavailable)?;
        let digest = Sha256::digest(format!("lan/consult/v1/{peer}/{link}/{project}/{version}"));
        let task_id = TaskId::parse(format!(
            "tsk_{}",
            ulid::Ulid::from_bytes(digest[..16].try_into().map_err(|_| Error::Invalid)?)
        ))
        .map_err(|_| Error::Invalid)?;
        if checked_task(&snapshot, grant, project, task_id.as_str()).is_ok() {
            return Ok(task_id);
        }
        let mut create = CommandEnvelope::local(CoreCommand::CreateTask(CreateTask {
            project_id: project.parse().map_err(|_| Error::Invalid)?,
            task_id: task_id.clone(),
            title: format!("{} · /review", route.name),
            preferred_executor: executor,
        }));
        create.actor =
            super::super::remote::device_actor(&decode_key(peer)?).map_err(|_| Error::Denied)?;
        create.idempotency_key = format!("lan:consult:{}", hex::encode(digest));
        self.core
            .execute(create)
            .await
            .map_err(|_| Error::Conflict)?;
        Ok(task_id)
    }
    pub(super) async fn send_turn(
        &self,
        peer: &str,
        link: &str,
        turn: Turn,
        check: bool,
        machine_consent: Option<&Grant>,
    ) -> Result<Reply> {
        let operation = uuid::Uuid::parse_str(&turn.operation).map_err(|_| Error::Invalid)?;
        if turn.prompt.trim().is_empty()
            || turn.prompt.len() > 12000
            || turn.task.is_some() != turn.expected.is_some()
        {
            return Err(Error::Invalid);
        }
        // Serialize project edits and permission changes through durable admission,
        // never through the actual agent run.
        let _project = self.project_gate.read().await;
        let state = self.state.lock().await;
        let grant = state
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == link)
            .ok_or(Error::Denied)?;
        let snapshot = catalog::snapshot(&self.core).await?;
        let project = if let Some(approved) = machine_consent {
            if grant != approved || turn.task.is_some() || !turn.attachments.is_empty() {
                return Err(Error::Denied);
            }
            self.assistant_project(&snapshot, !check).await?
        } else {
            catalog::projects(&snapshot)
                .find(|p| p.id == turn.project && p.version == turn.version && grant.can_operate(p))
                .ok_or(Error::Denied)?
        };
        let attachments = self.uploaded(turn.attachments, link, &project).await?;
        let candidates = if machine_consent.is_some() {
            target_executors(&self.core, &snapshot, &None).await?
        } else {
            executors(&self.core, &snapshot, &project.id).await?
        };
        let executor = candidates
            .into_iter()
            .find(|e| e.provider_id.as_str() == turn.provider)
            .ok_or(Error::AgentUnavailable)?;
        if let Some(model) = &turn.model {
            let catalog = self
                .core
                .cached_model_catalog(&executor, None, None, false)
                .await
                .map_err(|_| Error::AgentUnavailable)?;
            let option = catalog
                .models
                .iter()
                .find(|m| m.id == *model)
                .ok_or(Error::AgentUnavailable)?;
            if turn
                .thinking
                .as_ref()
                .is_some_and(|v| !option.thinking_options.iter().any(|t| t.id == *v))
            {
                return Err(Error::Invalid);
            }
        } else if turn.thinking.is_some() {
            return Err(Error::Invalid);
        }
        let actor =
            super::super::remote::device_actor(&decode_key(peer)?).map_err(|_| Error::Denied)?;
        let (new_task, key) = operation_identity(peer, link, &project, operation)?;
        let envelope = |stage: &str, command| {
            let mut request = CommandEnvelope::local(command);
            request.actor = actor.clone();
            request.idempotency_key = format!("lan:{stage}:{key}");
            request
        };
        let task_id = if let Some(task) = turn.task {
            checked_task(&snapshot, grant, &project.id, &task)?
                .task_id
                .clone()
        } else {
            // The peer cannot choose a local task id. The same operation always
            // resolves to the same create and submit receipts after a lost reply.
            let task_id = new_task;
            let title = turn
                .prompt
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(72)
                .collect();
            let create = envelope(
                "create",
                CoreCommand::CreateTask(CreateTask {
                    project_id: project.id.parse().map_err(|_| Error::Invalid)?,
                    task_id: task_id.clone(),
                    title,
                    preferred_executor: executor.clone(),
                }),
            );
            if !check {
                self.core
                    .execute(create)
                    .await
                    .map_err(|_| Error::Conflict)?;
            }
            task_id
        };
        let mut submit = envelope(
            "turn",
            CoreCommand::SubmitTurn(SubmitTurn {
                task_id: task_id.clone(),
                prompt: if machine_consent.is_some() {
                    turn.prompt + super::mention::HOST_CONTEXT
                } else {
                    turn.prompt
                },
                executor_override: Some(executor),
                attachments,
                review_fix: None,
                model: turn.model,
                thinking: turn.thinking,
                permission_mode: None,
            }),
        );
        submit.expected_stream_version = Some(turn.expected.unwrap_or(1));
        if check {
            if self
                .core
                .command_receipt(&submit)
                .await
                .map_err(|_| Error::Conflict)?
                .is_none()
            {
                return Ok(Reply::Unconfirmed);
            }
        } else {
            self.core
                .execute_lan_turn(submit, state.access.tools(link, &project, task_id.as_str()))
                .await
                .map_err(|_| Error::Conflict)?;
        }
        Ok(Reply::Sent {
            task: task_id.to_string(),
        })
    }
}

pub(super) fn operation_identity(
    peer: &str,
    link: &str,
    project: &super::Project,
    operation: uuid::Uuid,
) -> Result<(TaskId, String)> {
    let digest = Sha256::digest(format!(
        "lan/v1/{peer}/{link}/{}/{}/{operation}",
        project.id, project.version
    ));
    let bytes = digest[..16].try_into().map_err(|_| Error::Invalid)?;
    let id = TaskId::parse(format!("tsk_{}", ulid::Ulid::from_bytes(bytes)))
        .map_err(|_| Error::Invalid)?;
    Ok((id, hex::encode(digest)))
}

pub(super) fn checked_task<'a>(
    snapshot: &'a BootstrapSnapshot,
    grant: &Grant,
    project: &str,
    task: &str,
) -> Result<&'a agent_protocol::TaskSummary> {
    let project = catalog::projects(snapshot)
        .find(|p| p.id == project && grant.can_operate(p))
        .ok_or(Error::Denied)?;
    snapshot
        .tasks
        .iter()
        .find(|t| {
            t.task_id.as_str() == task
                && t.project_id.as_str() == project.id
                && t.working_directory.is_none()
        })
        .ok_or(Error::Denied)
}

pub(super) async fn conversation(
    core: &Core,
    grant: &Grant,
    project: &str,
    task: &str,
    before: Option<&str>,
) -> Result<Reply> {
    let snapshot = catalog::snapshot(core).await?;
    let task = checked_task(&snapshot, grant, project, task)?;
    let items = core
        .timeline(&task.task_id)
        .await
        .map_err(|_| Error::Storage)?;
    let waiting = task.active_primary_run.as_ref().is_some_and(|run| {
        matches!(
            run.state,
            RunState::WaitingForApproval | RunState::WaitingForInput
        )
    });
    let failed = items
        .iter()
        .rev()
        .find(|m| {
            matches!(
                m.kind.as_str(),
                "user_message" | "turn.failed" | "turn.interrupted"
            )
        })
        .is_some_and(|m| m.kind != "user_message");
    let approvals = if grant.delegate && task.active_primary_run.is_some() && before.is_none() {
        core.pending_approvals(&task.task_id, 50)
            .await
            .map_err(|_| Error::Storage)?
    } else {
        vec![]
    };
    let end = match before {
        None => items.len(),
        Some(cursor) => items
            .iter()
            .position(|item| item.item_id == cursor)
            .ok_or(Error::Conflict)?,
    };
    let mut earlier = false;
    let mut messages = Vec::new();
    let mut completed = std::collections::BTreeMap::new();
    let budget = MAX_REPLY.saturating_sub(
        4096 + serde_json::to_vec(&approvals)
            .map_err(|_| Error::Storage)?
            .len(),
    );
    let mut bytes = 0;
    let mut truncated = false;
    for mut item in items
        .into_iter()
        .take(end)
        .rev()
        .filter(|m| m.task_id == task.task_id)
    {
        if let (Some(turn), Some(timing)) = (&item.turn_id, item.turn_completion.take()) {
            completed.insert(turn.to_string(), timing);
        }
        match item.kind.as_str() {
            "assistant_message" | "user_message" => {}
            "turn_files" => {
                let Ok(metadata) =
                    serde_json::from_str::<agent_protocol::ArtifactMetadata>(&item.text)
                else {
                    continue;
                };
                item.text = serde_json::to_string(&metadata).map_err(|_| Error::Storage)?;
            }
            "activity" => {
                // Some drivers emit the assistant reply as a message activity.
                let Ok(activity) = serde_json::from_str::<serde_json::Value>(&item.text) else {
                    continue;
                };
                if activity["type"] == "message" {
                    let Some(text) = activity["text"].as_str() else {
                        continue;
                    };
                    text.clone_into(&mut item.text);
                    "assistant_message".clone_into(&mut item.kind);
                } else if let Some(text) = activity_summary(activity) {
                    item.text = text.to_string();
                } else {
                    continue;
                }
            }
            _ => continue,
        }
        for attachment in &mut item.attachments {
            attachment.path.clear();
            attachment.delivered_path = None;
        }
        item.turn_completion = item
            .turn_id
            .as_ref()
            .and_then(|id| completed.remove(id.as_str()));
        let mut size = serde_json::to_vec(&item).map_err(|_| Error::Storage)?.len() + 1;
        while messages.is_empty() && size > budget {
            let mut end = item.text.len() * 3 / 4;
            if end < 4 {
                return Err(Error::Invalid);
            }
            while !item.text.is_char_boundary(end) {
                end -= 1;
            }
            item.text.truncate(end);
            item.text.push('…');
            truncated = true;
            size = serde_json::to_vec(&item).map_err(|_| Error::Storage)?.len() + 1;
        }
        bytes += size;
        if bytes > budget || messages.len() >= 256 {
            earlier = true;
            break;
        }
        messages.push(item);
    }
    messages.reverse();
    Ok(Reply::Conversation {
        task: task.task_id.to_string(),
        version: task.stream_version,
        title: super::catalog::excerpt(&task.title, 120),
        active: task.active_primary_run.as_ref().map(|r| Active {
            run: r.run_id.to_string(),
            turn: r.turn_id.to_string(),
            started: r.started_at.to_rfc3339(),
            provider: r.executor.provider_id.to_string(),
        }),
        provider: task
            .last_turn_executor
            .as_ref()
            .unwrap_or(&task.preferred_executor)
            .provider_id
            .to_string(),
        running: task.active_primary_run.is_some(),
        waiting,
        failed,
        truncated,
        before: if earlier {
            messages.first().map(|i| i.item_id.clone())
        } else {
            None
        },
        approvals,
        messages,
    })
}

// Tool arguments, raw output, credentials and private reasoning stay on the
// owner. Keep nesting, status, timing and the files a tool changed.
pub(super) fn activity_summary(data: serde_json::Value) -> Option<serde_json::Value> {
    use redaction::{DeterministicRedactor, SecretRedactor};
    let clean = |s: &str| catalog::excerpt(&DeterministicRedactor.redact(s).text, 512);
    if data["type"] == "message" {
        return Some(serde_json::json!({"type":"message","text": clean(data["text"].as_str()?)}));
    }
    if !matches!(
        data["type"].as_str()?,
        "tool" | "subagent" | "thought" | "tool_call" | "tool_result"
    ) {
        return None;
    }
    let mut summary = serde_json::json!({});
    for key in [
        "type",
        "name",
        "title",
        "status",
        "category",
        "parentId",
        "startedAt",
    ] {
        if let Some(s) = data[key].as_str() {
            summary[key] = clean(s).into();
        }
    }
    // Preserve child relationships without exporting driver session handles.
    for key in ["childId", "childSessionId", "sessionId"] {
        if let Some(id) = data[key].as_str().filter(|s| !s.is_empty()) {
            summary[key] = format!("{:x}", Sha256::digest(id)).into();
        }
    }
    if data["type"] == "subagent"
        && matches!(
            data["details"].as_str(),
            Some("history" | "history_partial" | "result_only")
        )
    {
        summary["details"] = data["details"].clone();
    }
    if data["type"] != "thought" {
        for key in [
            "file_path",
            "path",
            "target_file",
            "AbsolutePath",
            "description",
        ] {
            if let Some(value) = data["input"][key].as_str() {
                summary["input"][key] = clean(value).into();
            }
        }
    }
    if let Some(ms) = data["durationMs"].as_u64() {
        summary["durationMs"] = ms.into();
    }
    if let Some(changes) = data["changes"].as_array() {
        summary["changes"] = changes
            .iter()
            .take(64)
            .filter_map(|v| {
                v["path"]
                    .as_str()
                    .map(|path| serde_json::json!({"path":clean(path)}))
            })
            .collect();
    }
    Some(summary)
}
