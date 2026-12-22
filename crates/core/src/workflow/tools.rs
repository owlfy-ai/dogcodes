//! Only MCP server proposals can enter the Core action loop. Chat text is inert.
use super::{
    BotProfile,
    bot::clip,
    directory::AgentEntry,
    intent::{Intent, IntentNode},
    mcp::Outcome,
    project::BotProject,
};
use crate::{Core, CoreError};
use agent_protocol::workflow::{Control, Phase, Status, Workflow};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(
    tag = "tool",
    content = "arguments",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Tool {
    ListComputers {},
    ComputerAgents {
        destination: String,
    },
    ProposeRemoteTask {
        destination: String,
        agent: String,
        prompt: String,
    },
    MemorySearch {
        query: String,
        project_key: Option<String>,
    },
    MemorySave {
        text: String,
        project_key: Option<String>,
        #[serde(default)]
        durable: bool,
    },
    MemoryUpdate {
        index: usize,
        text: String,
        #[serde(default)]
        durable: bool,
    },
    MemoryForget {
        index: usize,
    },
    MemoryRelate {
        project_key: String,
        name: String,
    },
    InspectProject {
        project_key: String,
        #[serde(default)]
        paths: Vec<String>,
        query: Option<String>,
    },
    RememberDirectory {
        project_key: String,
        name: String,
    },
    ListModels {
        agents: Vec<String>,
    },
    ListWorkflows {
        project_key: String,
    },
    ReadReport {
        workflow: String,
        node_id: String,
        #[serde(default)]
        offset: usize,
    },
    ControlWorkflow {
        workflow: String,
        control: Control,
    },
    WorkerFollowUp {
        workflow: String,
        node_id: String,
        text: String,
    },
    InstructStep {
        workflow: String,
        node_id: String,
        text: String,
    },
    Dispatch {
        project_key: String,
        goal: String,
        nodes: Vec<IntentNode>,
        schedule: Option<agent_protocol::workflow::Schedule>,
        #[serde(default)]
        delivery: Option<DeliveryRequest>,
    },
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(super) struct DeliveryRequest {
    pub candidates: bool,
    pub max_reworks: u16,
    pub autonomous: bool,
    pub criteria: Vec<agent_protocol::workflow::Criterion>,
    pub delay_minutes: u16,
    pub patrol_minutes: u16,
    pub patrol_count: u16,
    pub watch_pr: Option<agent_protocol::workflow::PrTarget>,
    pub companions: Vec<PartnerRequest>,
    pub max_turns: Option<u16>,
    pub max_minutes: Option<u16>,
    pub stall_minutes: Option<u16>,
    pub max_starts: Option<u16>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PartnerRequest {
    project_key: String,
    goal: String,
    nodes: Vec<IntentNode>,
    criteria: Vec<agent_protocol::workflow::Criterion>,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum PlanFault {
    DeliverySchema,
    InvalidGraph,
    UnsupportedTool,
}

impl PlanFault {
    fn request_correction(self, previous: &mut Option<Self>, prompt: &mut Value) -> bool {
        if previous.is_some() {
            return false;
        }
        let hint = match self {
            Self::DeliverySchema => {
                "Correct delivery using observable criteria. Candidate versions cannot use autonomous delivery."
            }
            Self::InvalidGraph => {
                "Fix dependencies. All implementations precede tests, then independent review. Join branches at the final result."
            }
            Self::UnsupportedTool => return false,
        };
        *previous = Some(self);
        prompt["planCorrection"] = json!({"reason":self,"hint":hint});
        true
    }
    fn error(self) -> Value {
        json!({"error":"invalid_dispatch","reason":self})
    }
}

pub(super) struct Turn<'a> {
    pub paired: bool,
    pub request: &'a agent_domain::CommandId,
    pub scope: Option<&'a agent_domain::ProjectId>,
    pub notes: Vec<agent_protocol::workflow::MemoryEntry>,
    pub previous_folder: Option<&'a std::path::Path>,
    pub projects: &'a [BotProject],
    pub agents: Vec<AgentEntry>,
    pub selected: Option<&'a Workflow>,
    pub user: &'a str,
    pub attachments: Vec<agent_domain::PromptAttachment>,
    pub prompt: Value,
    pub system: String,
}

impl<'a> Turn<'a> {
    fn memory_only(&self, results: &[Value]) -> bool {
        !self.paired && results.iter().all(|r| r["call"]["tool"] == "memory_search")
    }
    fn can_learn(&self, results: &[Value]) -> bool {
        self.prompt["canLearn"] == true && self.memory_only(results)
    }
    fn memory_scope(&self, key: Option<&str>) -> Result<Option<&'a agent_domain::ProjectId>, ()> {
        match key {
            None => Ok(self.scope),
            Some("global") => Ok(None),
            Some(k) => self
                .projects
                .iter()
                .find(|p| p.key == k && !p.temporary && self.scope.is_none_or(|s| s == &p.id))
                .map(|p| Some(&p.id))
                .ok_or(()),
        }
    }
    fn index_notes(&mut self, rows: Vec<agent_protocol::workflow::MemoryEntry>) -> Value {
        let mut out = vec![];
        for n in rows {
            let index = self
                .notes
                .iter()
                .position(|v| v.id == n.id && v.version == n.version)
                .unwrap_or_else(|| {
                    self.notes.push(n);
                    self.notes.len() - 1
                });
            out.extend(super::memory::indexed_context(
                &self.notes[index..=index],
                index,
            ));
        }
        json!(out)
    }
}

fn lookup<'a>(
    key: &str,
    selected: Option<&'a Workflow>,
    recent: &'a [Workflow],
) -> Option<&'a Workflow> {
    if key == "selected" {
        return selected;
    }
    recent
        .iter()
        .enumerate()
        .find(|(i, _)| key == format!("w{}", i + 1))
        .map(|(_, w)| w)
}

pub(super) fn summary(w: &Workflow, key: &str) -> Value {
    let nodes = w
        .plan
        .nodes
        .iter()
        .map(|node| {
            let state = w
                .current(&node.id)
                .map(|a| json!(a.phase)["state"].clone())
                .unwrap_or(json!("pending"));
            json!({"id":node.id,"kind":node.kind,"provider":node.executor.provider_id,
            "instruction":clip(&node.instruction,320),"devices":node.devices,"state":state})
        })
        .collect::<Vec<_>>();
    let delivery=w.delivery.as_ref().map(|d|json!({"round":d.round,"issue":d.issue,"checking":d.checking,"ready":d.ready,"adopted":d.adopted.is_some(),
        "checks":d.checks.iter().filter(|v|v.round==d.round).map(|v|json!({"check":v.check,"exit":v.exit})).collect::<Vec<_>>()}));
    let coordination=w.desk.as_ref().map(|d|json!({"turns":d.turns,"deadline":d.deadline,"startAt":d.start_at,
        "waiting":d.attention,"signal":d.pending.as_ref().map(|p|&p.signal),"latest":d.history.last().map(|r|&r.decision.summary),
        "pr":d.observation.as_ref().map(|o|&o.state),"verifiedProjects":d.imports.len()}));
    json!({"key":key,"coordination":coordination,"goal":clip(&w.plan.goal,500),"status":w.status,"nodes":nodes,"delivery":delivery})
}

#[derive(Default)]
struct Reads<'a> {
    computers: crate::paired_computers::Choices,
    recent: Vec<Workflow>,
    results: Vec<Value>,
    trace: Vec<Value>,
    read_project: Option<&'a agent_domain::ProjectId>,
    inspected: std::collections::BTreeMap<String, String>,
    directories: std::collections::BTreeSet<String>,
    recalled: Vec<Value>,
    failed: Option<Value>,
}

pub(super) struct QueryContext<'q, 'a> {
    profile: &'q BotProfile,
    pub(super) turn: &'q mut Turn<'a>,
    reads: &'q mut Reads<'a>,
    max_reads: usize,
}

impl QueryContext<'_, '_> {
    // Match the replay exclusions in bot::conversation. A warm session
    // must never smuggle project-scoped reads into a later global chat.
    pub(super) fn can_retain(&self) -> bool {
        self.turn.attachments.is_empty()
            && self.reads.failed.is_none()
            && self.reads.directories.is_empty()
            && self.reads.recalled.is_empty()
            && self
                .reads
                .read_project
                .is_none_or(|p| Some(p) == self.turn.scope)
    }
}

impl Core {
    pub(super) async fn query_bot(
        &self,
        ctx: &mut QueryContext<'_, '_>,
        tool: Tool,
        call: Value,
    ) -> Result<Value, CoreError> {
        let turn = &mut *ctx.turn;
        let reads = &mut *ctx.reads;
        let profile = ctx.profile;
        let changed = || json!({"error":"workflow_changed"});
        let failure = 'query: {
            if reads.failed.is_some()
                || reads.results.len() >= ctx.max_reads
                || reads.results.iter().any(|v| v["call"] == call)
            {
                break 'query json!({"error":"tool_limit"});
            }
            reads.trace.push(call["tool"].clone());
            let result = match tool {
                Tool::ListComputers {} | Tool::ComputerAgents { .. } => {
                    if turn.paired || turn.scope.is_some() || turn.selected.is_some() {
                        break 'query json!({"error":"project_required"});
                    }
                    let Some(directory) = self.computers() else {
                        break 'query json!({"error":"computer_unavailable"});
                    };
                    match tool {
                        Tool::ListComputers {} => reads.computers.list(directory.as_ref()).await,
                        Tool::ComputerAgents { destination } => {
                            reads
                                .computers
                                .agents(directory.as_ref(), destination)
                                .await
                        }
                        _ => unreachable!(),
                    }
                }
                Tool::MemorySearch { query, project_key } => {
                    if !profile.recall || query.trim().is_empty() || query.len() > 256 {
                        break 'query json!({"error":"not_saved"});
                    }
                    let Ok(scope) = turn.memory_scope(project_key.as_deref()) else {
                        break 'query json!({"error":"scope_conflict"});
                    };
                    if let Some(p) = scope {
                        if reads.read_project.is_some_and(|id| id != p) {
                            break 'query json!({"error":"scope_conflict"});
                        }
                        reads.read_project = Some(p);
                    }
                    let rows = self.repository.workflow_memories(scope).await?;
                    let selected = self.recall_notes(profile, &query, &rows, scope).await?;
                    reads.recalled.extend(super::memory::references(&selected));
                    turn.index_notes(selected)
                }
                Tool::InspectProject {
                    project_key,
                    paths,
                    query,
                } => {
                    let Some(p) = turn.projects.iter().find(|p| p.key == project_key) else {
                        break 'query json!({"error":"project_required"});
                    };
                    let folder = p.temporary || p.supplied.is_some();
                    if folder {
                        reads.directories.insert(p.key.clone());
                    } else {
                        if reads.read_project.is_some_and(|id| id != &p.id)
                            || turn.projects.iter().any(|q| q.selected && q.id != p.id)
                        {
                            break 'query json!({"error":"scope_conflict"});
                        }
                        reads.read_project = Some(&p.id);
                    }
                    match self
                        .inspect_project(
                            p,
                            &paths,
                            reads.inspected.get(&p.key).map(String::as_str),
                            query.as_deref(),
                        )
                        .await
                    {
                        Ok(mut data) => {
                            if !folder
                                && profile.recall
                                && !p.selected
                                && !reads.inspected.contains_key(&p.key)
                            {
                                let notes = self.repository.workflow_memories(Some(&p.id)).await?;
                                let local: Vec<_> = notes
                                    .into_iter()
                                    .filter(|n| n.project_id.as_ref() == Some(&p.id))
                                    .collect();
                                let chosen = self
                                    .recall_notes(profile, turn.user, &local, Some(&p.id))
                                    .await?;
                                reads.recalled.extend(super::memory::references(&chosen));
                                data["projectNotes"] = turn.index_notes(chosen);
                            }
                            if !folder && profile.recall && profile.learn {
                                let mut verified = vec![];
                                let mut flows = self.workflows(false).await?;
                                flows.retain(|w| w.plan.bot_id == profile.bot_id);
                                flows.sort_by_key(|w| std::cmp::Reverse(w.updated_at));
                                for w in flows.iter().filter(|w| {
                                    w.plan.project_id == p.id
                                        && w.plan.project_version == p.version
                                        && w.status == Status::Completed
                                        && w.plan.supervision.as_ref().is_some_and(|s| s.recall)
                                }) {
                                    let Some(d) = w.delivery.as_ref().filter(|d| {
                                        d.ready
                                            && w.desk
                                                .as_ref()
                                                .and_then(|desk| desk.approved.as_ref())
                                                == Some(&d.head)
                                    }) else {
                                        continue;
                                    };
                                    verified.push(json!({"source":w.id,"at":w.updated_at,"head":d.head,"sameRevision":data["head"]==d.head,"passed":d.checks.iter().filter(|v|v.round==d.round && v.head==d.head && v.exit==Some(0)).map(|v|&v.check).collect::<Vec<_>>()}));
                                    if verified.len() == 4 {
                                        break;
                                    }
                                }
                                data["verifiedHistory"] = json!(verified);
                            }
                            if let Some(head) = data["head"].as_str() {
                                reads.inspected.insert(p.key.clone(), head.to_owned());
                            }
                            data
                        }
                        Err(error) => json!({"error":error}),
                    }
                }
                Tool::ListModels { agents } => {
                    if agents.is_empty()
                        || agents.len() > 16
                        || agents
                            .iter()
                            .any(|key| !turn.agents.iter().any(|a| a.key == *key))
                    {
                        break 'query json!({"error":"invalid_dispatch"});
                    }
                    let mut models = json!({});
                    for agent in turn
                        .agents
                        .iter_mut()
                        .filter(|entry| agents.contains(&entry.key))
                    {
                        if agent.catalog.is_none() {
                            agent.catalog = self.bot_models(agent).await;
                        }
                        models[&agent.key] = match &agent.catalog {
                            None => json!({"error":"catalog_unavailable"}),
                            Some(c) => json!(c.models.iter().enumerate().map(|(i,m)|
                                json!({"key":format!("m{}",i+1),"name":m.label,"id":m.id,"default":Some(&m.id)==c.default_model.as_ref()})
                            ).collect::<Vec<_>>()),
                        };
                    }
                    models
                }
                Tool::ListWorkflows { project_key } => {
                    let Some(p) = turn.projects.iter().find(|p| p.key == project_key) else {
                        break 'query json!({"error":"project_required"});
                    };
                    if p.temporary
                        || reads.read_project.is_some_and(|id| id != &p.id)
                        || turn
                            .projects
                            .iter()
                            .any(|project| project.selected && project.id != p.id)
                    {
                        break 'query json!({"error":"scope_conflict"});
                    }
                    reads.read_project = Some(&p.id);
                    let mut workflows = self.workflows(false).await?;
                    workflows.retain(|w| w.plan.bot_id == profile.bot_id);
                    workflows.retain(|w| w.plan.project_id == p.id);
                    workflows.sort_by_key(|w| std::cmp::Reverse(w.updated_at));
                    let mut rows = vec![];
                    for w in workflows.into_iter().take(10) {
                        let key = format!("w{}", reads.recent.len() + 1);
                        rows.push(summary(&w, &key));
                        reads.recent.push(w);
                    }
                    json!(rows)
                }
                Tool::ReadReport {
                    workflow,
                    node_id,
                    offset,
                } => {
                    let Some(w) = lookup(&workflow, turn.selected, &reads.recent) else {
                        break 'query changed();
                    };
                    let Some(a) = w
                        .current(&node_id)
                        .filter(|a| matches!(a.phase, Phase::Succeeded { .. }))
                    else {
                        break 'query changed();
                    };
                    if self.workflow(&w.id).await?.version != w.version {
                        break 'query changed();
                    }
                    reads.read_project = turn
                        .projects
                        .iter()
                        .find(|p| p.id == w.plan.project_id)
                        .map(|p| &p.id);
                    let report = self.workflow_report(&w.id, &node_id, a.number).await?;
                    let safe = self.redactor.redact(&report).text;
                    let mut chars = safe.chars().skip(offset);
                    let chunk: String = chars.by_ref().take(6000).collect();
                    json!({"text":chunk,"more":chars.next().is_some()})
                }
                _ => return Err(super::invalid("not a query")),
            };
            let encoded = result.to_string();
            if self.redactor.redact(&encoded).finding_count() > 0 {
                break 'query json!({"error":"unavailable"});
            }
            if encoded.len() > 128 * 1024
                || encoded.len()
                    + reads
                        .results
                        .iter()
                        .map(|r| r.to_string().len())
                        .sum::<usize>()
                    > 512 * 1024
            {
                break 'query json!({"error":"tool_limit"});
            }
            reads.results.push(json!({"call":call,"result":result}));
            return Ok(result);
        };
        reads.failed.get_or_insert(failure.clone());
        Ok(failure)
    }
}

impl Core {
    pub(super) async fn run_bot_tools(
        &self,
        profile: &BotProfile,
        mut turn: Turn<'_>,
    ) -> Result<Value, CoreError> {
        let max_reads = if turn
            .projects
            .iter()
            .any(|p| p.temporary || p.supplied.is_some())
        {
            10
        } else {
            6
        };
        let mut reads = Reads::default();
        let mut saved = None;
        let Ok(mut runtime) = super::runtime::OrchestratorRuntime::resolve(self, profile).await
        else {
            return Ok(json!({"error":"runtime_unavailable"}));
        };
        runtime.images = turn
            .attachments
            .iter()
            .filter(|item| driver_api::attachments::is_image(item))
            .cloned()
            .collect();
        let primary = runtime.executor.clone();
        let mut draft = super::mcp::Draft::resume(self, profile.bot_id.as_deref(), &turn).await;
        let mut corrected = None;
        let mut answer = loop {
            draft.expose(&mut turn.prompt);
            turn.prompt["toolResults"] = json!(reads.results);
            let prompt = turn.prompt.clone();
            let prior = reads.results.len();
            if prompt.to_string().len() > 512 * 1024 {
                break json!({"error":"tool_limit"});
            }
            let reply = match draft
                .invoke(
                    self,
                    &mut runtime,
                    &prompt,
                    turn.system.clone(),
                    Some((profile.bot_id.as_deref(), turn.request)),
                    Some(QueryContext {
                        profile,
                        turn: &mut turn,
                        reads: &mut reads,
                        max_reads,
                    }),
                )
                .await
            {
                Ok(reply) => reply,
                Err(CoreError::Driver(driver_api::DriverError::QuotaExhausted { .. })) => {
                    break json!({"error":"quota_exhausted"});
                }
                Err(_) => break json!({"error":"unavailable"}),
            };
            if let Some(error) = reads.failed.take() {
                break error;
            }
            let (tool, call) = match reply {
                // Some agents close a turn immediately after a tool result.
                Outcome::Chat(text) if text.trim().is_empty() && reads.results.len() > prior => {
                    continue;
                }
                Outcome::Chat(text) => {
                    if text.trim().is_empty() || corrected.is_some() {
                        break json!({"error":"response_format"});
                    }
                    break json!({"text":self.redactor.redact(text.trim()).text});
                }
                Outcome::Action(tool, call) => (*tool, call),
                Outcome::Unavailable => break json!({"error":"mcp_unavailable"}),
                Outcome::Invalid => break json!({"error":"invalid_dispatch"}),
                Outcome::Decision(_) => {
                    return Err(super::invalid("unexpected coordinator decision"));
                }
            };
            if turn
                .prompt
                .as_object_mut()
                .and_then(|p| p.remove("planCorrection"))
                .is_some()
                && !matches!(tool, Tool::Dispatch { .. })
            {
                break PlanFault::UnsupportedTool.error();
            }
            if reads
                .results
                .iter()
                .any(|item: &Value| item["call"] == call)
            {
                break json!({"error":"tool_limit"});
            }
            reads.trace.push(call["tool"].clone());
            let changed = || json!({"error":"workflow_changed"});
            if profile.autonomy == super::Autonomy::Suggest
                && matches!(
                    tool,
                    Tool::Dispatch { .. }
                        | Tool::ControlWorkflow { .. }
                        | Tool::InstructStep { .. }
                        | Tool::WorkerFollowUp { .. }
                )
            {
                break json!({"text":"当前仅提供建议，未派发任务。 / Suggestions only. No tasks started."});
            }
            let result = match tool {
                Tool::ProposeRemoteTask {
                    destination,
                    agent,
                    prompt,
                } => {
                    if turn.paired
                        || turn.scope.is_some()
                        || turn.selected.is_some()
                        || profile.autonomy == super::Autonomy::Suggest
                        || self.redactor.redact(&prompt).finding_count() > 0
                    {
                        break json!({"error":"invalid_dispatch"});
                    }
                    break reads
                        .computers
                        .proposal(destination, agent, prompt)
                        .unwrap_or_else(|| json!({"error":"computer_unavailable"}));
                }
                Tool::Dispatch {
                    project_key,
                    goal,
                    nodes,
                    schedule,
                    mut delivery,
                } => {
                    let Some(project) = turn.projects.iter().find(|p| p.key == project_key) else {
                        break json!({"error":"project_required"});
                    };
                    if reads.read_project.is_some_and(|id| id != &project.id)
                        || !reads.directories.is_empty()
                            && (reads.directories.len() != 1
                                || !reads.directories.contains(&project.key))
                        || project.supplied.is_none()
                            && turn.projects.iter().any(|p| p.supplied.is_some())
                        || project.temporary && schedule.is_some()
                    {
                        break json!({"error":"project_required"});
                    }
                    let intent = Intent {
                        project_mention: None,
                        goal,
                        nodes,
                    };
                    if profile.autonomy == super::Autonomy::Collaborate
                        && let Some(d) = delivery.as_mut()
                    {
                        d.max_reworks = 0;
                        d.patrol_count = 0;
                        d.patrol_minutes = 0;
                        d.delay_minutes = 0;
                        d.watch_pr = None;
                    }
                    let partners = delivery
                        .as_mut()
                        .map(|d| std::mem::take(&mut d.companions))
                        .unwrap_or_default();
                    let mut supervision = delivery
                        .as_ref()
                        .filter(|d| {
                            !d.candidates
                                && (d.autonomous
                                    || d.max_reworks > 0
                                    || !partners.is_empty()
                                    || d.delay_minutes > 0
                                    || d.watch_pr.is_some()
                                    || !d.criteria.is_empty())
                        })
                        .map(|d| agent_protocol::workflow::Supervision {
                            backup_executor: None,
                            takeover_executors: vec![],
                            executor: primary.clone(),
                            model: profile.model.clone(),
                            thinking: profile.thinking.clone(),
                            recall: profile.recall,
                            criteria: d.criteria.clone(),
                            max_turns: d.max_turns.unwrap_or(24),
                            max_minutes: d.max_minutes.unwrap_or(240),
                            stall_minutes: d.stall_minutes.unwrap_or(10),
                            max_starts: d.max_starts.unwrap_or(32),
                            delay_minutes: d.delay_minutes,
                            patrol_minutes: d.patrol_minutes,
                            patrol_count: d.patrol_count,
                            watch_pr: d.watch_pr.clone(),
                            companions: vec![],
                            parent: None,
                        });
                    if delivery.as_ref().is_some_and(|d| {
                        (d.candidates
                            && (d.autonomous
                                || d.delay_minutes > 0
                                || d.watch_pr.is_some()
                                || !d.criteria.is_empty()))
                            || d.autonomous && d.criteria.is_empty()
                    }) {
                        let fault = PlanFault::DeliverySchema;
                        if fault.request_correction(&mut corrected, &mut turn.prompt) {
                            reads.trace.pop();
                            continue;
                        }
                        break fault.error();
                    }
                    if let Some(policy) = &mut supervision {
                        policy.takeover_executors =
                            self.takeover_pool(&primary, &profile.takeover).await;
                    }
                    if !partners.is_empty() {
                        let Some(s) = supervision.as_mut() else {
                            break json!({"error":"invalid_dispatch"});
                        };
                        if partners.len() > 3
                            || project.temporary
                            || reads.read_project.is_some()
                            || s.criteria.is_empty()
                        {
                            break json!({"error":"invalid_dispatch"});
                        }
                        for partner in partners {
                            let Some(target) =
                                turn.projects.iter().find(|p| p.key == partner.project_key)
                            else {
                                return Ok(json!({"error":"project_required"}));
                            };
                            if target.temporary {
                                return Ok(json!({"error":"project_required"}));
                            }
                            let child = Intent {
                                project_mention: None,
                                goal: partner.goal,
                                nodes: partner.nodes,
                            };
                            let Ok(child) = super::planner::validate(child, turn.user, true) else {
                                return Ok(json!({"error":"invalid_dispatch"}));
                            };
                            let request = DeliveryRequest {
                                max_reworks: delivery.as_ref().map_or(0, |d| d.max_reworks),
                                criteria: partner.criteria.clone(),
                                ..Default::default()
                            };
                            let mut plan = match self
                                .bind_dispatch(
                                    &child,
                                    target,
                                    &turn.agents,
                                    Some(request),
                                    profile,
                                    false,
                                )
                                .await
                            {
                                Ok(p) => p,
                                Err(e) => return Ok(e),
                            };
                            plan.supervision =
                                Some(Box::new(agent_protocol::workflow::Supervision {
                                    criteria: partner.criteria,
                                    watch_pr: None,
                                    delay_minutes: 0,
                                    patrol_minutes: 0,
                                    patrol_count: 0,
                                    companions: vec![],
                                    ..s.clone()
                                }));
                            s.companions.push(agent_protocol::workflow::Companion {
                                id: agent_domain::WorkflowId::new(),
                                plan,
                            });
                        }
                    }
                    if project.temporary
                        && let Some(head) = reads.inspected.get(&project.key)
                        && self
                            .inspect_project(project, &[], Some(head), None)
                            .await
                            .is_err()
                    {
                        break json!({"error":"project_changed"});
                    }
                    let result = self
                        .dispatch_bot_work(
                            turn.user,
                            project,
                            &turn.agents,
                            intent,
                            (delivery, supervision, profile, schedule, &turn.attachments),
                            turn.paired
                                || draft.rejected
                                || corrected.is_some()
                                || turn.prompt["unavailablePaths"]
                                    .as_array()
                                    .is_some_and(|paths| !paths.is_empty())
                                || reads.read_project.is_some()
                                || !reads.directories.is_empty()
                                || project.supplied.is_some()
                                || profile.autonomy == super::Autonomy::Collaborate,
                        )
                        .await;
                    if let (Some(before), Some(after)) = (
                        reads
                            .inspected
                            .get(&project.key)
                            .filter(|_| !project.temporary)
                            .map(String::as_str),
                        result
                            .pointer("/dispatch/plan/delivery/base")
                            .and_then(Value::as_str),
                    ) && before != after
                    {
                        break json!({"error":"project_changed"});
                    }
                    if result["error"] == "invalid_dispatch" {
                        let fault = PlanFault::InvalidGraph;
                        if fault.request_correction(&mut corrected, &mut turn.prompt) {
                            reads.trace.pop();
                            continue;
                        }
                        break fault.error();
                    }
                    break result;
                }
                Tool::ControlWorkflow { workflow, control } => {
                    let Some(w) = lookup(&workflow, turn.selected, &reads.recent) else {
                        break changed();
                    };
                    if w.finished()
                        || w.status == Status::Cancelling
                        || self.workflow(&w.id).await?.version != w.version
                        || !match &control {
                            Control::Pause => w.status == Status::Active,
                            Control::Resume => w.status == Status::Paused,
                            Control::Cancel => true,
                            Control::Retry { node_id } => w.current(node_id).is_some_and(|a| {
                                matches!(a.phase, Phase::Unknown { .. } | Phase::Failed { .. })
                                    && a.number.saturating_sub(w.attempt_offset(node_id))
                                        < w.plan.max_attempts
                            }),
                        }
                    {
                        break changed();
                    }
                    break json!({"decision":{"id":w.id,"version":w.version,"control":control}});
                }
                Tool::WorkerFollowUp {
                    workflow,
                    node_id,
                    text,
                }
                | Tool::InstructStep {
                    workflow,
                    node_id,
                    text,
                } => {
                    let Some(w) = lookup(&workflow, turn.selected, &reads.recent) else {
                        break changed();
                    };
                    if w.status == Status::Completed && call["tool"] == "worker_follow_up" {
                        self.check_bot_text(&text)?;
                        if w.plan.bot_id != profile.bot_id
                            || turn.paired
                            || !reads.directories.is_empty()
                            || reads
                                .read_project
                                .is_some_and(|id| id != &w.plan.project_id)
                            || turn.projects.iter().any(|p| {
                                p.supplied.is_some() || (p.selected && p.id != w.plan.project_id)
                            })
                            || self.workflow(&w.id).await?.version != w.version
                        {
                            break changed();
                        }
                        let Some(project) = turn.projects.iter().find(|p| {
                            p.id == w.plan.project_id
                                && p.version == w.plan.project_version
                                && !p.temporary
                        }) else {
                            break changed();
                        };
                        let Some(node) = w.plan.nodes.iter().find(|n| n.id == node_id) else {
                            break changed();
                        };
                        let Some(attempt) = w
                            .current(&node_id)
                            .filter(|a| matches!(a.phase, Phase::Succeeded { .. }))
                        else {
                            break changed();
                        };
                        let executor = attempt.executor.as_ref().unwrap_or(&node.executor);
                        let Some(agent) = turn.agents.iter_mut().find(|a| &a.executor == executor)
                        else {
                            break json!({"error":"agent_required"});
                        };
                        let model = if let Some(id) = &node.model {
                            if agent.catalog.is_none() {
                                agent.catalog = self.bot_models(agent).await;
                            }
                            let Some(i) = agent
                                .catalog
                                .as_ref()
                                .and_then(|c| c.models.iter().position(|m| &m.id == id))
                            else {
                                break json!({"error":"agent_required"});
                            };
                            Some(format!("m{}", i + 1))
                        } else {
                            None
                        };
                        let intent = Intent {
                            project_mention: None,
                            goal: text.clone(),
                            nodes: vec![IntentNode {
                                id: "followup".into(),
                                kind: agent_protocol::workflow::NodeKind::Research,
                                agent: agent.key.clone(),
                                model,
                                instruction: text,
                                devices: Default::default(),
                                inputs: vec![],
                            }],
                        };
                        let mut plan = match self
                            .bind_dispatch(&intent, project, &turn.agents, None, profile, false)
                            .await
                        {
                            Ok(p) => p,
                            Err(e) => break e,
                        };
                        plan.parent_task_id = Some(attempt.task_id.clone());
                        plan.attachments = turn.attachments.clone();
                        break json!({"dispatch":{"id":agent_domain::WorkflowId::new(),"plan":plan}});
                    }
                    if w.finished()
                        || w.status == Status::Cancelling
                        || !w.plan.nodes.iter().any(|n| n.id == node_id)
                        || w.current(&node_id)
                            .is_some_and(|a| !matches!(a.phase, Phase::Running))
                        || self.workflow(&w.id).await?.version != w.version
                    {
                        break changed();
                    }
                    self.check_bot_text(&text)?;
                    break json!({"decision":{"id":w.id,"version":w.version,"control":{
                        "action":"instruct","nodeId":node_id,"text":text,"requestId":agent_domain::CommandId::new()}}});
                }
                _ if reads.results.len() >= max_reads => break json!({"error":"tool_limit"}),
                Tool::MemoryRelate { project_key, name } => {
                    let Ok(Some(project)) = turn.memory_scope(Some(&project_key)) else {
                        break json!({"error":"scope_conflict"});
                    };
                    if !turn.can_learn(&reads.results)
                        || name.trim().is_empty()
                        || name.len() > 128
                        || name.contains(['/', '\\'])
                        || !turn.user.contains(&name)
                    {
                        break json!({"error":"not_saved"});
                    }
                    break json!({"memoryChange":{"action":"alias","projectId":project,"text":name}});
                }
                Tool::MemoryForget { index } => {
                    let Some(note) = turn.notes.get(index).filter(|_| {
                        turn.prompt["canForget"] == true && turn.memory_only(&reads.results)
                    }) else {
                        break json!({"error":"not_saved"});
                    };
                    break json!({"memoryChange":{"action":"forget","id":note.id,"projectId":note.project_id,"version":note.version}});
                }
                Tool::MemorySave { .. } | Tool::MemoryUpdate { .. } => {
                    if !turn.can_learn(&reads.results) || saved.is_some() {
                        break json!({"error":"not_saved"});
                    }
                    let (scope, previous, text, durable) = match tool {
                        Tool::MemorySave {
                            text,
                            project_key,
                            durable,
                        } => {
                            let Ok(scope) = turn.memory_scope(project_key.as_deref()) else {
                                break json!({"error":"scope_conflict"});
                            };
                            (scope, None, text, durable)
                        }
                        Tool::MemoryUpdate {
                            index,
                            text,
                            durable,
                        } => {
                            let Some(note) = turn.notes.get(index) else {
                                break json!({"error":"not_saved"});
                            };
                            (note.project_id.as_ref(), Some(note), text, durable)
                        }
                        _ => unreachable!(),
                    };
                    let text = text.trim();
                    if text.is_empty()
                        || !turn.user.contains(text)
                        || !super::bot::eligible_fact(text)
                        || text.chars().any(char::is_control)
                    {
                        break json!({"error":"not_saved"});
                    }
                    if let Some(n) = previous
                        && !n.meta.as_ref().is_some_and(|m| {
                            m.source == agent_protocol::workflow::MemorySource::Inferred
                        })
                    {
                        break json!({"memoryChange":{"action":"update","id":n.id,"projectId":scope,"version":n.version,"text":text}});
                    }
                    let Ok(entry) = self
                        .learn_fact(profile, turn.request, scope, previous, text, durable)
                        .await
                    else {
                        break json!({"error":"not_saved"});
                    };
                    saved = Some(json!({"id":entry.id,"projectId":scope}));
                    json!({"saved":true})
                }
                Tool::RememberDirectory { project_key, name } => {
                    let root = if project_key == "previous" {
                        turn.previous_folder
                    } else {
                        turn.projects
                            .iter()
                            .find(|p| p.key == project_key && p.supplied.is_some())
                            .map(|p| p.root.as_path())
                    };
                    let Some(root) = root else {
                        break json!({"error":"project_required"});
                    };
                    let Some(note) = super::folders::link(&name, root).filter(|note| {
                        !turn.paired
                            && profile.learn
                            && profile.recall
                            && self.redactor.redact(note).finding_count() == 0
                    }) else {
                        break json!({"error":"not_saved"});
                    };
                    break json!({"directoryLink":note});
                }
                _ => return Err(super::invalid("unexpected read proposal")),
            };
            if self.redactor.redact(&result.to_string()).finding_count() > 0 {
                break json!({"error":"unavailable"});
            }
            if result.to_string().len() > 128 * 1024 {
                break json!({"error":"tool_limit"});
            }
            reads.results.push(json!({"call":call,"result":result}));
        };
        if let Some(id) = reads.read_project {
            answer["readProjectId"] = json!(id);
        }
        if !turn.paired
            && profile.learn
            && profile.recall
            && reads.directories.len() == 1
            && let Some(p) = turn.projects.iter().find(|p| {
                p.supplied.is_some()
                    && reads.directories.contains(&p.key)
                    && reads.inspected.contains_key(&p.key)
            })
        {
            answer["linkableDirectory"] = json!(p.root);
        }
        if !reads.directories.is_empty() {
            answer["readDirectories"] = json!(
                turn.projects
                    .iter()
                    .filter(|p| reads.directories.contains(&p.key)
                        && reads.inspected.contains_key(&p.key))
                    .filter_map(|p| p.root.file_name()?.to_str())
                    .collect::<Vec<_>>()
            );
        }
        if let Some(saved) = saved {
            answer["saved"] = saved;
        }
        answer["recalled"] = json!(reads.recalled);
        if !draft.calls.is_empty() {
            answer["planningTools"] = json!(draft.calls);
        }
        answer["inferences"] = json!(draft.inferences);
        answer["reusedSession"] = json!(draft.reused);
        answer["tools"] = json!(reads.trace);
        if let Some(fault) = corrected {
            answer["correctionReason"] = json!(fault);
        } else if draft.rejected && answer["dispatch"].is_object() {
            answer["correctionReason"] = json!("mcp_rejected");
        }
        if runtime.executor != primary {
            answer["takenOverFrom"] = json!(primary.provider_id);
        }
        // Only local, unsupervised Bot runs need an explicit return to the
        // planner. The delivery coordinator already handles its own signals.
        if !turn.paired
            && let Some(id) = answer["dispatch"]
                .get("id")
                .or_else(|| answer.get("started"))
                .cloned()
            && answer["dispatch"]["plan"]["supervision"].is_null()
            && answer["dispatch"]["plan"]["schedule"].is_null()
            && answer["dispatch"]["plan"]["delivery"].is_null()
        {
            let plan = if answer["dispatch"].is_object() {
                answer["dispatch"]["plan"].clone()
            } else {
                json!(
                    self.workflow(
                        &serde_json::from_value(id.clone())
                            .map_err(|_| super::invalid("invalid start"))?
                    )
                    .await?
                    .plan
                )
            };
            answer["wake"] = json!({"id":id,"plan":super::bot::fingerprint(&plan),"executor":super::bot::fingerprint(&json!(runtime.executor))});
        }
        answer["orchestrator"] = json!(runtime.executor.provider_id);
        Ok(answer)
    }
}
