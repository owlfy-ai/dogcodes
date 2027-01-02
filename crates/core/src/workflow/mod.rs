//! Scheduling and replay for project-scoped workflows.
mod api;
mod attachments;
mod bot;
pub(crate) use bot::BotTurn;
pub mod coordinator;
pub use api::WorkflowCall;
pub use bot::{AssignmentRole, Autonomy, BotCall, BotListing, BotProfile, WorkerChoice};
pub mod delivery;
pub(crate) mod devices;
pub use devices::matches_device_tool;
mod dependencies;
mod directory;
mod dispatch_gate;
mod engine;
pub(crate) mod exploration;
mod folders;
mod github;
mod handoff;
mod home;
pub(crate) mod recovery;
pub use github::GithubCall;
pub mod intent;
pub(crate) mod journey;
pub(crate) mod mcp;
mod memory;
mod messaging;
mod metrics;
#[cfg(target_os = "macos")]
mod native_probe;
mod orchestrate;
mod planner;
mod profile;
pub mod project;
mod publish;
mod questions;
mod review;
pub use review::ReviewNote;
mod resident;
pub(crate) use resident::WorkflowSessions;
mod returns;
mod routing;
mod runtime;
pub use runtime::Takeover;
mod schedule;
pub mod scheduler;
mod storage;
mod tools;

use crate::CoreError;
use agent_domain::{TaskId, WorkflowId};
use agent_protocol::{
    ActorRef,
    workflow::{Attempt, Binding, Input, Phase, Plan, Report, Status, Workflow},
};
use serde::{Deserialize, Serialize};

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidArgument(message.into())
}

/// All nondeterministic inputs are carried by the event. Replay never
/// allocates IDs, reads the clock, or contacts a driver.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Change {
    InputsAccepted {
        inputs: Vec<Input>,
    },
    Tick {
        slot: i64,
    },
    Coordination {
        event: coordinator::Event,
    },
    PrUpdated {
        receipt: agent_protocol::workflow::Publication,
    },
    Published {
        receipt: agent_protocol::workflow::Publication,
    },
    ReviewRequested {
        head: String,
        owners: std::collections::BTreeSet<String>,
        feedback: String,
    },
    AdoptionUndone {
        head: String,
    },
    Adopted {
        head: String,
    },
    Delivery {
        step: delivery::Step,
    },
    Started {
        plan: Box<Plan>,
        actor: ActorRef,
    },
    Claimed {
        node: String,
        number: u16,
        task_id: TaskId,
        inputs: Vec<Input>,
        create_fingerprint: String,
        manual: bool,
    },
    Created {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume_tree: Option<String>,
        node: String,
        number: u16,
        task_version: u64,
        submit_fingerprint: String,
    },
    Bound {
        node: String,
        number: u16,
        binding: Binding,
    },
    Settled {
        node: String,
        number: u16,
        source_sequence: Option<u64>,
        outcome: Outcome,
    },
    Message {
        id: agent_domain::CommandId,
        node: String,
        text: String,
        task: TaskId,
    },
    Receipt {
        id: agent_domain::CommandId,
        status: agent_protocol::workflow::MailStatus,
    },
    Amended {
        node: String,
        instruction: String,
    },
    Deferred {
        reason: String,
        check: bool,
    },
    Recovered,
    Continued,
    Paused,
    Resumed,
    CancelRequested,
    ParentCancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "result",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Outcome {
    Succeeded {
        report: Report,
    },
    Failed {
        reason: String,
    },
    Quota {
        resets_at_unix: Option<i64>,
    },
    Transient {
        reason: String,
    },
    /// Only a proven pre-dispatch failure can enter automatic backoff.
    Refused {
        reason: String,
    },
    Unknown {
        reason: String,
    },
    Cancelled,
}

impl Change {
    #[must_use]
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::InputsAccepted { .. } => "workflow.inputs_accepted",
            Self::Tick { .. } => "workflow.tick",
            Self::PrUpdated { .. } | Self::Published { .. } => "workflow.published",
            Self::ReviewRequested { .. } => "workflow.rework",
            Self::AdoptionUndone { .. } => "workflow.adoption_undone",
            Self::Adopted { .. } => "workflow.adopted",
            Self::Coordination { event } => event.name(),
            Self::Delivery { step } => step.event_type(),
            Self::Started { .. } => "workflow.started",
            Self::Claimed { .. } => "workflow.claimed",
            Self::Created { .. } => "workflow.created",
            Self::Bound { .. } => "workflow.bound",
            Self::Settled { .. } => "workflow.settled",
            Self::Message { .. } | Self::Receipt { .. } => "workflow.message",
            Self::Amended { .. } => "workflow.amended",
            Self::Deferred { .. } => "workflow.deferred",
            Self::Recovered => "workflow.recovered",
            Self::Continued => "workflow.continued",
            Self::Paused => "workflow.paused",
            Self::Resumed => "workflow.resumed",
            Self::CancelRequested | Self::ParentCancelled => "workflow.cancel_requested",
        }
    }
}

/// Fold one canonical event. The store serializes this transition with
/// the stream version check, artifact writes, projection and receipt.
pub fn apply(
    previous: Option<Workflow>,
    id: WorkflowId,
    change: Change,
    at: i64,
) -> Result<Workflow, CoreError> {
    let Some(mut state) = previous else {
        let Change::Started { plan, actor } = change else {
            return Err(invalid("missing workflow start"));
        };
        let plan = *plan;
        scheduler::validate(&plan)?;
        if actor == ActorRef::SystemRecovery
            || (plan.requires_devices() && actor != ActorRef::LocalUser)
        {
            return Err(invalid("workflow requires a user"));
        }
        return Ok(Workflow {
            continued_after: Default::default(),
            extended_round: None,
            cancelled_by_parent: false,
            recovery: None,
            accepted_inputs: vec![],
            clock: schedule::initial(&plan)?,
            messages: vec![],
            desk: plan.supervision.as_ref().map(|s| {
                let mut desk = coordinator::create(s, at);
                if plan.delivery.is_none() {
                    desk.initial_plan_hash = Some(bot::fingerprint(&serde_json::json!(plan)));
                }
                desk
            }),
            delivery: None,
            id,
            version: 1,
            plan,
            actor,
            status: Status::Active,
            attempts: std::collections::BTreeMap::default(),
            updated_at: at,
        });
    };
    if let Change::Published { receipt } | Change::PrUpdated { receipt } = &change {
        if state.id != id
            || state.actor != ActorRef::LocalUser
            || !delivery::adoptable(&state, &receipt.head)
            || match &change {
                Change::PrUpdated { .. } => {
                    receipt.pull_request.is_none() || receipt.branch.is_empty()
                }
                _ => receipt.branch != format!("codex/dogcodes-{id}"),
            }
            || receipt.pull_request.is_some() && receipt.repository.is_none()
        {
            return Err(invalid("invalid publication receipt"));
        }
        let desk = state.desk.as_mut().ok_or_else(|| invalid("missing desk"))?;
        if desk.approved.as_ref() != Some(&receipt.head) || desk.publication.is_some() {
            return Err(invalid("stale publication"));
        }
        desk.publication = Some(receipt.clone());
        state.updated_at = at;
        state.version += 1;
        return Ok(state);
    }
    if let Change::AdoptionUndone { head } = &change {
        let d = state
            .delivery
            .as_mut()
            .ok_or_else(|| invalid("missing delivery"))?;
        if state.id != id || state.status != Status::Completed || d.adopted.as_ref() != Some(head) {
            return Err(invalid("invalid undo"));
        }
        d.adopted = None;
        state.updated_at = at;
        state.version += 1;
        return Ok(state);
    }
    if let Change::Adopted { head } = &change {
        if state.id != id || state.status != Status::Completed || !delivery::adoptable(&state, head)
        {
            return Err(invalid("invalid delivery acceptance"));
        }
        state
            .delivery
            .as_mut()
            .ok_or_else(|| invalid("missing delivery"))?
            .adopted = Some(head.clone());
        state.updated_at = at;
        state.version += 1;
        return Ok(state);
    }
    if let Change::ReviewRequested {
        head,
        owners,
        feedback,
    } = change
    {
        if state.id != id {
            return Err(invalid("invalid workflow"));
        }
        review::apply(&mut state, &head, owners, feedback, at)?;
        state.updated_at = at;
        state.version += 1;
        return Ok(state);
    }
    if state.id != id
        || (state.finished()
            && !(state.status == Status::Cancelled && matches!(change, Change::Continued)))
    {
        return Err(invalid("inactive workflow"));
    }
    let cancelling = state.status == Status::Cancelling;
    match change {
        Change::InputsAccepted { inputs } => {
            if state.status != Status::Active
                || !state.accepted_inputs.is_empty()
                || inputs.is_empty()
                || inputs.len() != state.plan.upstream.len()
                || !state.attempts.is_empty()
                || inputs
                    .iter()
                    .zip(&state.plan.upstream)
                    .any(|(i, s)| i.node_id != s.node)
            {
                return Err(invalid("stale upstream result"));
            }
            state.accepted_inputs = inputs;
            if let Some(d) = &mut state.desk {
                d.deadline += at.saturating_sub(state.updated_at).max(0);
            }
        }
        Change::Tick { slot } => schedule::tick(&mut state, slot, at)?,
        Change::Delivery { step } => {
            if matches!(step, delivery::Step::Prepared { .. })
                && !coordinator::can_prepare(&state, at)
            {
                return Err(invalid("delivery prerequisites not satisfied"));
            }
            if !matches!(step, delivery::Step::Checking) {
                state.recovery = None;
            }
            delivery::apply(&mut state, step)?;
        }
        Change::Coordination { event } => coordinator::apply(&mut state, event, at)?,
        Change::ReviewRequested { .. }
        | Change::PrUpdated { .. }
        | Change::Published { .. }
        | Change::AdoptionUndone { .. }
        | Change::Adopted { .. }
        | Change::Started { .. } => {
            return Err(invalid("unexpected workflow change"));
        }
        Change::Message {
            id,
            node,
            text,
            task,
        } => {
            if state.actor != ActorRef::LocalUser
                || state.status != Status::Active
                || state
                    .current(&node)
                    .is_none_or(|a| a.task_id != task || !matches!(a.phase, Phase::Running))
            {
                return Err(invalid("stale message target"));
            }
            messaging::enqueue(&mut state, id, None, &node, &text, at)?;
        }
        Change::Receipt { id, status } => messaging::receipt(&mut state, &id, status)?,
        Change::Amended { node, instruction } => {
            if cancelling
                || state.current(&node).is_some()
                || instruction.trim().is_empty()
                || instruction.len() > 4096
            {
                return Err(invalid("step already dispatched or invalid instruction"));
            }
            // Keep the revision used by existing dispatch identities. The workflow
            // stream version protects the editable suffix against a concurrent claim.
            let spec = state
                .plan
                .nodes
                .iter_mut()
                .find(|n| n.id == node)
                .ok_or_else(|| invalid("unknown step"))?;
            spec.instruction.push('\n');
            spec.instruction.push_str(instruction.trim());
            scheduler::validate(&state.plan)?;
        }
        Change::Deferred { reason, check } => recovery::defer(&mut state, reason, check, at)?,
        Change::Recovered if state.status == Status::Active => {
            let r = state
                .recovery
                .as_mut()
                .filter(|r| r.retry_at.is_some_and(|t| t <= at))
                .ok_or_else(|| invalid("unexpected recovery"))?;
            r.retry_at = None;
            if r.count == 0 {
                state.recovery = None;
            }
        }
        Change::Recovered => return Err(invalid("inactive recovery")),
        Change::Continued => recovery::continue_cancelled(&mut state, at)?,
        Change::Paused if matches!(state.status, Status::Active | Status::NeedsAttention) => {
            state.status = Status::Paused;
        }
        Change::Resumed if state.status == Status::Paused => state.status = Status::Active,
        Change::CancelRequested | Change::ParentCancelled if !cancelling => {
            state.cancelled_by_parent = matches!(change, Change::ParentCancelled);
            if state.cancelled_by_parent
                && state
                    .plan
                    .supervision
                    .as_ref()
                    .and_then(|s| s.parent.as_ref())
                    .is_none()
            {
                return Err(invalid("missing parent"));
            }
            state.recovery = None;
            state.status = Status::Cancelling;
            state.messages.iter_mut().for_each(messaging::expire);
        }
        Change::Paused | Change::Resumed | Change::CancelRequested | Change::ParentCancelled => {
            return Err(invalid("invalid workflow control"));
        }
        Change::Claimed {
            node,
            number,
            task_id,
            inputs,
            create_fingerprint,
            manual,
        } => {
            if manual {
                coordinator::manual_retry(&mut state, &node, at);
            }
            let spec = state
                .plan
                .nodes
                .iter()
                .find(|n| n.id == node)
                .ok_or_else(|| invalid("unknown node"))?;
            let current = state.current(&node);
            // A failed driver lookup never started a worker. Allow an explicit
            // retry after a rescan, without resetting automatic or total budgets.
            let retry_driver = manual
                && current.is_some_and(|a| {
                    a.binding.is_none()
                        && a.number < number
                        && matches!(&a.phase, Phase::Failed { reason, retry_at: None }
                            if reason == "executor_unavailable")
                });
            let eligible = if manual {
                matches!(
                    current.map(|a| &a.phase),
                    Some(Phase::Failed { .. } | Phase::Unknown { .. })
                )
            } else {
                scheduler::decide(&state, at, usize::MAX).get(&node)
                    == Some(&scheduler::Decision::Claim)
            };
            if state
                .recovery
                .as_ref()
                .is_some_and(|r| r.retry_at.is_some())
                || !eligible
                || coordinator::held(&state)
                || state
                    .plan
                    .supervision
                    .as_ref()
                    .is_some_and(|s| state.starts_used() >= usize::from(s.max_starts))
                || cancelling
                || state.status == Status::Paused
                || number
                    != state
                        .attempts
                        .get(&node)
                        .map_or(1, |h| h.last().map_or(1, |a| a.number.saturating_add(1)))
                || current.is_some_and(|a| {
                    a.number >= number || (!retry_driver && !state.retry_available(&node))
                })
                || state.occupied() >= usize::from(state.plan.max_parallel)
                || create_fingerprint.is_empty()
                || inputs != scheduler::inputs(&state, spec)?
                || (state.plan.parent_task_id.as_ref() == Some(&task_id)
                    && !(number == 1 && node.starts_with("resume_")))
                || state
                    .attempts
                    .values()
                    .flatten()
                    .any(|a| a.task_id == task_id)
            {
                return Err(invalid("invalid workflow claim"));
            }
            if let Some(delivery) = state.delivery.as_mut() {
                delivery.pending.remove(&node);
            }
            state.attempts.entry(node).or_default().push(Attempt {
                resume_tree: None,
                quota_reset_at: None,
                executor: Some(spec.executor.clone()),
                base: state.delivery.as_ref().map(|d| d.head.clone()),
                number,
                task_id,
                inputs,
                create_fingerprint,
                phase: Phase::Claimed,
                binding: None,
                terminal_sequence: None,
            });
        }
        Change::Created {
            resume_tree,
            node,
            number,
            task_version,
            submit_fingerprint,
        } => {
            let attempt = active(&mut state, &node, number)?;
            if attempt.phase != Phase::Claimed || task_version == 0 || submit_fingerprint.is_empty()
            {
                return Err(invalid("unexpected task receipt"));
            }
            attempt.resume_tree = resume_tree;
            attempt.phase = Phase::Created {
                task_version,
                submit_fingerprint,
            };
        }
        Change::Bound {
            node,
            number,
            binding,
        } => {
            let attempt = active(&mut state, &node, number)?;
            if !matches!(attempt.phase, Phase::Created { .. }) || binding.queued_sequence == 0 {
                return Err(invalid("unexpected turn receipt"));
            }
            attempt.binding = Some(binding);
            attempt.phase = Phase::Running;
            let task = attempt.task_id.clone();
            for m in state
                .messages
                .iter_mut()
                .filter(|m| m.node == node && m.attempt == number && m.task.is_none())
            {
                m.task = Some(task.clone());
                m.status = agent_protocol::workflow::MailStatus::Handoff;
            }
        }
        Change::Settled {
            node,
            number,
            source_sequence,
            outcome,
        } => {
            let started = state.current(&node).is_some_and(|a| a.binding.is_some());
            let in_round = state.failures(&node, started).saturating_add(1);
            let retry = in_round < state.plan.max_attempts && !cancelling;
            let reset = match &outcome {
                Outcome::Quota { resets_at_unix } => coordinator::reset_time(*resets_at_unix, at),
                _ => None,
            };
            let wait_until = if reset.is_some()
                && retry
                && let Some(desk) = &state.desk
                && let Some(spec) = state.plan.nodes.iter().find(|n| n.id == node)
                && coordinator::quota_alternates(&state, spec).is_empty()
            {
                reset.filter(|t| *t < desk.deadline)
            } else {
                None
            };
            let attempt = active(&mut state, &node, number)?;
            match (&attempt.binding, source_sequence) {
                (None, None) => {}
                (Some(b), Some(seq)) if seq > b.queued_sequence => {}
                _ => return Err(invalid("invalid terminal event identity")),
            }
            attempt.quota_reset_at = reset;
            attempt.phase = match outcome {
                Outcome::Succeeded { report }
                    if attempt.binding.is_some()
                        && (1..=1_048_576).contains(&report.bytes)
                        && report.sha256.len() == 64
                        && report.sha256.bytes().all(|b| b.is_ascii_hexdigit()) =>
                {
                    Phase::Succeeded { report }
                }
                Outcome::Quota { .. } if attempt.binding.is_some() => Phase::Failed {
                    reason: "quota_exhausted".into(),
                    retry_at: wait_until,
                },
                Outcome::Transient { reason }
                    if attempt.binding.is_some() && recovery::transient_worker(&reason) =>
                {
                    Phase::Failed {
                        reason,
                        retry_at: (retry && (1..=2).contains(&in_round))
                            .then(|| at.saturating_add(if in_round == 1 { 2000 } else { 8000 })),
                    }
                }
                Outcome::Failed { reason } => Phase::Failed {
                    reason,
                    retry_at: None,
                },
                Outcome::Refused { reason } if attempt.binding.is_none() => Phase::Failed {
                    reason,
                    retry_at: retry.then(|| at.saturating_add(1000_i64 << (in_round - 1).min(5))),
                },
                Outcome::Unknown { reason } => Phase::Unknown { reason },
                Outcome::Cancelled if cancelling => Phase::Cancelled,
                _ => return Err(invalid("invalid workflow outcome")),
            };
            attempt.terminal_sequence = source_sequence;
            messaging::settle(&mut state, &node, number);
        }
    }
    coordinator::restore_workers(&mut state, at);
    state.version += 1;
    state.updated_at = at;
    refresh(&mut state);
    // A bound sibling can finish or request intervention while dispatch is held.
    if !matches!(state.status, Status::Active | Status::Paused) {
        state.recovery = None;
    }
    Ok(state)
}

// Skip refused dispatches, but never restore a successful contribution on
// top of a new repair round. Only interrupted work on the same node qualifies.
fn retry_source<'a>(
    w: &'a Workflow,
    node: &agent_protocol::workflow::Node,
    a: &Attempt,
) -> Option<&'a Attempt> {
    let prev = w
        .attempts
        .get(&node.id)?
        .iter()
        .rev()
        .find(|old| old.number < a.number && old.binding.is_some())?;
    matches!(
        prev.phase,
        Phase::Cancelled | Phase::Failed { .. } | Phase::Unknown { .. }
    )
    .then_some(prev)
}

fn active<'a>(w: &'a mut Workflow, node: &str, number: u16) -> Result<&'a mut Attempt, CoreError> {
    w.attempts
        .get_mut(node)
        .and_then(|history| history.last_mut())
        .filter(|a| a.number == number && a.phase.active())
        .ok_or_else(|| invalid("stale or terminal attempt"))
}

fn refresh(w: &mut Workflow) {
    let unknown = w
        .attempts
        .values()
        .filter_map(|history| history.last())
        .any(|a| matches!(a.phase, Phase::Unknown { .. }));
    if w.status == Status::Cancelling {
        // Cancellation ends scheduling. Keep unknown outcomes visible for
        // inspection, including any external edits that may have happened.
        if w.occupied() == 0 {
            w.status = Status::Cancelled;
        }
        return;
    }
    // Research is complete only after the principal has consumed each
    // current report and either requested more evidence or signed off.
    if (w.plan.delivery.is_none() || w.delivery.as_ref().is_some_and(|d| d.ready))
        && (w.plan.delivery.is_some()
            || w.desk.as_ref().is_none_or(|desk| {
                desk.pending.is_none()
                    && desk.attention.is_none()
                    && w.plan.nodes.iter().all(|n| {
                        w.current(&n.id)
                            .is_some_and(|a| desk.seen.contains(&a.task_id))
                    })
            }))
        && std::iter::once(&w.plan.deliverable)
            .chain(&w.plan.additional_deliverables)
            .all(|id| {
                matches!(
                    w.current(id).map(|a| &a.phase),
                    Some(Phase::Succeeded { .. })
                )
            })
    {
        if !schedule::wait_next(w) {
            w.status = Status::Completed;
        }
    } else if w.status != Status::Paused {
        w.status = if unknown
            || w.desk.as_ref().is_some_and(|d| d.attention.is_some())
            || w.delivery.as_ref().is_some_and(|d| d.issue.is_some())
            || w.plan
                .nodes
                .iter()
                .filter_map(|node| w.current(&node.id).map(|a| (node, a)))
                .any(|(node, a)| {
                    matches!(a.phase, Phase::Failed { retry_at: None, .. }) &&
                (a.phase.requires_manual_retry() || !w.retry_available(&node.id) ||
                    w.desk.as_ref().is_none_or(|desk|desk.seen.contains(&a.task_id) ||
                        (!matches!(&a.phase,Phase::Failed{reason,..} if reason=="quota_exhausted")
                            && desk.pending.is_none())))
                }) {
            Status::NeedsAttention
        } else {
            Status::Active
        };
    }
}

#[cfg(test)]
mod tests;

pub const REPORT_TYPE: &str = "application/vnd.dogcodes.workflow-report.v1+text";
#[must_use]
pub fn dispatch_key(w: &Workflow, node: &str, number: u16, action: &str) -> String {
    format!(
        "workflow:{}:{}:{node}:{number}:{action}",
        w.id, w.plan.revision
    )
}

/// A completed task can lend its original conversation to a single successor.
/// Store admission also checks the latest turn and exclusive ownership atomically.
pub fn can_continue(
    old: &Workflow,
    step: &agent_protocol::workflow::Node,
    a: &agent_protocol::workflow::Attempt,
    next: &agent_protocol::workflow::Plan,
) -> bool {
    let [n] = next.nodes.as_slice() else {
        return false;
    };
    let p = &old.plan;
    old.status == Status::Completed
        && matches!(a.phase, Phase::Succeeded { .. })
        && a.binding.is_some()
        && old.actor == agent_protocol::ActorRef::LocalUser
        && p.bot_id == next.bot_id
        && p.project_id == next.project_id
        && p.project_version == next.project_version
        && p.target_id.is_none()
        && next.target_id.is_none()
        && p.full_access == next.full_access
        && p.delivery.is_none()
        && next.delivery.is_none()
        && p.schedule.is_none()
        && next.schedule.is_none()
        && step.devices.is_empty()
        && n.devices.is_empty()
        && step.access == n.access
        && step.permission_mode == n.permission_mode
        && a.executor.as_ref().unwrap_or(&step.executor) == &n.executor
        && step.model == n.model
        && step.thinking == n.thinking
}
