//! Private, provider-neutral worker mailbox. Only task-local data files.
//! The attempt supplies the sender identity. No path or command from a letter
//! is used for routing. A committed receipt is replayable after a crash.
use super::{Result, invalid, valid};
use crate::{Core, workflow::delivery::git};
use agent_protocol::workflow::{Action, Attempt, Delivery, Desk, Signal, Workflow};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Letter {
    text: String,
}

fn materialize(dir: &Path, desk: &Desk, node: &str, a: &Attempt) -> Result<u16> {
    let mut serial = 1u16;
    for r in &desk.history {
        if r.decision.action == Action::AskUser {
            continue;
        }
        let Some(body) = r.decision.messages.get(node) else {
            continue;
        };
        let answer = match &r.wake.signal {
            Signal::Question {
                task, serial: s, ..
            } if task == &a.task_id => {
                serial = s + 1;
                Some(*s)
            }
            _ => None,
        };
        let file = dir.join(format!(".dogcodes-mail-{}.json", r.wake.ticket));
        if file.symlink_metadata().is_ok() {
            continue;
        }
        let msg = serde_json::json!({"ticket":r.wake.ticket,"replyTo":answer,"message":body});
        let mut tmp =
            tempfile::NamedTempFile::new_in(dir).map_err(|_| invalid("mailbox unavailable"))?;
        serde_json::to_writer(&mut tmp, &msg).map_err(|_| invalid("mailbox write failed"))?;
        if let Err(e) = tmp.persist_noclobber(file)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(invalid("mailbox delivery failed"));
        }
    }
    Ok(serial)
}

fn exchange(d: &Delivery, desk: &Desk, node: &str, a: &Attempt) -> Result<Option<Signal>> {
    let path = git::task(d, a);
    if path.canonicalize().ok().as_ref() != Some(&path) {
        return Err(invalid("invalid task workspace"));
    }
    let serial = materialize(&path, desk, node, a)?;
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
        node: node.into(),
        task: a.task_id.clone(),
        serial,
        text: letter.text,
    }))
}

pub(super) async fn poll(core: &Core, w: &Workflow, now: i64) -> Result<Option<Signal>> {
    let (Some(d), Some(desk), Some(policy)) = (&w.delivery, &w.desk, &w.plan.supervision) else {
        return Ok(None);
    };
    for n in &w.plan.nodes {
        let Some(a) = w.current(&n.id).filter(|a| a.phase.active()) else {
            continue;
        };
        let Some(binding) = &a.binding else { continue };
        if let Some(mut signal) = exchange(d, desk, &n.id, a)? {
            if let Signal::Question { text, .. } = &mut signal {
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
