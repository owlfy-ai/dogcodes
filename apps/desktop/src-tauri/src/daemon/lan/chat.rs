//! A narrow admission path for paired computers. The host chooses the real
//! installation, account, project roots and permission defaults. No raw Core
//! commands, credentials or filesystem paths cross the LAN.
use super::{
    Core, Error, Grant, Result, Shared, catalog, decode_key, identity,
    wire::{Message, Reply},
};
use agent_domain::{ExecutorRef, RunState, TaskId};
use agent_protocol::{BootstrapSnapshot, CommandEnvelope, CoreCommand, CreateTask, SubmitTurn};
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
}

pub(super) fn owns(grant: &Grant, project: &catalog::Project, task: &str) -> bool {
    grant.chat
        && grant
            .owned
            .get(task)
            .is_some_and(|row| row.project == project.id && row.version == project.version)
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

impl Shared {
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
            .filter(|g| g.id == link && g.chat)
            .ok_or(Error::Denied)?;
        let snapshot = catalog::snapshot(&self.core).await?;
        let project = catalog::projects(&snapshot)
            .find(|p| {
                p.id == turn.project && p.version == turn.version && catalog::permits(grant, p)
            })
            .ok_or(Error::Denied)?;
        let executor = executors(&self.core, &snapshot)
            .await?
            .into_iter()
            .find(|e| e.provider_id.as_str() == turn.provider)
            .ok_or(Error::AgentUnavailable)?;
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
                        && owns(grant, &project, &task)
                })
                .ok_or(Error::Denied)?;
            if task.preferred_executor != executor {
                return Err(Error::AgentUnavailable);
            }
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
                    preferred_executor: executor,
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
                executor_override: None,
                attachments: vec![],
                review_fix: None,
                model: None,
                thinking: None,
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

pub(super) async fn conversation(
    core: &Core,
    grant: &Grant,
    project: &str,
    task: &str,
) -> Result<Reply> {
    let snapshot = catalog::snapshot(core).await?;
    let project = catalog::projects(&snapshot)
        .find(|p| p.id == project && catalog::permits(grant, p) && owns(grant, p, task))
        .ok_or(Error::Denied)?;
    let task = snapshot
        .tasks
        .iter()
        .find(|t| {
            t.task_id.as_str() == task
                && t.project_id.as_str() == project.id
                && t.working_directory.is_none()
        })
        .ok_or(Error::Denied)?;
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
    let mut messages = Vec::new();
    let mut bytes = 0;
    let mut truncated = false;
    for m in items.iter().rev().filter(|m| {
        m.task_id == task.task_id && matches!(m.kind.as_str(), "assistant_message" | "user_message")
    }) {
        let mut text = m.text.clone();
        // Reserve space for JSON escaping; return only a bounded recent window.
        while serde_json::to_vec(&text).map_err(|_| Error::Storage)?.len() > 24000 {
            let mut end = text.len() * 3 / 4;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
            text.push('…');
            truncated = true;
        }
        bytes += serde_json::to_vec(&text).map_err(|_| Error::Storage)?.len();
        if bytes > 54000 || messages.len() >= 40 {
            truncated = true;
            break;
        }
        messages.push(Message {
            user: m.kind == "user_message",
            text,
        });
    }
    messages.reverse();
    Ok(Reply::Conversation {
        task: task.task_id.to_string(),
        version: task.stream_version,
        provider: task.preferred_executor.provider_id.to_string(),
        running: task.active_primary_run.is_some(),
        waiting,
        failed,
        truncated,
        messages,
    })
}
