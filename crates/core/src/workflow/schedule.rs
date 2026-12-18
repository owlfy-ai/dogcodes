//! The workflow stream is the durable timer. Each slot requires a versioned
//! Tick before any claim, even if several hosts wake for the same deadline.
use super::invalid;
use crate::CoreError;
use agent_protocol::workflow::{Access, Plan, ScheduleState, Status, Workflow};
use chrono::DateTime;

pub(super) fn initial(plan: &Plan) -> Result<Option<ScheduleState>, CoreError> {
    let Some(s) = &plan.schedule else {
        return Ok(None);
    };
    if !(1..=366).contains(&s.count)
        || !(5..=525_600).contains(&s.every_minutes)
        || plan.full_access
        || plan.delivery.is_some()
        || plan.supervision.is_some()
        || plan.requires_devices()
        || plan.nodes.iter().any(|n| n.access != Access::ReadOnly)
    {
        return Err(invalid(
            "recurring inspection requires enforced read-only roles and bounded intervals",
        ));
    }
    let first = DateTime::parse_from_rfc3339(&s.first_at)
        .map_err(|_| invalid("schedule requires timezone"))?
        .timestamp_millis();
    Ok(Some(ScheduleState {
        next_at: Some(first),
        ..ScheduleState::default()
    }))
}

pub(super) fn due(w: &Workflow, now: i64) -> Option<i64> {
    let next = w.clock.as_ref()?.next_at?;
    if w.status != Status::Active || now < next || w.occupied() != 0 {
        return None;
    }
    let period = i64::from(w.plan.schedule.as_ref()?.every_minutes) * 60_000;
    Some(now - (now - next).rem_euclid(period))
}

pub(super) fn tick(w: &mut Workflow, slot: i64, now: i64) -> Result<(), CoreError> {
    if due(w, now) != Some(slot) {
        return Err(invalid("stale inspection slot"));
    }
    let state = w.clock.as_mut().ok_or_else(|| invalid("not scheduled"))?;
    state.runs += 1;
    state.slot = slot;
    state.next_at = None;
    state.offsets = w
        .attempts
        .iter()
        .filter_map(|(n, h)| Some((n.clone(), h.last()?.number)))
        .collect();
    Ok(())
}

pub(super) fn wait_next(w: &mut Workflow) -> bool {
    let (Some(clock), Some(s)) = (&mut w.clock, &w.plan.schedule) else {
        return false;
    };
    if clock.runs >= s.count {
        return false;
    }
    clock.next_at = Some(clock.slot + i64::from(s.every_minutes) * 60_000);
    if w.status != Status::Paused {
        w.status = Status::Active;
    }
    true
}
