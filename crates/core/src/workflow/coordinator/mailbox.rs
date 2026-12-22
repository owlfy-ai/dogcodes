//! Private, provider-neutral worker mailbox. Only task-local data files.
//! The attempt supplies the sender identity. No path or command from a letter
//! is used for routing. A committed receipt is replayable after a crash.
use super::{Result, invalid, valid};
use crate::{Core, workflow::delivery::git};
use agent_protocol::workflow::{Action, Attempt, Delivery, Desk, Signal, Workflow};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Letter {
    text: String,
    to: Option<String>,
    purpose: Option<agent_protocol::workflow::MailPurpose>,
}

fn next_serial(desk: &Desk, a: &Attempt) -> u16 {
    desk.history
        .iter()
        .rev()
        .find_map(|r| match &r.wake.signal {
            Signal::Question { task, serial, .. }
                if task == &a.task_id && r.decision.action == Action::Proceed =>
            {
                Some(serial.saturating_add(1))
            }
            _ => None,
        })
        .unwrap_or(1)
}

fn exchange(d: &Delivery, desk: &Desk, node: &str, a: &Attempt) -> Result<Option<Signal>> {
    let path = git::task(d, a);
    if path.canonicalize().ok().as_ref() != Some(&path) {
        return Err(invalid("invalid task workspace"));
    }
    let serial = next_serial(desk, a);
    let out = path.join(format!(".dogcodes-ask-{serial}.json"));
    if !out
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 8192)
    {
        return Ok(None);
    }
    let Some(letter) = std::fs::read(out)
        .ok()
        .and_then(|b| serde_json::from_slice::<Letter>(&b).ok())
        .filter(|l| valid(&l.text, 2048))
    else {
        return Ok(None);
    };
    Ok(Some(Signal::Question {
        purpose: letter.purpose,
        to: letter.to,
        node: node.into(),
        task: a.task_id.clone(),
        serial,
        text: letter.text,
    }))
}

pub(super) async fn poll(core: &Core, w: &Workflow, now: i64) -> Result<Option<Signal>> {
    let (Some(desk), Some(policy)) = (&w.desk, &w.plan.supervision) else {
        return Ok(None);
    };
    for n in &w.plan.nodes {
        let Some(a) = w.current(&n.id).filter(|a| a.phase.active()) else {
            continue;
        };
        let Some(binding) = &a.binding else { continue };
        if let Some(d) = &w.delivery
            && let Some(mut signal) = exchange(d, desk, &n.id, a)?
        {
            if let Signal::Question { text, to, .. } = &mut signal {
                if to.as_ref().is_some_and(|peer| {
                    peer == &n.id
                        || !w.plan.nodes.iter().any(|n| n.id == *peer)
                        || w.current(peer).is_some_and(|a| !a.phase.active())
                }) {
                    return Err(invalid("unknown or inactive peer"));
                }
                *text = core.redactor.redact(text).text;
            }
            return Ok(Some(signal));
        }
        let interval = i64::from(policy.stall_minutes) * 60_000;
        if now.saturating_sub(w.updated_at) < interval {
            continue;
        }
        let latest = core
            .repository
            .recent_task_events(
                &a.task_id,
                binding.queued_sequence,
                core.repository.event_head().await?,
                1,
            )
            .await?;
        let last = latest
            .last()
            .map_or(w.updated_at, |e| e.occurred_at.timestamp_millis());
        if now.saturating_sub(last) < interval
            || !core.pending_approvals(&a.task_id, 1).await?.is_empty()
        {
            continue;
        }
        let sequence = latest
            .last()
            .map_or(binding.queued_sequence, |e| e.sequence);
        return Ok(Some(Signal::Stalled {
            node: n.id.clone(),
            task: a.task_id.clone(),
            sequence,
        }));
    }
    Ok(None)
}
