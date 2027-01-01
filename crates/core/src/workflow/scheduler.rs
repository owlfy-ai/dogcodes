//! Pure decisions. A ready candidate still needs a transactional claim.
use super::invalid;
use crate::CoreError;
use agent_protocol::workflow::{
    Access, Device, Input, Node, NodeKind, Phase, Plan, Status, Workflow,
};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_NODES: usize = 32;
pub const MAX_PARALLEL: u16 = 8;
pub const MAX_ATTEMPTS: u16 = 5;

// Kimi's current ACP driver explicitly classifies yolo as Ask When Needed
// and auto as Never Ask. The live catalog's dangerous flag is checked as well.
pub(super) fn requires_full_access(provider: &str, mode: &str) -> bool {
    match (provider, mode) {
        ("kimi", "yolo") => false,
        ("kimi", "auto") | ("kiro", "on") => true,
        _ => driver_api::permissions::is_dangerous_mode_id(mode),
    }
}

pub fn validate(plan: &Plan) -> Result<(), CoreError> {
    super::schedule::initial(plan)?;
    if plan.revision == 0
        || plan.project_version == 0
        || plan.memories.len() > 12
        || plan
            .memories
            .iter()
            .map(|m| &m.id)
            .collect::<BTreeSet<_>>()
            .len()
            != plan.memories.len()
        || plan.goal.trim().is_empty()
        || plan.goal.len() > 32_768
        || !(1..=MAX_NODES).contains(&plan.nodes.len())
        || !(1..=MAX_PARALLEL).contains(&plan.max_parallel)
        || !(1..=MAX_ATTEMPTS).contains(&plan.max_attempts)
    {
        return Err(invalid("invalid workflow scope or limits"));
    }
    let mut graph = BTreeMap::new();
    let mut has_writer = false;
    for node in &plan.nodes {
        if node.id.is_empty()
            || node.id.len() > 64
            || !node
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            || node.instruction.trim().is_empty()
            || node.instruction.len() > 16_384
            || node
                .executor
                .installation_id
                .as_deref()
                .is_none_or(|id| id.trim().is_empty())
            || node.specialty.is_some_and(|s| s.kind() != node.kind)
            || node.model.as_ref().is_some_and(|id| id.trim().is_empty())
            || node
                .thinking
                .as_ref()
                .is_some_and(|t| node.model.is_none() || t.trim().is_empty() || t.len() > 128)
            || node.permission_mode.trim().is_empty()
        {
            return Err(invalid("invalid workflow node or executor"));
        }
        if (node.access == Access::Write)
            != matches!(node.kind, NodeKind::Implement | NodeKind::Test)
            || (node.access == Access::Write
                && ((plan.delivery.is_none() && (has_writer || node.kind == NodeKind::Test))
                    || matches!(node.permission_mode.as_str(), "read-only" | "plan")))
            || (!plan.full_access
                && requires_full_access(node.executor.provider_id.as_str(), &node.permission_mode))
            || (node.access == Access::ReadOnly && node.permission_mode != "read-only")
        {
            return Err(invalid("incompatible workflow access or multiple writers"));
        }
        has_writer |= node.access == Access::Write;
        let edges: BTreeSet<_> = dependencies(node).collect();
        if edges.len() != node.inputs.len() + node.after.len()
            || graph.insert(node.id.as_str(), edges).is_some()
        {
            return Err(invalid("duplicate workflow edge or node"));
        }
    }
    // Independent reports and isolated implementations can have multiple
    // sinks. Mixed dependency graphs must converge on one result.
    let mut pending = vec![plan.deliverable.as_str()];
    if !plan.additional_deliverables.is_empty() {
        if plan.supervision.is_some() && plan.delivery.is_none() {
            let mut ids = BTreeSet::from([&plan.deliverable]);
            if plan
                .additional_deliverables
                .iter()
                .any(|id| !ids.insert(id))
            {
                return Err(invalid("duplicate report delivery"));
            }
        } else if plan.additional_deliverables.len() + 1 != plan.nodes.len()
            || plan.nodes.iter().any(|node| {
                !(matches!(node.kind, NodeKind::Research | NodeKind::Propose)
                    || (plan.delivery.is_some() && node.kind == NodeKind::Implement))
                    || !node.inputs.is_empty()
                    || !node.after.is_empty()
            })
        {
            return Err(invalid("invalid parallel report deliveries"));
        }
        pending.extend(plan.additional_deliverables.iter().map(String::as_str));
    }
    // Every node must contribute to a declared result.
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if seen.insert(id) {
            pending.extend(
                graph
                    .get(id)
                    .ok_or_else(|| invalid("missing workflow node"))?
                    .iter()
                    .copied(),
            );
        }
    }
    if seen.len() != graph.len() {
        return Err(invalid("workflow has unreachable work"));
    }
    while !graph.is_empty() {
        let size = graph.len();
        graph.retain(|_, deps| !deps.is_empty());
        if size == graph.len() {
            return Err(invalid("workflow contains a dependency cycle"));
        }
        let remaining: BTreeSet<_> = graph.keys().copied().collect();
        for deps in graph.values_mut() {
            deps.retain(|id| remaining.contains(id));
        }
    }
    super::coordinator::validate(plan)?;
    super::delivery::validate(plan)
}

fn dependencies(node: &Node) -> impl Iterator<Item = &str> {
    node.inputs.iter().chain(&node.after).map(String::as_str)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Decision {
    Claim,
    WaitingFor(Vec<String>),
    Capacity,
    Paused,
    Backoff(i64),
    InProgress,
    NeedsAttention,
    Done,
}

/// Use the frozen plan order as the stable tie-breaker. Slot accounting
/// includes pending launches even before the driver acknowledges a run.
#[must_use]
pub fn decide(workflow: &Workflow, now: i64, available: usize) -> BTreeMap<String, Decision> {
    let mut slots = usize::from(workflow.plan.max_parallel)
        .saturating_sub(workflow.occupied())
        .min(available);
    let mut results = BTreeMap::new();
    // Don't fill execution slots with tasks that must wait on the same device.
    let mut exclusive: BTreeSet<_> = workflow
        .plan
        .nodes
        .iter()
        .filter(|n| workflow.current(&n.id).is_some_and(|a| a.phase.active()))
        .flat_map(|n| n.devices.iter().copied())
        .filter(|d| *d != Device::Browser)
        .collect();
    for node in &workflow.plan.nodes {
        let mut decision = candidate(workflow, node, now);
        if decision == Decision::Claim {
            if slots == 0 || !exclusive.is_disjoint(&node.devices) {
                decision = Decision::Capacity;
            } else {
                exclusive.extend(
                    node.devices
                        .iter()
                        .copied()
                        .filter(|d| *d != Device::Browser),
                );
                slots -= 1;
            }
        }
        results.insert(node.id.clone(), decision);
    }
    results
}

fn candidate(workflow: &Workflow, node: &Node, now: i64) -> Decision {
    if let Some(at) = workflow.clock.as_ref().and_then(|s| s.next_at) {
        return Decision::Backoff(at);
    }
    if let Some(attempt) = workflow.current(&node.id) {
        match attempt.phase {
            Phase::Succeeded { .. } | Phase::Cancelled => return Decision::Done,
            Phase::Failed {
                retry_at: Some(at), ..
            } if attempt
                .number
                .saturating_sub(workflow.attempt_offset(&node.id))
                < workflow.plan.max_attempts =>
            {
                if at > now {
                    return Decision::Backoff(at);
                }
            }
            Phase::Failed { .. } | Phase::Unknown { .. } => return Decision::NeedsAttention,
            _ => return Decision::InProgress,
        }
    }
    if workflow.finished() || workflow.status == Status::Cancelling {
        return Decision::Done;
    }
    if workflow.status == Status::Paused {
        return Decision::Paused;
    }
    if let Some(at) = workflow.recovery.as_ref().and_then(|r| r.retry_at) {
        return Decision::Backoff(at);
    }
    if workflow
        .plan
        .supervision
        .as_ref()
        .is_some_and(|s| workflow.starts_used() >= usize::from(s.max_starts))
    {
        return Decision::NeedsAttention;
    }
    if super::coordinator::held(workflow) || super::delivery::held(workflow, node) {
        return Decision::WaitingFor(vec!["integration".into()]);
    }
    let waiting: Vec<_> = dependencies(node)
        .filter(|id| {
            !matches!(
                workflow.current(id).map(|a| &a.phase),
                Some(Phase::Succeeded { .. })
            ) || workflow.plan.delivery.is_none()
                && workflow.desk.as_ref().is_some_and(|desk| {
                    workflow
                        .current(id)
                        .is_none_or(|a| !desk.seen.contains(&a.task_id))
                })
        })
        .map(str::to_owned)
        .collect();
    if waiting.is_empty() {
        Decision::Claim
    } else {
        Decision::WaitingFor(waiting)
    }
}

pub(super) fn inputs(workflow: &Workflow, node: &Node) -> Result<Vec<Input>, CoreError> {
    node.inputs
        .iter()
        .map(|id| {
            let source = workflow
                .current(id)
                .ok_or_else(|| invalid("input has no producer"))?;
            let Phase::Succeeded { report } = &source.phase else {
                return Err(invalid("input is unavailable"));
            };
            Ok(Input {
                node_id: id.clone(),
                attempt: source.number,
                report: report.clone(),
            })
        })
        .collect()
}
