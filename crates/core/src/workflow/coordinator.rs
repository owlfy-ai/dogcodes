//! Deterministic supervision reducer. External I/O is confined to the runner.
//! Each model turn spends a durable ticket before execution. Replays never
//! invoke a provider, recompute a graph from prose or accept a stale decision.
use super::{delivery, invalid, scheduler};
use crate::CoreError;
use agent_protocol::workflow::{
    Access, Action, Desk, Directive, Edit, NodeKind, Phase, Plan, Receipt, Signal, Status,
    Supervision, Wake, Workflow,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod background;
mod github;
mod runner;
pub(super) use runner::intercept;
mod mailbox;
type Result<T> = std::result::Result<T, CoreError>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Interrupt {
        task: agent_domain::TaskId,
    },
    Lease,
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
        ticket: u64,
        decision: Directive,
    },
    Escalate {
        reason: String,
    },
    Resolve {
        reply: String,
    },
    Recheck,
}
impl Event {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Interrupt { .. } => "workflow.interrupting",
            Self::Lease => "workflow.consulting",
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
            Self::Decide { .. } => "workflow.coordinated",
            Self::Escalate { .. } => "workflow.escalated",
            Self::Resolve { .. } => "workflow.answered",
            Self::Recheck => "workflow.recheck",
        }
    }
}

pub(super) fn create(s: &Supervision, at: i64) -> Desk {
    let start_at = at.saturating_add(i64::from(s.delay_minutes) * 60_000);
    Desk {
        start_at,
        imports: vec![],
        observation: None,
        poll_at: start_at,
        pr_verified: false,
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
    if p.delivery.as_ref().is_none_or(|d| d.candidates)
        || s.delay_minutes > 10080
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
        || (!s.criteria.is_empty()
            && (!p.nodes.iter().any(|n| n.kind == NodeKind::Test)
                || !p.delivery.as_ref().is_some_and(|d| {
                    d.checks
                        .contains(&agent_protocol::workflow::Check::Acceptance)
                })))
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
pub(super) fn held(w: &Workflow) -> bool {
    w.desk.as_ref().is_some_and(|d| {
        d.pending.is_some()
            || d.attention.is_some()
            || !d.triggered
                && (d.observation.is_some() || !d.imports.is_empty())
                && w.delivery.is_some()
    })
}

fn edit(w: &mut Workflow, edits: &[Edit]) -> Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    if w.occupied() != 0
        || w.delivery
            .as_ref()
            .is_some_and(|d| d.checks.iter().any(|v| v.round == d.round))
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
            w.plan.nodes[index].inputs.push(n.id.clone());
            w.plan.nodes.insert(index, n);
        } else {
            let old = w
                .plan
                .nodes
                .iter_mut()
                .find(|old| old.id == e.id)
                .ok_or_else(|| invalid("unknown task"))?;
            if old.kind != n.kind || old.access != n.access {
                return Err(invalid("role escalation"));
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
            w.desk
                .as_mut()
                .ok_or_else(bad)?
                .seen
                .extend(tasks.values().cloned());
        }
        (Signal::Question { node, .. }, Action::Proceed)
            if decision.messages.contains_key(node) && decision.edits.is_empty() => {}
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
                        && a.number < w.plan.max_attempts
                })
                .ok_or_else(bad)?;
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
    edit(w, &decision.edits)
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

pub(super) fn apply(w: &mut Workflow, event: Event, at: i64) -> Result<()> {
    let bad = || invalid("stale coordination event");
    if matches!(w.status, Status::Paused | Status::Cancelling) {
        return Err(bad());
    }
    if matches!(event, Event::Recheck) {
        let occupied = w.occupied();
        let d = w.delivery.as_mut().ok_or_else(bad)?;
        if d.checking
            || occupied != 0
            || !matches!(
                d.issue.as_deref(),
                Some(
                    "browser_unavailable"
                        | "browser_disabled"
                        | "test_timeout"
                        | "test_interrupted"
                        | "test_runner_unavailable"
                        | "dependency_setup_failed"
                        | "missing_test_evidence"
                        | "review_unverified"
                        | "project_changed"
                        | "workspace_changed"
                )
            )
        {
            return Err(bad());
        }
        let reason = d.issue.take();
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
                w.attempts
                    .get(id)
                    .is_some_and(|h| h.len() >= usize::from(w.plan.max_attempts))
            }) {
                return Err(bad());
            }
            d.pending.extend(reviews);
        }
        if let Some(desk) = w.desk.as_mut() {
            desk.approved = None;
            desk.discarded_checks
                .extend(d.checks.extract_if(.., |v| v.round == d.round));
        } else {
            d.checks.retain(|v| v.round != d.round);
        }
        return Ok(());
    }
    let policy = w.plan.supervision.as_ref().ok_or_else(bad)?;
    let desk = w.desk.as_mut().ok_or_else(bad)?;
    match event {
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
        Event::Lease if desk.attention.is_none() && at < desk.deadline => {
            let wake = desk.pending.as_mut().ok_or_else(bad)?;
            if desk.leased {
                if desk.turns >= policy.max_turns {
                    return Err(bad());
                }
                desk.turns += 1;
                wake.ticket = w.version + 1;
                wake.at = at;
            }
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
                ticket: w.version + 1,
                revision: w.plan.revision,
                at,
                signal,
            });
            desk.turns += 1;
        }
        Event::Decide { ticket, decision }
            if desk.leased && desk.attention.is_none() && at < desk.deadline =>
        {
            let wake = desk
                .pending
                .take()
                .filter(|p| p.ticket == ticket && p.revision == w.plan.revision)
                .ok_or_else(bad)?;
            decide(w, &wake, &decision)?;
            let desk = w.desk.as_mut().ok_or_else(bad)?;
            desk.leased = false;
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
            if desk.attention.as_deref() == Some("no_progress") {
                desk.resumed_round = w.delivery.as_ref().map(|d| d.round);
            }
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
