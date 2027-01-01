//! Shared desktop and paired-device operations. Identity comes from the
//! authenticated transport, never from an LLM or a workflow request.
use super::{
    intent::parse_intent,
    invalid,
    project::{ProjectResolution, resolve_local_product, resolve_project},
};
use crate::{Core, CoreError};
use agent_domain::{ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef,
    workflow::{Control, MemoryEntry, MemoryKind, Plan},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum WorkflowCall {
    Bots {},
    Github {
        request: super::GithubCall,
    },
    DispatchGate {
        paused: Option<bool>,
        version: Option<u64>,
    },
    SearchBots {
        text: String,
    },
    PhoneAsk {
        request_id: agent_domain::CommandId,
        text: String,
    },
    PhoneProposal {
        request_id: agent_domain::CommandId,
        confirm: Option<String>,
    },
    Monitor {
        after: u64,
    },
    WorkflowOwner {
        id: WorkflowId,
    },
    AsBot {
        bot_id: String,
        call: Box<WorkflowCall>,
    },
    WorkerQuestions {
        id: WorkflowId,
    },
    AnswerWorker {
        id: WorkflowId,
        node: String,
        attempt: u16,
        response: agent_protocol::RespondToApproval,
    },
    Metrics {
        id: WorkflowId,
    },
    Workspace {
        id: WorkflowId,
        version: u64,
        action: super::storage::Operation,
    },
    ResumeTest {
        id: WorkflowId,
        version: u64,
        profile: agent_protocol::workflow::TestProfile,
    },
    Recheck {
        id: WorkflowId,
        version: u64,
    },
    Answer {
        id: WorkflowId,
        version: u64,
        reply: String,
    },
    Bot {
        request: super::BotCall,
    },
    Memories {
        project_id: Option<ProjectId>,
    },
    SaveMemory {
        id: agent_domain::MemoryId,
        project_id: Option<ProjectId>,
        kind: MemoryKind,
        text: String,
        version: u64,
    },
    DeleteMemory {
        id: agent_domain::MemoryId,
        project_id: Option<ProjectId>,
        kind: MemoryKind,
        version: u64,
    },
    ResolveProject {
        text: String,
    },
    Preview {
        text: String,
        project_id: Option<ProjectId>,
    },
    Candidates {
        project_id: ProjectId,
    },
    Start {
        id: WorkflowId,
        plan: Plan,
    },
    Control {
        id: WorkflowId,
        version: u64,
        control: Control,
    },
    List {
        project_id: Option<ProjectId>,
    },
    Changes {
        after: u64,
    },
    Get {
        id: WorkflowId,
    },
    ApprovalHistory {
        id: WorkflowId,
    },
    PublicationStatus {
        id: WorkflowId,
    },
    PublicationTarget {
        id: WorkflowId,
        version: u64,
        head: String,
    },
    PublishCandidate {
        id: WorkflowId,
        version: u64,
        head: String,
        origin: String,
        open_pr: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_branch: Option<String>,
    },
    AdoptGroup {
        id: WorkflowId,
        version: u64,
        head: String,
    },
    UndoAdoption {
        id: WorkflowId,
        version: u64,
        head: String,
    },
    AdoptDelivery {
        id: WorkflowId,
        version: u64,
        head: String,
    },
    Screenshot {
        id: WorkflowId,
        head: String,
        round: u16,
        tag: String,
    },
    ReviewCandidate {
        id: WorkflowId,
        version: u64,
        head: String,
        notes: Vec<super::ReviewNote>,
    },
    DeliveryDiff {
        id: WorkflowId,
        head: String,
    },
    Report {
        id: WorkflowId,
        node_id: String,
        attempt: u16,
    },
}

impl Core {
    pub(super) async fn resolve_mention(
        &self,
        actor: &ActorRef,
        name: String,
        owner: Option<&str>,
    ) -> Result<ProjectResolution, CoreError> {
        let mut projects = self.repository.bootstrap().await?.projects;
        projects.retain(|p| p.display_name != agent_domain::SCRATCH_PROJECT_NAME);
        let mut aliases = self.repository.workflow_aliases(owner).await?;
        if actor != &ActorRef::LocalUser {
            return Ok(resolve_project(&name, &projects, &aliases));
        }
        tokio::task::spawn_blocking(move || resolve_local_product(&name, &projects, &mut aliases))
            .await
            .map_err(|_| invalid("project lookup failed"))
    }

    pub async fn workflow_call(
        self: &Arc<Self>,
        actor: ActorRef,
        call: WorkflowCall,
    ) -> Result<Value, CoreError> {
        // Keep the large dispatcher off the stack of nested desktop and RPC futures.
        Box::pin(self.handle_workflow_call(actor, call)).await
    }

    async fn handle_workflow_call(
        self: &Arc<Self>,
        actor: ActorRef,
        call: WorkflowCall,
    ) -> Result<Value, CoreError> {
        if actor == ActorRef::SystemRecovery {
            return Err(invalid("workflow requires an authenticated user"));
        }
        let (bot_id, call) = match call {
            WorkflowCall::AsBot { bot_id, call } => {
                if !uuid::Uuid::parse_str(&bot_id).is_ok_and(|u| u.to_string() == bot_id) {
                    return Err(invalid("invalid bot id"));
                }
                if !matches!(
                    &*call,
                    WorkflowCall::Bot {
                        request: super::BotCall::Save { .. }
                            | super::BotCall::ImportTemplate { .. }
                            | super::BotCall::Runtimes {}
                    }
                ) && self.bot_profile(Some(&bot_id)).await?.0 == 0
                {
                    return Err(invalid("unknown bot"));
                }
                (Some(bot_id), *call)
            }
            other => (None, other),
        };
        let owner = bot_id.as_deref();
        match &call {
            WorkflowCall::WorkerQuestions { id }
            | WorkflowCall::AnswerWorker { id, .. }
            | WorkflowCall::Metrics { id, .. }
            | WorkflowCall::Workspace { id, .. }
            | WorkflowCall::ResumeTest { id, .. }
            | WorkflowCall::Recheck { id, .. }
            | WorkflowCall::Answer { id, .. }
            | WorkflowCall::Control { id, .. }
            | WorkflowCall::Get { id, .. }
            | WorkflowCall::ApprovalHistory { id, .. }
            | WorkflowCall::PublicationStatus { id, .. }
            | WorkflowCall::PublicationTarget { id, .. }
            | WorkflowCall::PublishCandidate { id, .. }
            | WorkflowCall::AdoptGroup { id, .. }
            | WorkflowCall::UndoAdoption { id, .. }
            | WorkflowCall::AdoptDelivery { id, .. }
            | WorkflowCall::Screenshot { id, .. }
            | WorkflowCall::ReviewCandidate { id, .. }
            | WorkflowCall::DeliveryDiff { id, .. }
            | WorkflowCall::Report { id, .. } => {
                if self.workflow(id).await?.plan.bot_id != bot_id {
                    return Err(invalid("bot task mismatch"));
                }
            }
            WorkflowCall::Start { plan, .. }
                if plan.bot_id != bot_id
                    || plan
                        .supervision
                        .as_ref()
                        .is_some_and(|s| s.companions.iter().any(|c| c.plan.bot_id != bot_id)) =>
            {
                return Err(invalid("bot plan mismatch"));
            }
            _ => {}
        }
        Ok(match call {
            WorkflowCall::AsBot { .. } => return Err(invalid("nested bot scope")),
            WorkflowCall::WorkflowOwner { id } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                json!(self.workflow(&id).await?.plan.bot_id)
            }
            WorkflowCall::PhoneAsk { request_id, text } => {
                if !matches!(actor, ActorRef::PairedDevice(_)) {
                    return Err(invalid("paired device required"));
                }
                let version = self.bot_profile(owner).await?.0;
                self.bot_call(
                    bot_id,
                    super::BotCall::Send {
                        request_id,
                        version,
                        text,
                        supplement_to: None,
                        independent: false,
                        attachments: vec![],
                        project_id: None,
                        workflow_id: None,
                    },
                    actor,
                )
                .await?
            }
            WorkflowCall::PhoneProposal {
                request_id,
                confirm,
            } => {
                self.phone_proposal(owner, actor, &request_id, confirm.as_deref())
                    .await?
            }
            WorkflowCall::Monitor { after } => {
                let rows = self.repository.workflow_changes(after).await?;
                let cursor = rows.last().map_or(after, |r| r.0);
                let more = rows.len() == 32;
                let cards = rows
                    .into_iter()
                    .filter(|(_, w)| owner.is_none() || w.plan.bot_id == bot_id)
                    .map(|(_, w)| monitor(&w))
                    .collect::<Vec<_>>();
                json!({"cursor":cursor,"more":more,"rows":cards})
            }
            WorkflowCall::DispatchGate { paused, version } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local control required"));
                }
                self.dispatch_gate(owner, paused, version).await?
            }
            WorkflowCall::Github { request } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local GitHub action required"));
                }
                Box::pin(self.github_call(owner, request)).await?
            }
            WorkflowCall::Bots {} => json!(self.bot_directory().await?),
            WorkflowCall::SearchBots { text } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                json!(self.search_bot_chats(&text).await?)
            }
            WorkflowCall::WorkerQuestions { id } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local questions required"));
                }
                self.worker_questions(&self.workflow(&id).await?).await?
            }
            WorkflowCall::AnswerWorker {
                id,
                node,
                attempt,
                response,
            } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local answer required"));
                }
                Box::pin(self.answer_worker(&id, &node, attempt, response)).await?;
                Value::Null
            }
            WorkflowCall::Metrics { id } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local metrics required"));
                }
                self.workflow_metrics(&self.workflow(&id).await?).await?
            }
            WorkflowCall::Workspace {
                id,
                version,
                action,
            } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local workspace action required"));
                }
                self.workspace_storage(&id, version, action).await?
            }
            WorkflowCall::ApprovalHistory { id } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                let w = self.workflow(&id).await?;
                let through = self.repository.event_head().await?;
                let mut history = Vec::new();
                for (node, attempts) in &w.attempts {
                    for a in attempts {
                        let Some(binding) = &a.binding else { continue };
                        let mut after = binding.queued_sequence;
                        let end = a.terminal_sequence.unwrap_or(through);
                        let mut pending = std::collections::BTreeMap::new();
                        while after < end {
                            let events = self
                                .repository
                                .task_events_of_types(
                                    &a.task_id,
                                    after,
                                    end,
                                    &[
                                        "approval.requested",
                                        "approval.resolved",
                                        "approval.expired",
                                    ],
                                    128,
                                )
                                .await?;
                            let Some(last) = events.last() else { break };
                            if last.sequence <= after {
                                break;
                            }
                            after = last.sequence;
                            for e in events {
                                if e.payload["turnId"] != binding.turn_id.as_str() {
                                    continue;
                                }
                                let Some(key) = e.payload["approvalId"].as_str() else {
                                    continue;
                                };
                                if e.event_type == "approval.requested" {
                                    if e.payload["toolName"] == "user_question" {
                                        continue;
                                    }
                                    pending.insert(key.to_owned(), (e.sequence, history.len()));
                                    history.push(json!({"node":node,"attempt":a.number,"at":e.occurred_at.timestamp_millis(),
                                        "state":if a.terminal_sequence.is_some() {"expired"}else{"pending"}}));
                                } else if let Some(&(seq, i)) = pending.get(key)
                                    && e.payload["requestedAtSequence"]
                                        .as_u64()
                                        .is_none_or(|s| s == seq)
                                {
                                    history[i]["state"] =
                                        json!(if e.event_type == "approval.resolved" {
                                            "resolved"
                                        } else {
                                            "expired"
                                        });
                                    pending.remove(key);
                                }
                            }
                        }
                    }
                }
                history.sort_by_key(|e| e["at"].as_i64());
                Value::Array(history)
            }
            WorkflowCall::PublicationStatus { id } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                let receipt = self
                    .workflow(&id)
                    .await?
                    .desk
                    .and_then(|d| d.publication)
                    .ok_or_else(|| invalid("no publication"))?;
                let pr = agent_protocol::workflow::PrTarget {
                    repository: receipt.repository.ok_or_else(|| invalid("no repository"))?,
                    number: receipt.pull_request.ok_or_else(|| invalid("no PR"))?,
                    trigger: agent_protocol::workflow::Trigger::Settled,
                };
                if !super::coordinator::github::valid(&pr) {
                    return Err(invalid("invalid PR"));
                }
                let mut status = super::coordinator::github::fetch_mode(&pr, &receipt.head, true)
                    .await
                    .ok_or_else(|| invalid("PR unavailable"))?;
                status.details = self.redactor.redact(&status.details).text;
                json!(status)
            }
            WorkflowCall::PublicationTarget { id, version, head } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                json!(self.publication_target(&id, version, &head).await?.1)
            }
            WorkflowCall::PublishCandidate {
                id,
                version,
                head,
                origin,
                open_pr,
                base_branch,
            } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                let receipt = self
                    .export_revision(
                        &id,
                        version,
                        &head,
                        &origin,
                        open_pr,
                        base_branch.as_deref(),
                    )
                    .await?;
                let branch = receipt.branch.clone();
                self.record_workflow(&id, version, super::Change::Published { receipt }, None)
                    .await?;
                json!(branch)
            }
            WorkflowCall::ResumeTest {
                id,
                version,
                profile,
            } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                let w = self.workflow(&id).await?;
                self.authorize_delivery(&w.plan, &actor).await?;
                self.record_workflow(
                    &id,
                    version,
                    super::Change::Coordination {
                        event: super::coordinator::Event::ResumeTest { profile },
                    },
                    None,
                )
                .await?;
                json!(self.workflow(&id).await?)
            }
            WorkflowCall::Recheck { id, version } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                let w = self.workflow(&id).await?;
                self.authorize_delivery(&w.plan, &actor).await?;
                self.record_workflow(
                    &id,
                    version,
                    super::Change::Coordination {
                        event: super::coordinator::Event::Recheck,
                    },
                    None,
                )
                .await?;
                json!(self.workflow(&id).await?)
            }
            WorkflowCall::Answer { id, version, reply } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local action required"));
                }
                self.check_bot_text(&reply)?;
                self.record_workflow(
                    &id,
                    version,
                    super::Change::Coordination {
                        event: super::coordinator::Event::Resolve { reply },
                    },
                    None,
                )
                .await?;
                json!(self.workflow(&id).await?)
            }
            WorkflowCall::Bot { request } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("desktop bot access required"));
                }
                Box::pin(self.bot_call(bot_id, request, actor)).await?
            }
            WorkflowCall::Memories { project_id } => json!(
                self.repository
                    .workflow_memories(project_id.as_ref())
                    .await?
                    .into_iter()
                    .filter(|n| super::memory::owned(n, owner))
                    .collect::<Vec<_>>()
            ),
            WorkflowCall::SaveMemory {
                id,
                project_id,
                kind,
                text,
                version,
            } => {
                let text = text.trim();
                if text.is_empty()
                    || text.len() > 4096
                    || (kind == MemoryKind::Alias
                        && (text.len() > 128 || project_id.is_none() || text.contains(['/', '\\'])))
                {
                    return Err(invalid("invalid memory content"));
                }
                let cleaned = self.redactor.redact(text);
                if cleaned.finding_count() > 0 {
                    return Err(invalid("sensitive data in memory"));
                }
                let item = MemoryEntry {
                    meta: Some(agent_protocol::workflow::MemoryMeta {
                        bot_id,
                        ..super::memory::manual()
                    }),
                    id,
                    project_id,
                    kind,
                    text: text.into(),
                    version,
                    author: actor,
                    updated_at: chrono::Utc::now().timestamp_millis(),
                };
                self.repository.edit_workflow_memory(&item, false).await?;
                json!({"id":item.id,"version":version+1})
            }
            WorkflowCall::DeleteMemory {
                id,
                project_id,
                kind,
                version,
            } => {
                let item = MemoryEntry {
                    meta: Some(agent_protocol::workflow::MemoryMeta {
                        bot_id,
                        ..super::memory::manual()
                    }),
                    id,
                    project_id,
                    kind,
                    text: String::new(),
                    version,
                    author: actor,
                    updated_at: chrono::Utc::now().timestamp_millis(),
                };
                self.repository.edit_workflow_memory(&item, true).await?;
                Value::Null
            }
            WorkflowCall::ResolveProject { text } => {
                if actor != ActorRef::LocalUser || text.len() > 16384 {
                    return Err(invalid("invalid project lookup"));
                }
                let Some(name) = super::intent::split_project(&text).0 else {
                    return Ok(Value::Null);
                };
                let selection = self.resolve_mention(&actor, name.clone(), owner).await?;
                if !text.contains("项目")
                    && text.contains('的')
                    && matches!(
                        selection,
                        ProjectResolution::Missing | ProjectResolution::Suggestions(_)
                    )
                {
                    return Ok(Value::Null);
                }
                json!({"mention":name,"project":project_selection(selection)})
            }
            WorkflowCall::Preview { text, project_id } => {
                let intent = parse_intent(&text).map_err(CoreError::InvalidArgument)?;
                let selection = if let Some(name) = intent.project_mention.clone() {
                    self.resolve_mention(&actor, name, owner).await?
                } else {
                    let projects = self.repository.bootstrap().await?.projects;
                    project_id
                        .filter(|id| {
                            projects.iter().any(|p| {
                                &p.project_id == id
                                    && p.display_name != agent_domain::SCRATCH_PROJECT_NAME
                            })
                        })
                        .map_or(ProjectResolution::Missing, ProjectResolution::Unique)
                };
                json!({"id":WorkflowId::new(),"intent":intent,"project":project_selection(selection)})
            }
            WorkflowCall::Candidates { project_id } => {
                let mut options = vec![];
                for executor in self.available_execution_candidates().await? {
                    if self
                        .repository
                        .executor_matches_project_target(&project_id, &executor)
                        .await?
                    {
                        options.push(executor);
                    }
                }
                json!(options)
            }
            WorkflowCall::Start { id, plan } => json!(self.start_workflow(&id, actor, plan).await?),
            WorkflowCall::Control {
                id,
                version,
                control,
            } => {
                if actor != ActorRef::LocalUser
                    && matches!(control, Control::Retry { .. } | Control::Continue)
                {
                    return Err(invalid("retry on desktop"));
                }
                json!(self.control_workflow(&id, version, control).await?)
            }
            WorkflowCall::List { project_id } => {
                let mut rows = self.workflows(false).await?;
                rows.retain(|w| w.plan.bot_id == bot_id);
                if let Some(project) = project_id {
                    rows.retain(|w| w.plan.project_id == project);
                }
                json!(rows)
            }
            WorkflowCall::Changes { after } => {
                let rows = self.repository.workflow_changes(after).await?;
                let cursor = rows.last().map_or(after, |row| row.0);
                json!({"cursor":cursor,"more":rows.len()==32,"rows":rows.into_iter().filter(|(_,w)|w.plan.bot_id==bot_id).map(|(_,w)|w).collect::<Vec<_>>()})
            }
            WorkflowCall::Get { id } => json!(self.workflow(&id).await?),
            WorkflowCall::AdoptGroup { id, version, head } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("desktop confirmation required"));
                }
                json!(self.adopt_group(&id, version, &head).await?)
            }
            WorkflowCall::UndoAdoption { id, version, head } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("desktop confirmation required"));
                }
                json!(self.undo_adoption(id, version, head).await?)
            }
            WorkflowCall::AdoptDelivery { id, version, head } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("desktop confirmation required"));
                }
                json!(self.adopt_delivery(&id, version, &head).await?)
            }
            WorkflowCall::Screenshot {
                id,
                head,
                round,
                tag,
            } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local evidence access required"));
                }
                let workflow = self.workflow(&id).await?;
                json!(super::delivery::evidence::read(&workflow, &head, round, &tag).await?)
            }
            WorkflowCall::ReviewCandidate {
                id,
                version,
                head,
                notes,
            } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("desktop confirmation required"));
                }
                json!(self.review_candidate(&id, version, head, notes).await?)
            }
            WorkflowCall::DeliveryDiff { id, head } => {
                if actor != ActorRef::LocalUser {
                    return Err(invalid("local delivery access required"));
                }
                json!(self.delivery_diff(&id, &head).await?)
            }
            WorkflowCall::Report {
                id,
                node_id,
                attempt,
            } => json!(self.workflow_report(&id, &node_id, attempt).await?),
        })
    }
}

fn project_selection(selection: ProjectResolution) -> Value {
    let (kind, ids) = match selection {
        ProjectResolution::Unique(id) => ("unique", vec![id]),
        ProjectResolution::Ambiguous(ids) => ("ambiguous", ids),
        ProjectResolution::Suggestions(ids) => ("suggestions", ids),
        ProjectResolution::Missing => ("missing", vec![]),
    };
    json!({"match":kind,"ids":ids})
}

// Compact multi-bot change feed for paired phones. Keep paths, credentials,
// prompt inputs, raw output, attachment bytes and installation IDs on the host.
fn monitor(w: &agent_protocol::workflow::Workflow) -> Value {
    use agent_protocol::workflow::Phase;
    let steps=w.plan.nodes.iter().map(|n|{
        let current=w.current(&n.id);
        let actual=current.and_then(|a|a.executor.as_ref()).unwrap_or(&n.executor);
        let state=match current.map(|a|&a.phase){
            None=>"waiting", Some(Phase::Running)=>"running", Some(Phase::Succeeded{..})=>"completed",
            Some(Phase::Failed{..}|Phase::Unknown{..})=>"needs_attention",Some(Phase::Cancelled)=>"cancelled",_=>"starting",
        };
        let previous=w.attempts.get(&n.id).and_then(|rows|rows.iter().rev().nth(1)).and_then(|a|a.executor.as_ref()).unwrap_or(&n.executor);
        json!({"id":n.id,"kind":n.kind,"state":state,"provider":actual.provider_id,
          "from":(previous!=actual).then_some(&previous.provider_id),"after":n.after,
          "attempt":current.map_or(0,|a|a.number),"recovered":current.is_some_and(|a|a.resume_tree.is_some())})
    }).collect::<Vec<_>>();
    let checks=w.delivery.iter().flat_map(|d|d.checks.iter().rev().take(12)).map(|v|
        json!({"round":v.round,"check":v.check,"head":v.head,"passed":v.exit==Some(0),"screenshots":v.screenshots.len(),"at":v.at})).collect::<Vec<_>>();
    let feedback = w
        .delivery
        .as_ref()
        .and_then(|d| d.feedback.last())
        .map(|s| super::bot::clip(s, 180));
    json!({"id":w.id,"version":w.version,"botId":w.plan.bot_id,"goal":super::bot::clip(&w.plan.goal,200),"status":w.status,
        "projectId":w.plan.project_id,"updatedAt":w.updated_at,"steps":steps,"checks":checks,"round":w.delivery.as_ref().map_or(0,|d|d.round),"feedback":feedback})
}
