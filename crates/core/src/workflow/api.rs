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
    Planners {},
    Propose {
        text: String,
        executor: agent_domain::ExecutorRef,
        model: Option<String>,
        allow_write: bool,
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
    ) -> Result<ProjectResolution, CoreError> {
        let mut projects = self.repository.bootstrap().await?.projects;
        projects.retain(|p| p.display_name != agent_domain::SCRATCH_PROJECT_NAME);
        let mut aliases = self.repository.workflow_aliases().await?;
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
        if actor == ActorRef::SystemRecovery {
            return Err(invalid("workflow requires an authenticated user"));
        }
        Ok(match call {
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
                let mut status = super::coordinator::github::fetch(&pr, &receipt.head)
                    .await
                    .ok_or_else(|| invalid("PR unavailable"))?;
                status.details = self.redactor.redact(&status.details).text;
                json!(status)
            }
            WorkflowCall::PublicationTarget { id, version, head } => {
                if actor != ActorRef::LocalUser
                    || self.bot_profile().await?.1.autonomy != super::Autonomy::Deliver
                {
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
            } => {
                if actor != ActorRef::LocalUser
                    || self.bot_profile().await?.1.autonomy != super::Autonomy::Deliver
                {
                    return Err(invalid("local action required"));
                }
                let receipt = self
                    .export_revision(&id, version, &head, &origin, open_pr)
                    .await?;
                let branch = receipt.branch.clone();
                self.record_workflow(&id, version, super::Change::Published { receipt }, None)
                    .await?;
                json!(branch)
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
                self.bot_call(request).await?
            }
            WorkflowCall::Memories { project_id } => json!(
                self.repository
                    .workflow_memories(project_id.as_ref())
                    .await?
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
            WorkflowCall::Planners {} => {
                let mut candidates = vec![];
                for executor in self.available_execution_candidates().await? {
                    if let Ok(admission) = self.admit_execution(&executor).await
                        && admission.execution().driver.supports_tool_free_session()
                    {
                        candidates.push(executor);
                    }
                }
                json!(candidates)
            }
            WorkflowCall::Propose {
                text,
                executor,
                model,
                allow_write,
            } => {
                let intent = self
                    .propose_intent(executor, model.as_deref(), &text, allow_write)
                    .await?;
                // A model can point to a literal span of the current input,
                // never supply an ID or path outside the local registry.
                let mut intent = intent;
                let mention = super::intent::split_project(&text)
                    .0
                    .or(intent.project_mention.take());
                let selection = match mention.as_ref() {
                    Some(name) => self.resolve_mention(&actor, name.clone()).await?,
                    None => ProjectResolution::Missing,
                };
                intent.project_mention = mention;
                json!({"id":WorkflowId::new(),"intent":intent,"project":project_selection(selection)})
            }
            WorkflowCall::ResolveProject { text } => {
                if actor != ActorRef::LocalUser || text.len() > 16384 {
                    return Err(invalid("invalid project lookup"));
                }
                let Some(name) = super::intent::split_project(&text).0 else {
                    return Ok(Value::Null);
                };
                let selection = self.resolve_mention(&actor, name.clone()).await?;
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
                    self.resolve_mention(&actor, name).await?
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
            } => json!(self.control_workflow(&id, version, control).await?),
            WorkflowCall::List { project_id } => {
                let mut rows = self.workflows(false).await?;
                if let Some(project) = project_id {
                    rows.retain(|w| w.plan.project_id == project);
                }
                json!(rows)
            }
            WorkflowCall::Changes { after } => {
                let rows = self.repository.workflow_changes(after).await?;
                let cursor = rows.last().map_or(after, |row| row.0);
                json!({"cursor":cursor,"more":rows.len()==32,"rows":rows.into_iter().map(|(_,w)|w).collect::<Vec<_>>()})
            }
            WorkflowCall::Get { id } => json!(self.workflow(&id).await?),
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
