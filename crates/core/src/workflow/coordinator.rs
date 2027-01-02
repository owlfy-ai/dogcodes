//! Deterministic supervision reducer. External I/O is confined to the runner.
//! Each model turn spends a durable ticket before execution. Replays never
//! invoke a provider, recompute a graph from prose or accept a stale decision.
use super::{delivery, invalid, scheduler};
use crate::CoreError;
use agent_protocol::workflow::{
    Access, Action, ConsultError, Desk, Directive, Edit, Node, NodeKind, Phase, Plan, Receipt,
    Signal, Status, Supervision, Wake, Workflow,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod background;
pub(super) mod github;
mod runner;
pub(super) use runner::checked_decision;
pub(super) use runner::intercept;
mod mailbox;
type Result<T> = std::result::Result<T, CoreError>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Forward {
        tasks: BTreeMap<String, agent_domain::TaskId>,
    },
    Interrupt {
        task: agent_domain::TaskId,
    },
    Lease,
    // Live selection is recorded so replay never re-reads the quota catalog.
    Takeover {
        executor: agent_domain::ExecutorRef,
    },
    AwaitQuota {
        until: i64,
    },
    Import {
        result: agent_protocol::workflow::Imported,
    },
    Observed {
        observation: Option<agent_protocol::workflow::Observation>,
    },
    Wake {
        signal: Signal,
    },
    Decide {
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        message_ids: BTreeMap<String, agent_domain::CommandId>,
        ticket: u64,
        decision: Directive,
    },
    Escalate {
        reason: String,
    },
    Resolve {
        reply: String,
    },
    Patrol,
    RetryConsult,
    ConsultFailed {
        ticket: u64,
        error: ConsultError,
        retry: bool,
    },
    ExpireWake {
        ticket: u64,
    },
    CoordinatorQuota {
        ticket: u64,
        resets_at_unix: Option<i64>,
    },
    RecoverCheck,
    Recheck,
    ResumeTest {
        profile: agent_protocol::workflow::TestProfile,
    },
}
impl Event {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Interrupt { .. } => "workflow.interrupting",
            Self::Lease | Self::Takeover { .. } => "workflow.consulting",
            Self::Import { .. } => "workflow.imported",
            Self::Observed {
                observation: Some(o),
            } if !matches!(o.state.as_str(), "pending" | "green" | "feedback") => {
                "workflow.escalated"
            }
            Self::Observed { .. } => "workflow.observed",
            Self::Wake { .. } => "workflow.wake",
            Self::Decide { decision, .. } if decision.action == Action::AskUser => {
                "workflow.question"
            }
            Self::Forward { .. } | Self::Decide { .. } | Self::ExpireWake { .. } => {
                "workflow.coordinated"
            }
            Self::Escalate { .. } | Self::ConsultFailed { retry: false, .. } => {
                "workflow.escalated"
            }
            Self::Resolve { .. } => "workflow.answered",
            Self::Patrol => "workflow.patrol",
            Self::AwaitQuota { .. }
            | Self::CoordinatorQuota { .. }
            | Self::RetryConsult
            | Self::ConsultFailed { retry: true, .. } => "workflow.retry_consult",
            Self::RecoverCheck | Self::Recheck | Self::ResumeTest { .. } => "workflow.recheck",
        }
    }
}

pub(super) fn create(s: &Supervision, at: i64) -> Desk {
    let start_at = at.saturating_add(i64::from(s.delay_minutes) * 60_000);
    Desk {
        initial_plan_hash: None,
        publication: None,
        start_at,
        imports: vec![],
        observation: None,
        poll_at: start_at,
        pr_verified: false,
        patrol_at: None,
        patrols: 0,
        retry_consult_at: None,
        worker_returns: BTreeMap::new(),
        quota_blocks: vec![],
        consult_failures: 0,
        consult_error: None,
        recovered_check: None,
        resumed_round: None,
        failures: 0,
        triggered: false,
        leased: false,
        interrupted: BTreeSet::new(),
        deadline: start_at.saturating_add(i64::from(s.max_minutes) * 60_000),
        turns: 0,
        pending: None,
        seen: BTreeSet::new(),
        stalls: BTreeMap::new(),
        history: vec![],
        attention: None,
        replies: vec![],
        discarded_checks: vec![],
        approved: None,
    }
}

fn valid(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.len() <= max
}
pub(super) fn validate(p: &Plan) -> Result<()> {
    let Some(s) = &p.supervision else {
        return Ok(());
    };
    let invalid_investigation = p.delivery.is_none()
        && (p.schedule.is_some()
            || p.requires_devices()
            || p.target_id.is_some()
            || p.nodes.iter().any(|n| n.access == Access::Write)
            || !s.criteria.is_empty()
            || s.delay_minutes != 0
            || s.patrol_count != 0
            || s.parent.is_some()
            || !s.companions.is_empty()
            || s.watch_pr.is_some());
    if invalid_investigation
        || p.delivery.as_ref().is_some_and(|d| d.candidates)
        || s.delay_minutes > 10080
        || (s.patrol_count == 0) != (s.patrol_minutes == 0)
        || s.patrol_count > 2
        || s.patrol_count >= p.max_attempts
        || s.patrol_count > 0
            && (s.criteria.is_empty()
                || s.parent.is_some()
                || s.patrol_minutes.saturating_mul(s.patrol_count) >= s.max_minutes)
        || s.watch_pr.as_ref().is_some_and(|pr| !github::valid(pr))
        || s.companions.len() > 3
        || s.parent.is_some()
            && (!s.companions.is_empty()
                || s.delay_minutes > 0
                || s.watch_pr.is_some()
                || s.criteria.is_empty())
        || !s.criteria.is_empty() && !p.nodes.iter().any(|n| n.kind == NodeKind::Review)
        || !(1..=48).contains(&s.max_turns)
        || !(1..=1440).contains(&s.max_minutes)
        || !(1..=120).contains(&s.stall_minutes)
        || !(1..=64).contains(&s.max_starts)
        || p.nodes.len() > usize::from(s.max_starts)
        || s.executor.installation_id.is_none()
        || !super::runtime::valid_takeovers(s)
        || s.backup_executor
            .as_ref()
            .is_some_and(|e| e.installation_id.is_none() || e == &s.executor)
        || (!s.criteria.is_empty()
            && (!p.nodes.iter().any(|n| n.kind == NodeKind::Test)
                || !p.delivery.as_ref().is_some_and(|d| {
                    d.checks
                        .contains(&agent_protocol::workflow::Check::Acceptance)
                })))
        || s.assessment
            .as_ref()
            .is_some_and(|brief| !valid(brief, 16_384))
        || s.criteria.len() > 12
        || s.criteria.iter().any(|c| !valid(&c.label, 512))
        || s.criteria
            .iter()
            .map(|c| &c.label)
            .collect::<BTreeSet<_>>()
            .len()
            != s.criteria.len()
    {
        return Err(invalid("invalid coordination policy"));
    }
    let mut ids = BTreeSet::new();
    let mut projects = BTreeSet::from([&p.project_id]);
    for child in &s.companions {
        if !ids.insert(&child.id)
            || !projects.insert(&child.plan.project_id)
            || child.plan.supervision.as_ref().is_none_or(|c| {
                c.parent.is_none()
                    || c.backup_executor != s.backup_executor
                    || c.takeover_executors != s.takeover_executors
                    || c.executor != s.executor
                    || c.model != s.model
                    || c.thinking != s.thinking
                    || c.recall != s.recall
                    || !c.companions.is_empty()
            })
        {
            return Err(invalid("invalid companion project"));
        }
        scheduler::validate(&child.plan)?;
    }
    Ok(())
}

pub(super) fn can_prepare(w: &Workflow, at: i64) -> bool {
    let (Some(policy), Some(desk)) = (&w.plan.supervision, &w.desk) else {
        return true;
    };
    at >= desk.start_at
        && at < desk.deadline
        && desk.attention.is_none()
        && desk.imports.len() == policy.companions.len()
        && policy.watch_pr.as_ref().is_none_or(|pr| {
            desk.observation
                .as_ref()
                .is_some_and(|o| github::matches(pr, o))
        })
}
// A local retry answers only the question about this precise failed attempt.
// Do not consume a different worker's question, a lease, or a policy hold.
pub(super) fn manual_retry(w: &mut Workflow, node: &str, at: i64) {
    let Some(a) = w.current(node) else {
        return;
    };
    let Some(desk) = w.desk.as_ref() else {
        return;
    };
    let answers_failure = matches!(a.phase, Phase::Failed { retry_at: None, .. })
        && !desk.leased && desk.pending.as_ref().is_some_and(|wake|
            wake.revision == w.plan.revision
            && matches!(&wake.signal, Signal::Failed { node: id, task, .. } if id == node && task == &a.task_id)
            && desk.history.last().is_some_and(|r| r.wake == *wake
                && r.decision.action == Action::AskUser
                && desk.attention.as_ref() == Some(&r.decision.summary)));
    let waiting = answers_failure || (a.phase.requires_manual_retry() && !held(w));
    if let Some(desk) = w.desk.as_mut() {
        if answers_failure {
            desk.pending = None;
            desk.attention = None;
            desk.consult_error = None;
            desk.retry_consult_at = None;
            desk.consult_failures = 0;
        }
        if waiting {
            desk.deadline = desk
                .deadline
                .saturating_add(at.saturating_sub(w.updated_at).max(0));
        }
    }
}

pub(super) fn held(w: &Workflow) -> bool {
    w.desk.as_ref().is_some_and(|d| {
        d.pending.is_some()
            || d.attention.is_some()
            || !d.triggered
                && (d.observation.is_some() || !d.imports.is_empty())
                && w.delivery.is_some()
    })
}

// Only offer identities already authorized for the exact role. An installation
// change alone does not give the same provider/account a new quota window.
pub(super) fn quota_alternates<'a>(w: &'a Workflow, failed: &Node) -> Vec<&'a str> {
    let same_account = |a: &agent_domain::ExecutorRef, b: &agent_domain::ExecutorRef| {
        a.provider_id == b.provider_id && a.account_id == b.account_id
    };
    w.plan
        .nodes
        .iter()
        .filter(|n| {
            !failed.pinned
                && failed.devices.is_empty()
                && n.devices.is_empty()
                && n.kind == failed.kind
                && n.access == failed.access
                && !same_account(&n.executor, &failed.executor)
                && !w.attempts.values().flatten().any(|a| {
                    matches!(&a.phase, Phase::Failed { reason, .. } if reason == "quota_exhausted")
                        && a.quota_reset_at.is_none_or(|t| t > w.updated_at)
                        && a.executor
                            .as_ref()
                            .is_some_and(|e| same_account(&n.executor, e))
                })
        })
        .map(|n| n.id.as_str())
        .collect()
}

// Restore only when a later round already needs this node. Never interrupt
// its substitute, reopen completed work, or move a device grant.
pub(super) fn restore_workers(w: &mut Workflow, at: i64) {
    if w.occupied() != 0 || w.plan.revision >= 32 || held(w) || w.status != Status::Active {
        return;
    }
    let (Some(d), Some(desk)) = (&w.delivery, &mut w.desk) else {
        return;
    };
    if d.checking || d.ready || d.issue.is_some() {
        return;
    }
    let mut changed = false;
    for node in &mut w.plan.nodes {
        if node.devices.is_empty()
            && d.pending.contains(&node.id)
            && desk
                .worker_returns
                .get(&node.id)
                .is_some_and(|r| r.until <= at)
            && w.attempts
                .get(&node.id)
                .and_then(|a| a.last())
                .is_some_and(|a| matches!(a.phase, Phase::Succeeded { .. }))
            && let Some(role) = desk.worker_returns.remove(&node.id)
        {
            node.executor = role.executor;
            node.permission_mode = role.permission_mode;
            node.model = role.model;
            node.thinking = role.thinking;
            changed = true;
        }
    }
    if changed {
        w.plan.revision += 1;
    }
}

fn edit(w: &mut Workflow, edits: &[Edit], follow_up: bool) -> Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    // Reviews run after the checks. Only permit an identity switch on the
    // failed review itself at that point, keeping the checked graph intact.
    let reviewer_switch = matches!(edits, [e] if e.before.is_none()
        && w.plan.nodes.iter().any(|n| n.id == e.id && n.kind == NodeKind::Review
            && n.instruction == e.instruction && n.inputs == e.inputs
            && quota_alternates(w,n).contains(&e.template.as_str()))
        && w.attempts.get(&e.id).and_then(|a|a.last()).is_some_and(|a|
            matches!(&a.phase,Phase::Failed{reason,..} if reason == "quota_exhausted")));
    if (w.occupied() != 0
        && ((!follow_up && !edits.iter().all(|e| e.before.is_some()))
            || w.attempts
                .values()
                .filter_map(|h| h.last())
                .any(|a| a.phase.active() && a.binding.is_none())))
        || w.delivery
            .as_ref()
            .is_some_and(|d| !reviewer_switch && d.checks.iter().any(|v| v.round == d.round))
        || edits.len() > 8
        || w.plan.revision >= 32
    {
        return Err(invalid("plan revision unavailable"));
    }
    let original = w.plan.nodes.clone();
    let mut changed = BTreeSet::new();
    for e in edits {
        let Some(mut n) = original.iter().find(|n| n.id == e.template).cloned() else {
            return Err(invalid("unknown role"));
        };
        if !changed.insert(&e.id) || w.current(&e.id).is_some() || !valid(&e.instruction, 4096) {
            return Err(invalid("cannot replace dispatched work"));
        }
        // A template is not a transferable device grant. Changes to a device
        // assignment require a fresh confirmation, including instruction changes.
        if !n.devices.is_empty()
            || original
                .iter()
                .any(|old| old.id == e.id && !old.devices.is_empty())
        {
            return Err(invalid("cannot reassign approved device work"));
        }
        n.id.clone_from(&e.id);
        n.inputs.clone_from(&e.inputs);
        n.instruction.clone_from(&e.instruction);
        n.after.clear();
        if let Some(target) = &e.before {
            if w.current(target).is_some() || w.plan.nodes.iter().any(|old| old.id == e.id) {
                return Err(invalid("invalid insertion"));
            }
            let index = w
                .plan
                .nodes
                .iter()
                .position(|old| &old.id == target)
                .ok_or_else(|| invalid("unknown consumer"))?;
            if !w.plan.nodes[index].devices.is_empty() {
                return Err(invalid("cannot change approved device inputs"));
            }
            // Newly proposed roles have no user-specified identity.
            n.pinned = false;
            n.routing = None;
            w.plan.nodes[index].inputs.push(n.id.clone());
            w.plan.nodes.insert(index, n);
        } else if follow_up && !original.iter().any(|old| old.id == e.id) {
            // Only extend an investigation from actual reports. No new
            // executor, permission, device or project may enter the graph.
            if n.access == Access::Write
                || n.inputs.is_empty()
                || !n.inputs.iter().all(|id| {
                    w.current(id)
                        .is_some_and(|a| matches!(a.phase, Phase::Succeeded { .. }))
                })
            {
                return Err(invalid("follow-up needs completed reports"));
            }
            n.routing = None;
            w.plan.additional_deliverables.push(n.id.clone());
            w.plan.nodes.push(n);
        } else {
            let old = w
                .plan
                .nodes
                .iter_mut()
                .find(|old| old.id == e.id)
                .ok_or_else(|| invalid("unknown task"))?;
            if old.pinned
                && (old.executor != n.executor
                    || old.model != n.model
                    || old.thinking != n.thinking)
            {
                return Err(invalid("explicit agent or model required"));
            }
            n.pinned = old.pinned;
            n.routing.clone_from(&old.routing);
            // A replacement borrows an executor, not the template's work area.
            n.specialty = old.specialty;
            if old.kind != n.kind || old.access != n.access {
                return Err(invalid("role escalation"));
            }
            if let Some(desk) = &mut w.desk {
                if let Some(until) = w
                    .attempts
                    .get(&e.id)
                    .and_then(|a| a.last())
                    .and_then(|a| a.quota_reset_at)
                    && old.executor != n.executor
                {
                    desk.worker_returns.entry(e.id.clone()).or_insert_with(|| {
                        agent_protocol::workflow::WorkerReturn {
                            executor: old.executor.clone(),
                            permission_mode: old.permission_mode.clone(),
                            model: old.model.clone(),
                            thinking: old.thinking.clone(),
                            until,
                        }
                    });
                } else if old.executor != n.executor
                    || old.model != n.model
                    || old.thinking != n.thinking
                    || old.permission_mode != n.permission_mode
                {
                    desk.worker_returns.remove(&e.id);
                }
            }
            n.after.clone_from(&old.after);
            *old = n;
        }
    }
    w.plan.revision += 1;
    scheduler::validate(&w.plan)
}

fn decide(w: &mut Workflow, wake: &Wake, decision: &Directive) -> Result<()> {
    let bad = || invalid("invalid coordinator decision");
    if !valid(&decision.summary, 4096)
        || decision.messages.len() > 16
        || decision
            .messages
            .iter()
            .any(|(id, text)| !valid(text, 2048) || !w.plan.nodes.iter().any(|n| &n.id == id))
        || (decision.action != Action::Repair && !decision.owners.is_empty())
        || (decision.action != Action::Accept && !decision.evidence.is_empty())
        || (!decision.edits.is_empty()
            && !matches!(
                decision.action,
                Action::Proceed | Action::Repair | Action::Retry
            ))
    {
        return Err(bad());
    }
    match (&wake.signal, &decision.action) {
        (Signal::Triggered, Action::Proceed) => {
            w.desk.as_mut().ok_or_else(bad)?.triggered = true;
        }
        (_, Action::AskUser) if decision.messages.is_empty() => return Ok(()),
        (Signal::Reports { tasks }, Action::Proceed) => {
            if w.plan.delivery.is_none()
                && (tasks.is_empty()
                    || tasks.iter().any(|(id, task)| {
                        w.current(id).is_none_or(|a| {
                            &a.task_id != task || !matches!(a.phase, Phase::Succeeded { .. })
                        })
                    }))
            {
                return Err(bad());
            }
            w.desk
                .as_mut()
                .ok_or_else(bad)?
                .seen
                .extend(tasks.values().cloned());
        }
        (
            Signal::Question {
                node,
                task,
                purpose,
                to,
                ..
            },
            Action::Proceed,
        ) if decision.messages.contains_key(node)
            && w.current(node)
                .is_some_and(|a| &a.task_id == task && a.phase.active())
            && to
                .as_ref()
                .is_none_or(|peer| peer != node && decision.messages.contains_key(peer))
            && (decision.edits.is_empty()
                || (matches!(
                    purpose,
                    Some(agent_protocol::workflow::MailPurpose::Subtask)
                ) && matches!(decision.edits.as_slice(),[edit] if edit.before.is_some() && edit.inputs.contains(node)))) =>
            {}
        (
            Signal::Stalled {
                node,
                task,
                sequence,
            },
            Action::Proceed,
        ) if decision.messages.contains_key(node) && decision.edits.is_empty() => {
            w.desk
                .as_mut()
                .ok_or_else(bad)?
                .stalls
                .insert(task.clone(), *sequence);
        }
        (Signal::Failed { node, task, .. }, Action::Retry) => {
            w.current(node)
                .filter(|a| {
                    &a.task_id == task
                        && matches!(a.phase, Phase::Failed { retry_at: None, .. })
                        && !a.phase.requires_manual_retry()
                        && w.retry_available(node)
                })
                .ok_or_else(bad)?;
            if w.plan.delivery.is_none() {
                if !decision.messages.is_empty() {
                    return Err(bad());
                }
                if let [replacement] = decision.edits.as_slice() {
                    let old = w.plan.nodes.iter().find(|n| n.id == *node).ok_or_else(bad)?;
                    if !w.current(node).is_some_and(|a| matches!(&a.phase, Phase::Failed {reason,..} if reason=="quota_exhausted"))
                        || replacement.id != *node || replacement.before.is_some()
                        || replacement.instruction != old.instruction || replacement.inputs != old.inputs
                        || w.plan.revision >= 32
                        || !quota_alternates(w, old).contains(&replacement.template.as_str()) {
                        return Err(bad());
                    }
                    let role = w.plan.nodes.iter().find(|n| n.id == replacement.template).cloned().ok_or_else(bad)?;
                    let target = w.plan.nodes.iter_mut().find(|n| n.id == *node).ok_or_else(bad)?;
                    target.executor = role.executor;
                    target.permission_mode = role.permission_mode;
                    target.model = role.model;
                    target.thinking = role.thinking;
                    w.plan.revision += 1;
                    scheduler::validate(&w.plan)?;
                } else if !decision.edits.is_empty() || w.current(node).is_some_and(|a| matches!(&a.phase, Phase::Failed {reason,..} if reason=="quota_exhausted")) {
                    return Err(bad());
                }
                let a = w
                    .attempts
                    .get_mut(node)
                    .and_then(|h| h.last_mut())
                    .ok_or_else(bad)?;
                let Phase::Failed { retry_at, .. } = &mut a.phase else {
                    return Err(bad());
                };
                *retry_at = Some(0);
                return Ok(());
            }
            let d = w.delivery.as_mut().ok_or_else(bad)?;
            d.pending.insert(node.clone());
        }
        (
            Signal::Repair {
                owners,
                review,
                feedback,
            },
            Action::Repair,
        ) => {
            if *review && !owners.is_subset(&decision.owners) {
                return Err(bad());
            }
            repair(w, decision, feedback)?;
        }
        (
            Signal::Triggered | Signal::Acceptance { .. } | Signal::Reports { .. },
            Action::Repair,
        ) => {
            repair(w, decision, "")?;
            if matches!(wake.signal, Signal::Triggered) {
                w.desk.as_mut().ok_or_else(bad)?.triggered = true;
            }
        }
        (Signal::Acceptance { head }, Action::Accept) => {
            let criteria = &w.plan.supervision.as_ref().ok_or_else(bad)?.criteria;
            if w.delivery.as_ref().is_none_or(|d| &d.head != head)
                || criteria.len() != decision.evidence.len()
                || !criteria.iter().all(|c| {
                    decision
                        .evidence
                        .iter()
                        .any(|p| p.label == c.label && valid(&p.evidence, 1024))
                })
            {
                return Err(bad());
            }
            let desk = w.desk.as_mut().ok_or_else(bad)?;
            desk.approved = Some(head.clone());
            desk.pr_verified = false;
            desk.poll_at = 0;
        }
        _ => return Err(bad()),
    }
    edit(
        w,
        &decision.edits,
        w.plan.delivery.is_none() && matches!(wake.signal, Signal::Reports { .. }),
    )
}

fn repair(w: &mut Workflow, decision: &Directive, feedback: &str) -> Result<()> {
    if decision.owners.iter().any(|id| {
        !w.plan.nodes.iter().any(|n| {
            &n.id == id
                && n.access == Access::Write
                && matches!(n.kind, NodeKind::Test | NodeKind::Implement)
        })
    }) {
        return Err(invalid("invalid repair owner"));
    }
    let feedback = super::bot::clip(&format!("{}\n{}", decision.summary, feedback), 8000);
    delivery::apply(
        w,
        delivery::Step::Rework {
            owners: decision.owners.clone(),
            feedback,
        },
    )?;
    w.desk
        .as_mut()
        .ok_or_else(|| invalid("missing desk"))?
        .approved = None;
    Ok(())
}

// Times are fixed by the canonical event, including across restarts.
// Never treat a missing or stale reset as immediate permission to hammer a provider.
pub(super) fn reset_time(reset: Option<i64>, at: i64) -> Option<i64> {
    reset?
        .checked_mul(1000)?
        .checked_add(5000)
        .filter(|t| *t > at)
}

fn next_coordinator<'a>(
    policy: &'a Supervision,
    desk: &Desk,
    at: i64,
) -> (&'a agent_domain::ExecutorRef, i64) {
    std::iter::once(&policy.executor)
        .chain(policy.backup_executor.iter())
        .chain(&policy.takeover_executors)
        .map(|e| {
            let available = desk
                .quota_blocks
                .iter()
                .filter(|q| q.executor == *e)
                .map(|q| q.until)
                .max()
                .unwrap_or(at);
            (e, available.max(at))
        })
        .min_by_key(|(_, t)| *t)
        .expect("primary coordinator")
}

// Only requests for a live worker expire. Reports and failure decisions are
// deliberately about finished attempts. Keep independent limits and holds.
fn obsolete_ticket(w: &Workflow) -> Option<u64> {
    let desk = w.desk.as_ref()?;
    let wake = desk.pending.as_ref()?;
    let (node, task) = match &wake.signal {
        Signal::Question { node, task, .. } | Signal::Stalled { node, task, .. } => (node, task),
        _ => return None,
    };
    if let Some(reason) = desk.attention.as_deref()
        && !matches!(
            reason,
            "coordinator_unavailable" | "coordinator_quota_exhausted" | "decision_invalid"
        )
        && !desk.history.last().is_some_and(|receipt| {
            receipt.wake.ticket == wake.ticket
                && receipt.decision.action == Action::AskUser
                && receipt.decision.summary == reason
        })
    {
        return None;
    }
    w.attempts
        .get(node)?
        .iter()
        .any(|a| &a.task_id == task && !a.phase.active())
        .then_some(wake.ticket)
}

fn forwardable(w: &Workflow, id: &str, task: &agent_domain::TaskId) -> bool {
    w.status == Status::Active
        && w.plan.delivery.is_none()
        && w.desk
            .as_ref()
            .is_some_and(|d| d.pending.is_none() && d.attention.is_none() && !d.seen.contains(task))
        && w.current(id)
            .is_some_and(|a| &a.task_id == task && matches!(a.phase, Phase::Succeeded { .. }))
        && w.plan
            .nodes
            .iter()
            .any(|n| w.current(&n.id).is_none() && n.inputs.iter().any(|key| key == id))
}

pub(super) fn apply(w: &mut Workflow, event: Event, at: i64) -> Result<()> {
    let bad = || invalid("stale coordination event");
    if matches!(w.status, Status::Paused | Status::Cancelling) {
        return Err(bad());
    }
    if let Event::Forward { tasks } = event {
        if tasks.is_empty() || tasks.iter().any(|(id, t)| !forwardable(w, id, t)) {
            return Err(bad());
        }
        w.desk
            .as_mut()
            .ok_or_else(bad)?
            .seen
            .extend(tasks.into_values());
        return Ok(());
    }
    if let Event::ExpireWake { ticket } = event {
        if obsolete_ticket(w) != Some(ticket) {
            return Err(bad());
        }
        let desk = w.desk.as_mut().ok_or_else(bad)?;
        desk.pending = None;
        desk.attention = None;
        desk.leased = false;
        desk.retry_consult_at = None;
        desk.consult_failures = 0;
        desk.consult_error = None;
        return Ok(());
    }
    // On restart only the check is repeatable. Never infer whether a worker
    // wrote files, granted permission, or finished a remote operation.
    if matches!(event, Event::RecoverCheck) {
        let d = w.delivery.as_mut().ok_or_else(bad)?;
        let desk = w.desk.as_mut().ok_or_else(bad)?;
        if !d.checking
            || desk.recovered_check == Some(d.round)
            || at >= desk.deadline
            || d.issue.is_some()
        {
            return Err(bad());
        }
        desk.recovered_check = Some(d.round);
        d.checking = false;
        return Ok(());
    }
    if let Event::ResumeTest { profile } = event {
        if w.status != Status::NeedsAttention
            || w.plan.project_id != profile.project_id
            || !super::journey::valid(&profile)
            || w.delivery.as_ref().and_then(|d| d.issue.as_deref()) != Some("explorer_needs_user")
            || !w.plan.supervision.as_ref().is_some_and(|s| {
                s.criteria
                    .iter()
                    .any(|c| c.kind == agent_protocol::workflow::Requirement::Explore)
            })
            || w.desk.as_ref().is_none_or(|desk| {
                desk.deadline <= at || desk.attention.is_some() || desk.pending.is_some()
            })
        {
            return Err(bad());
        }
        apply(w, Event::Recheck, at)?;
        w.delivery.as_mut().ok_or_else(bad)?.test_profile = Some(profile);
        return Ok(());
    }
    if matches!(event, Event::Recheck) {
        let occupied = w.occupied();
        let d = w.delivery.as_mut().ok_or_else(bad)?;
        if d.checking
            || occupied != 0
            || !matches!(
                d.issue.as_deref(),
                Some(
                    "rework_limit"
                        | "computer_unavailable"
                        | "phone_unavailable"
                        | "browser_unavailable"
                        | "explorer_needs_user"
                        | "baseline_failure"
                        | "browser_disabled"
                        | "test_timeout"
                        | "test_interrupted"
                        | "test_runner_unavailable"
                        | "dependency_setup_failed"
                        | "missing_test_evidence"
                        | "review_unverified"
                        | "project_changed"
                        | "workspace_permission_denied"
                        | "workspace_changed"
                )
            )
        {
            return Err(bad());
        }
        let reason = d.issue.take();
        if matches!(reason.as_deref(), Some("rework_limit" | "baseline_failure")) {
            if w.status != Status::NeedsAttention || d.ready || d.round == u16::MAX {
                return Err(bad());
            }
            if reason.as_deref() == Some("rework_limit") {
                w.extended_round = Some(d.round);
            }
            if let Some(desk) = w.desk.as_mut() {
                desk.deadline = desk
                    .deadline
                    .saturating_add(at.saturating_sub(w.updated_at).max(0));
                desk.resumed_round = Some(d.round);
            }
        }
        if d.directory.is_empty() {
            w.delivery = None;
            return Ok(());
        }
        if reason.as_deref() == Some("review_unverified") {
            let reviews = w
                .plan
                .nodes
                .iter()
                .filter(|n| n.kind == NodeKind::Review)
                .map(|n| n.id.clone())
                .collect::<Vec<_>>();
            if reviews.iter().any(|id| {
                w.attempts.get(id).is_some_and(|h| {
                    h.len().saturating_sub(usize::from(
                        w.continued_after.get(id).copied().unwrap_or(0),
                    )) >= usize::from(w.plan.max_attempts)
                })
            }) {
                return Err(bad());
            }
            d.pending.extend(reviews);
        }
        if let Some(desk) = w.desk.as_mut() {
            desk.approved = None;
            desk.discarded_checks.extend(d.checks.extract_if(.., |v| {
                v.round == d.round
                    && (reason.as_deref() != Some("explorer_needs_user")
                        || v.check == agent_protocol::workflow::Check::Acceptance)
            }));
        } else {
            d.checks.retain(|v| v.round != d.round);
        }
        return Ok(());
    }
    let policy = w.plan.supervision.as_ref().ok_or_else(bad)?;
    let desk = w.desk.as_mut().ok_or_else(bad)?;
    match event {
        Event::CoordinatorQuota {
            ticket,
            resets_at_unix,
        } if desk.leased
            && desk.pending.as_ref().is_some_and(|p| p.ticket == ticket)
            && desk.retry_consult_at.is_none()
            && desk.attention.is_none()
            && at < desk.deadline =>
        {
            let executor = desk
                .pending
                .as_ref()
                .and_then(|p| p.coordinator.clone())
                .unwrap_or_else(|| policy.executor.clone());
            let until = reset_time(resets_at_unix, at).unwrap_or(desk.deadline);
            desk.quota_blocks
                .push(agent_protocol::workflow::QuotaBlock {
                    executor,
                    at,
                    until,
                    ticket,
                });
            let (_, next) = next_coordinator(policy, desk, at);
            if next >= desk.deadline || desk.turns >= policy.max_turns {
                desk.attention = Some("coordinator_quota_exhausted".into());
            } else {
                desk.retry_consult_at = Some(next);
            }
        }
        Event::ConsultFailed {
            ticket,
            error,
            retry,
        } if desk.leased
            && desk.pending.as_ref().is_some_and(|p| p.ticket == ticket)
            && desk.attention.is_none()
            && desk.retry_consult_at.is_none()
            && valid(&error.reason, 4096)
            && error.model.as_deref().is_none_or(|model| valid(model, 512)) =>
        {
            desk.consult_error = Some(error);
            if retry {
                return apply(w, Event::RetryConsult, at);
            }
            desk.attention = Some("coordinator_unavailable".into());
        }
        Event::RetryConsult
            if desk.pending.is_some()
                && desk.leased
                && desk.consult_failures < 2
                && desk.turns < policy.max_turns
                && at < desk.deadline
                && desk.retry_consult_at.is_none() =>
        {
            desk.retry_consult_at =
                Some(at.saturating_add(30_000 * (1_i64 << desk.consult_failures)));
            desk.consult_failures += 1;
        }
        Event::Patrol
            if desk.patrol_at.is_some_and(|t| at >= t)
                && at < desk.deadline
                && desk.patrols < policy.patrol_count
                && desk.pending.is_none()
                && desk.attention.is_none() =>
        {
            let d = w.delivery.as_mut().ok_or_else(bad)?;
            if d.checking || d.ready || desk.approved.as_ref() != Some(&d.head) || d.issue.is_some()
            {
                return Err(bad());
            }
            desk.patrols += 1;
            desk.patrol_at = None;
            desk.approved = None;
            desk.discarded_checks
                .extend(d.checks.extract_if(.., |v| v.round == d.round));
            d.pending.extend(
                w.plan
                    .nodes
                    .iter()
                    .filter(|n| n.kind == NodeKind::Review)
                    .map(|n| n.id.clone()),
            );
        }
        Event::Interrupt { task }
            if desk.stalls.contains_key(&task)
                && !desk.interrupted.contains(&task)
                && w.attempts
                    .values()
                    .filter_map(|h| h.last())
                    .any(|a| a.task_id == task && matches!(a.phase, Phase::Running)) =>
        {
            desk.interrupted.insert(task);
        }
        Event::AwaitQuota { until }
            if desk.attention.is_none()
                && desk.pending.is_some()
                && at < until
                && until < desk.deadline
                && desk
                    .quota_blocks
                    .iter()
                    .any(|q| q.executor == policy.executor && q.until > at) =>
        {
            desk.retry_consult_at = Some(until);
        }
        Event::Lease | Event::Takeover { .. } if desk.attention.is_none() && at < desk.deadline => {
            if desk.retry_consult_at.is_some_and(|t| at < t) {
                return Err(bad());
            }
            let (default, ready) = next_coordinator(policy, desk, at);
            let executor = if let Event::Takeover { ref executor } = event {
                if default == &policy.executor
                    || !policy.takeover_executors.contains(executor)
                    || desk
                        .quota_blocks
                        .iter()
                        .any(|q| &q.executor == executor && q.until > at)
                {
                    return Err(bad());
                }
                executor
            } else {
                default
            };
            if ready > at {
                return Err(bad());
            }
            desk.retry_consult_at = None;
            desk.consult_error = None;
            let wake = desk.pending.as_mut().ok_or_else(bad)?;
            if desk.leased {
                if desk.turns >= policy.max_turns {
                    return Err(bad());
                }
                desk.turns += 1;
                wake.ticket = w.version + 1;
                wake.at = at;
            }
            wake.coordinator = Some(executor.clone());
            desk.leased = true;
        }
        Event::Observed { observation }
            if policy.watch_pr.is_some()
                && at >= desk.poll_at
                && at >= desk.start_at
                && desk.pending.is_none()
                && desk.attention.is_none() =>
        {
            if let Some(o) = &observation {
                if !valid(&o.details, 8192) {
                    return Err(bad());
                }
                if o.state != "pr_head_changed"
                    && w.plan
                        .delivery
                        .as_ref()
                        .is_none_or(|policy| policy.base != o.head)
                {
                    return Err(bad());
                }
                desk.failures = 0;
                if !matches!(o.state.as_str(), "pending" | "green" | "feedback") {
                    desk.attention = Some(o.state.clone());
                } else if w.delivery.is_some() && desk.observation.as_ref() != Some(o) {
                    // A different review or CI result invalidates an earlier
                    // sign-off even when the local candidate hasn't changed.
                    desk.triggered = false;
                    desk.approved = None;
                    desk.pr_verified = false;
                } else if desk.approved.is_some() {
                    desk.pr_verified = true;
                }
                desk.observation = observation;
            } else {
                desk.failures = desk.failures.saturating_add(1);
                if desk.failures >= 3 {
                    desk.attention = Some("github_unavailable".into());
                }
            }
            desk.poll_at = at.saturating_add(60_000 * (1i64 << desk.failures.min(3)));
        }
        Event::Import { result }
            if policy.companions.iter().any(|p| p.id == result.id)
                && !desk.imports.iter().any(|p| p.id == result.id)
                && valid(&result.summary, 8192)
                && matches!(result.head.len(), 40 | 64)
                && result.head.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            desk.imports.push(result);
        }
        Event::Wake { signal }
            if desk.pending.is_none()
                && desk.attention.is_none()
                && desk.turns < policy.max_turns
                && at < desk.deadline =>
        {
            desk.leased = false;
            desk.pending = Some(Wake {
                coordinator: None,
                ticket: w.version + 1,
                revision: w.plan.revision,
                at,
                signal,
            });
            desk.turns += 1;
        }
        Event::Decide {
            ticket,
            decision,
            message_ids,
        } if desk.leased
            && desk.retry_consult_at.is_none()
            && desk.attention.is_none()
            && at < desk.deadline =>
        {
            let wake = desk
                .pending
                .take()
                .filter(|p| p.ticket == ticket && p.revision == w.plan.revision)
                .ok_or_else(bad)?;
            let next_patrol = (decision.action == Action::Accept
                && desk.patrols < policy.patrol_count)
                .then(|| at.saturating_add(i64::from(policy.patrol_minutes) * 60_000));
            decide(w, &wake, &decision)?;
            for (node, id) in message_ids {
                let text = decision.messages.get(&node).ok_or_else(bad)?;
                super::messaging::enqueue(w, id, Some(ticket), &node, text, at)?;
            }
            let desk = w.desk.as_mut().ok_or_else(bad)?;
            desk.leased = false;
            desk.consult_failures = 0;
            desk.patrol_at = next_patrol;
            if decision.action == Action::AskUser {
                desk.attention = Some(decision.summary.clone());
                desk.pending = Some(wake.clone());
            }
            desk.history.push(Receipt { wake, decision, at });
        }
        Event::Escalate { reason } if desk.attention.is_none() && valid(&reason, 4096) => {
            if reason == "coordination_deadline"
                && let Some(d) = w.delivery.as_mut()
            {
                d.checking = false;
            }
            desk.attention = Some(reason);
        }
        Event::Resolve { reply }
            if desk.attention.is_some()
                && valid(&reply, 4096)
                && desk.turns < policy.max_turns
                && at < desk.deadline =>
        {
            if desk.attention.as_deref() == Some("coordinator_quota_exhausted") {
                for q in &mut desk.quota_blocks {
                    q.until = q.until.min(at);
                }
            }
            if desk.attention.as_deref() == Some("no_progress") {
                desk.resumed_round = w.delivery.as_ref().map(|d| d.round);
            }
            desk.consult_failures = 0;
            desk.retry_consult_at = None;
            desk.consult_error = None;
            desk.replies.push(reply);
            desk.attention = None;
            desk.leased = false;
            desk.failures = 0;
            desk.poll_at = at;
            desk.stalls.clear();
            if let Some(wake) = desk.pending.as_mut() {
                wake.ticket = w.version + 1;
                wake.at = at;
                desk.turns += 1;
            }
        }
        _ => return Err(bad()),
    }
    Ok(())
}
