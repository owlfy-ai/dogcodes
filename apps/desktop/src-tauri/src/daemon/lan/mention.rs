//! A mention owns one fresh turn. Never accept a caller-supplied task, workspace
//! or session id, and never expose the owner's scratch history or later turns.
use super::{Error, Project, Reply, Result, Shared, catalog, chat, decode_key};
use agent_domain::{ProjectId, RunState, SCRATCH_PROJECT_NAME};
use agent_protocol::{
    ActorRef, BootstrapSnapshot, CancelTurn, CommandEnvelope, CoreCommand, RegisterProject,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

// Keep the user's question unchanged in the UI. Tell a generic coding agent
// what "your configuration" refers to in a projectless computer mention.
pub(super) const HOST_CONTEXT: &str = "\n\n<dogcodes-context>\nThe user addressed this computer over the LAN. There is no selected project. For questions about this computer, check its actual configuration or service status with permitted tools. Report what you verified, omit secrets and reply in the user's language.\n</dogcodes-context>";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    operation: String,
    target: Target,
    pub action: Action,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Target {
    Machine,
    Bot { id: Option<String> },
    Project { id: String, version: u64 },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Action {
    Start { prompt: String, provider: String },
    AskBot { prompt: String },
    Result,
    Cancel,
}

impl Shared {
    // The owner's ordinary projectless chats already get a private folder per
    // task. A desktop initialized with an existing project can lack the root.
    pub(super) async fn assistant_project(
        &self,
        snapshot: &BootstrapSnapshot,
        create: bool,
    ) -> Result<Project> {
        let root = self.core.conversation_draft_root().ok_or(Error::Denied)?;
        let (id, version) = if let Some(p) = snapshot
            .projects
            .iter()
            .find(|p| p.target_id.is_none() && Path::new(&p.path) == root)
        {
            if p.display_name != SCRATCH_PROJECT_NAME || !p.additional_directories.is_empty() {
                return Err(Error::Denied);
            }
            (p.project_id.clone(), p.stream_version)
        } else if create {
            let id = ProjectId::new();
            let mut register =
                CommandEnvelope::local(CoreCommand::RegisterProject(RegisterProject {
                    project_id: id.clone(),
                    target_id: None,
                    additional_directories: vec![],
                    display_name: SCRATCH_PROJECT_NAME.into(),
                    path: root.to_string_lossy().into_owned(),
                }));
            register.actor = ActorRef::SystemRecovery;
            self.core
                .execute(register)
                .await
                .map_err(|_| Error::Conflict)?;
            (id, 1)
        } else {
            return Err(Error::Denied);
        };
        Ok(Project {
            id: id.to_string(),
            name: SCRATCH_PROJECT_NAME.into(),
            target: None,
            version,
        })
    }

    pub(super) async fn mention(&self, peer: &str, link: &str, req: Request) -> Result<Reply> {
        let operation = uuid::Uuid::parse_str(&req.operation).map_err(|_| Error::Invalid)?;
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
        if let Target::Bot { id } = req.target {
            use sha2::{Digest, Sha256};
            if id
                .as_deref()
                .is_some_and(|id| !uuid::Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id))
            {
                return Err(Error::Invalid);
            }
            let digest = Sha256::digest(format!(
                "lan/bot/v1/{peer}/{link}/{}/{operation}",
                id.as_deref().unwrap_or_default()
            ));
            let bytes = digest[..16].try_into().map_err(|_| Error::Invalid)?;
            let request =
                agent_domain::CommandId::parse(format!("cmd_{}", ulid::Ulid::from_bytes(bytes)))
                    .map_err(|_| Error::Invalid)?;
            let actor = super::super::remote::device_actor(&decode_key(peer)?)
                .map_err(|_| Error::Denied)?;
            let reply = match req.action {
                Action::AskBot { prompt } if !prompt.trim().is_empty() && prompt.len() <= 12000 => {
                    let state = self.state.lock().await;
                    if state.config.grants.get(peer) != Some(&grant) {
                        return Err(Error::Denied);
                    }
                    self.core
                        .ask_lan_bot(actor, id, request, prompt)
                        .await
                        .map_err(|_| Error::Conflict)?;
                    Reply::BotStarted
                }
                Action::Result => {
                    let (question, answer) = self
                        .core
                        .lan_bot_result(&actor, id.as_deref(), &request)
                        .await
                        .map_err(|_| Error::Denied)?;
                    Reply::Mention {
                        question,
                        running: answer.is_none(),
                        failed: answer.as_deref() == Some(""),
                        answer: answer.unwrap_or_default(),
                        waiting: false,
                    }
                }
                _ => return Err(Error::Invalid),
            };
            if self.state.lock().await.config.grants.get(peer) != Some(&grant) {
                return Err(Error::Denied);
            }
            return Ok(reply);
        }
        if matches!(req.action, Action::AskBot { .. }) {
            return Err(Error::Invalid);
        }
        if let Action::Start { prompt, provider } = req.action {
            if prompt.trim().is_empty() || prompt.len() > 12000 {
                return Err(Error::Invalid);
            }
            let (project, version, machine_grant, replay) = match req.target {
                Target::Bot { .. } => return Err(Error::Invalid),
                Target::Project { id, version } => (id, version, None, false),
                Target::Machine => {
                    let snapshot = catalog::snapshot(&self.core).await?;
                    if !chat::local_agents(&self.core, &snapshot)
                        .await?
                        .contains(&provider)
                    {
                        return Err(Error::AgentUnavailable);
                    }
                    // After a lost acknowledgment only check the exact receipt.
                    let replay = if let Ok(root) = self.assistant_project(&snapshot, false).await {
                        let (_, key) = chat::operation_identity(peer, link, &root, operation)?;
                        self.core
                            .lan_turn_range(&key)
                            .await
                            .map_err(|_| Error::Storage)?
                            .is_some()
                    } else {
                        false
                    };
                    (String::new(), 0, Some(&grant), replay)
                }
            };
            return self
                .send_turn(
                    peer,
                    link,
                    chat::Turn {
                        project,
                        version,
                        operation: req.operation,
                        provider,
                        prompt,
                        task: None,
                        expected: None,
                        model: None,
                        thinking: None,
                        attachments: vec![],
                    },
                    replay,
                    machine_grant,
                )
                .await;
        }

        let _gate = self.project_gate.read().await;
        let snapshot = catalog::snapshot(&self.core).await?;
        let machine = matches!(req.target, Target::Machine);
        let project = match req.target {
            Target::Bot { .. } => return Err(Error::Invalid),
            Target::Machine => self.assistant_project(&snapshot, false).await?,
            Target::Project { id, version } => catalog::projects(&snapshot)
                .find(|p| p.id == id && p.version == version && grant.can_operate(p))
                .ok_or(Error::Denied)?,
        };
        let (id, key) = chat::operation_identity(peer, link, &project, operation)?;
        let task = snapshot
            .tasks
            .iter()
            .find(|t| t.task_id == id && t.project_id.as_str() == project.id)
            .ok_or(Error::Denied)?;
        let range = self
            .core
            .lan_turn_range(&key)
            .await
            .map_err(|_| Error::Storage)?
            .ok_or(Error::Denied)?;
        let items = self.core.timeline(&id).await.map_err(|_| Error::Storage)?;
        let question = items
            .iter()
            .find(|m| m.kind == "user_message" && range.contains(&m.sequence))
            .ok_or(Error::Denied)?;
        let turn = question.turn_id.as_ref().ok_or(Error::Denied)?;
        let active = task
            .active_primary_run
            .as_ref()
            .filter(|r| r.turn_id == *turn);
        let state = self.state.lock().await;
        if state.config.grants.get(peer) != Some(&grant) {
            return Err(Error::Denied);
        }
        if matches!(req.action, Action::Cancel) {
            let run = active.ok_or(Error::Conflict)?;
            let mut cmd = CommandEnvelope::local(CoreCommand::CancelTurn(CancelTurn {
                task_id: id,
                turn_id: turn.clone(),
                run_id: run.run_id.clone(),
            }));
            cmd.actor = super::super::remote::device_actor(&decode_key(peer)?)
                .map_err(|_| Error::Denied)?;
            cmd.expected_stream_version = Some(task.stream_version);
            self.core.execute(cmd).await.map_err(|_| Error::Conflict)?;
            return Ok(Reply::Cancelled);
        }
        drop(state);
        let mut answer = String::new();
        let mut failed = false;
        for m in items.iter().filter(|m| m.turn_id.as_ref() == Some(turn)) {
            match m.kind.as_str() {
                "turn.failed" | "turn.interrupted" => failed = true,
                "assistant_message" if !m.text.trim().is_empty() => answer.clone_from(&m.text),
                "activity" => {
                    if let Ok(data) = serde_json::from_str::<serde_json::Value>(&m.text)
                        && data["type"] == "message"
                        && data.get("parentId").is_none_or(serde_json::Value::is_null)
                        && let Some(text) = data["text"].as_str().filter(|s| !s.trim().is_empty())
                    {
                        text.clone_into(&mut answer);
                    }
                }
                _ => {}
            }
        }
        Ok(Reply::Mention {
            question: if machine {
                question
                    .text
                    .strip_suffix(HOST_CONTEXT)
                    .unwrap_or(&question.text)
                    .to_owned()
            } else {
                question.text.clone()
            },
            answer: catalog::excerpt(&answer, 100_000),
            running: active.is_some(),
            waiting: active.is_some_and(|r| {
                matches!(
                    r.state,
                    RunState::WaitingForApproval | RunState::WaitingForInput
                )
            }),
            failed: failed || (active.is_none() && answer.is_empty()),
        })
    }
}
