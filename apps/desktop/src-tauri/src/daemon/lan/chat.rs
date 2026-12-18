//! A narrow admission path for paired computers. The host chooses the real
//! installation, account, project roots and permission defaults. No raw Core
//! commands, credentials or filesystem paths cross the LAN.
use super::{
    Core, Error, Grant, Result, Shared, catalog, decode_key, identity,
    wire::{Active, MAX_REPLY, Reply},
};
use agent_domain::{ExecutorRef, RunState, TaskId};
use agent_protocol::{
    BootstrapSnapshot, CancelTurn, CommandEnvelope, CoreCommand, CreateTask, SubmitTurn,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize, Clone, PartialEq)]
pub(super) struct Owned {
    project: String,
    version: u64,
}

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
    pub model: Option<String>,
    pub thinking: Option<String>,
}

pub(super) fn owns(grant: &Grant, project: &catalog::Project, task: &str) -> bool {
    grant.can_operate(project)
        && grant
            .owned
            .get(task)
            .is_some_and(|row| row.project == project.id && row.version == project.version)
}

pub(super) fn accessible(grant: &Grant, project: &catalog::Project, task: &str) -> bool {
    (grant.shared_chats && grant.can_operate(project)) || owns(grant, project, task)
}

async fn executors(core: &Core, snapshot: &BootstrapSnapshot) -> Result<Vec<ExecutorRef>> {
    Ok(core
        .available_execution_candidates()
        .await
        .map_err(|_| Error::Storage)?
        .into_iter()
        .filter(|e| {
            e.account_id.is_none()
                && e.provider_id.as_str() != "fake"
                && snapshot.installations.iter().any(|i| {
                    i.target_id.is_none()
                        && Some(i.installation_id.as_str()) == e.installation_id.as_deref()
                })
        })
        .collect())
}

pub(super) async fn agents(core: &Core, snapshot: &BootstrapSnapshot) -> Result<Vec<String>> {
    let mut result = Vec::new();
    for executor in executors(core, snapshot).await? {
        let provider = executor.provider_id.to_string();
        if !result.contains(&provider) {
            result.push(provider);
        }
    }
    Ok(result)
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
    let executor = executors(core, &snapshot)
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

impl Shared {
    pub(super) async fn cancel(
        &self,
        peer: &str,
        link: &str,
        project: &str,
        task: &str,
        run: &str,
    ) -> Result<Reply> {
        let _gate = self.project_gate.lock().await;
        let state = self.state.lock().await;
        let grant = state
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == link)
            .ok_or(Error::Denied)?;
        let snapshot = catalog::snapshot(&self.core).await?;
        let task = checked_task(&snapshot, grant, project, task)?;
        let active = task
            .active_primary_run
            .as_ref()
            .filter(|r| r.run_id.as_str() == run)
            .ok_or(Error::Conflict)?;
        let mut command = CommandEnvelope::local(CoreCommand::CancelTurn(CancelTurn {
            task_id: task.task_id.clone(),
            turn_id: active.turn_id.clone(),
            run_id: active.run_id.clone(),
        }));
        command.actor =
            super::super::remote::device_actor(&decode_key(peer)?).map_err(|_| Error::Denied)?;
        command.expected_stream_version = Some(task.stream_version);
        self.core
            .execute(command)
            .await
            .map_err(|_| Error::Conflict)?;
        Ok(Reply::Cancelled)
    }

    pub(super) async fn send_turn(&self, peer: &str, link: &str, turn: Turn) -> Result<Reply> {
        let operation = uuid::Uuid::parse_str(&turn.operation).map_err(|_| Error::Invalid)?;
        if turn.prompt.trim().is_empty()
            || turn.prompt.len() > 12000
            || turn.task.is_some() != turn.expected.is_some()
        {
            return Err(Error::Invalid);
        }
        // Serialize project edits and permission changes through durable admission,
        // never through the actual agent run.
        let _project = self.project_gate.lock().await;
        let mut state = self.state.lock().await;
        let grant = state
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == link)
            .ok_or(Error::Denied)?;
        let snapshot = catalog::snapshot(&self.core).await?;
        let project = catalog::projects(&snapshot)
            .find(|p| p.id == turn.project && p.version == turn.version && grant.can_operate(p))
            .ok_or(Error::Denied)?;
        let executor = executors(&self.core, &snapshot)
            .await?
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
        let digest = Sha256::digest(format!(
            "lan/v1/{peer}/{link}/{}/{}/{operation}",
            project.id, project.version
        ));
        let key = hex::encode(digest);
        let envelope = |stage: &str, command| {
            let mut request = CommandEnvelope::local(command);
            request.actor = actor.clone();
            request.idempotency_key = format!("lan:{stage}:{key}");
            request
        };
        let task_id = if let Some(task) = turn.task {
            let task = snapshot
                .tasks
                .iter()
                .find(|t| {
                    t.task_id.as_str() == task
                        && t.project_id.as_str() == project.id
                        && t.working_directory.is_none()
                        && accessible(grant, &project, &task)
                })
                .ok_or(Error::Denied)?;

            task.task_id.clone()
        } else {
            // The peer cannot choose a local task id. The same operation always
            // resolves to the same create and submit receipts after a lost reply.
            let bytes = digest[..16].try_into().map_err(|_| Error::Invalid)?;
            let task_id = TaskId::parse(format!("tsk_{}", ulid::Ulid::from_bytes(bytes)))
                .map_err(|_| Error::Invalid)?;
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
            self.core
                .execute(create)
                .await
                .map_err(|_| Error::Conflict)?;
            let mut config = state.config.clone();
            config
                .grants
                .get_mut(peer)
                .ok_or(Error::Denied)?
                .owned
                .insert(
                    task_id.to_string(),
                    Owned {
                        project: project.id,
                        version: project.version,
                    },
                );
            identity::save(&self.directory, &config)?;
            state.config = config;
            task_id
        };
        let mut submit = envelope(
            "turn",
            CoreCommand::SubmitTurn(SubmitTurn {
                task_id: task_id.clone(),
                prompt: turn.prompt,
                executor_override: Some(executor),
                attachments: vec![],
                review_fix: None,
                model: turn.model,
                thinking: turn.thinking,
                permission_mode: None,
            }),
        );
        submit.expected_stream_version = Some(turn.expected.unwrap_or(1));
        self.core
            .execute(submit)
            .await
            .map_err(|_| Error::Conflict)?;
        Ok(Reply::Sent {
            task: task_id.to_string(),
        })
    }
}

fn checked_task<'a>(
    snapshot: &'a BootstrapSnapshot,
    grant: &Grant,
    project: &str,
    task: &str,
) -> Result<&'a agent_protocol::TaskSummary> {
    let project = catalog::projects(snapshot)
        .find(|p| p.id == project && accessible(grant, p, task))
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
    // Share the text timeline with stable turn and message IDs, never local
    // attachment handles, tool logs, credentials or arbitrary event payloads.
    let mut messages = Vec::new();
    let mut completed = std::collections::BTreeMap::new();
    let mut bytes = 0;
    let mut truncated = false;
    for mut item in items
        .into_iter()
        .rev()
        .filter(|m| m.task_id == task.task_id)
    {
        if let (Some(turn), Some(mut timing)) = (&item.turn_id, item.turn_completion.take()) {
            timing.usage = None;
            completed.insert(turn.to_string(), timing);
        }
        match item.kind.as_str() {
            "assistant_message" | "user_message" => {}
            "activity" => {
                // Some drivers emit the assistant reply as a message activity.
                let Ok(activity) = serde_json::from_str::<serde_json::Value>(&item.text) else {
                    continue;
                };
                if activity["type"] != "message" {
                    continue;
                }
                let Some(text) = activity["text"].as_str() else {
                    continue;
                };
                text.clone_into(&mut item.text);
                "assistant_message".clone_into(&mut item.kind);
            }
            _ => continue,
        }
        item.attachments.clear();
        item.turn_completion = item
            .turn_id
            .as_ref()
            .and_then(|id| completed.remove(id.as_str()));
        let mut size = serde_json::to_vec(&item).map_err(|_| Error::Storage)?.len() + 1;
        while messages.is_empty() && size > MAX_REPLY - 4096 {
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
        if bytes > MAX_REPLY - 4096 {
            truncated = true;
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
        messages,
    })
}
