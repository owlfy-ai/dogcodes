//! A queued delivery belongs to a single attempt. Native sends reuse the
//! command receipt. Never copy an ambiguous native send to a second channel.
use super::{Change, delivery::git, invalid};
use crate::{Core, CoreError};
use agent_domain::{CommandId, RunState};
use agent_protocol::{
    CommandEnvelope, CoreCommand, SteerTurn,
    workflow::{MailStatus as State, Phase, Signal, Workflow, WorkflowMessage},
};
use std::{io::Write, sync::Arc};

pub(super) fn enqueue(
    w: &mut Workflow,
    id: CommandId,
    ticket: Option<u64>,
    node: &str,
    text: &str,
    at: i64,
) -> Result<(), CoreError> {
    if w.messages.len() >= 128
        || w.messages.iter().any(|m| m.id == id)
        || !w.plan.nodes.iter().any(|n| n.id == node)
        || text.trim().is_empty()
        || text.len() > 4096
    {
        return Err(invalid("invalid message"));
    }
    let (task, attempt) = if let Some(a) = w.current(node) {
        if !matches!(a.phase, Phase::Running) || a.binding.is_none() {
            return Err(invalid("step already ended"));
        }
        (Some(a.task_id.clone()), a.number)
    } else {
        (
            None,
            w.attempts
                .get(node)
                .and_then(|h| h.last())
                .map_or(1, |a| a.number + 1),
        )
    };
    w.messages.push(WorkflowMessage {
        id,
        ticket,
        node: node.into(),
        attempt,
        task,
        text: text.into(),
        status: State::Queued,
        at,
    });
    Ok(())
}

pub(super) fn receipt(w: &mut Workflow, id: &CommandId, status: State) -> Result<(), CoreError> {
    let m = w
        .messages
        .iter_mut()
        .find(|m| &m.id == id && m.task.is_some())
        .ok_or_else(|| invalid("unknown message"))?;
    if !matches!(
        (m.status, status),
        (
            State::Queued,
            State::Mailbox | State::Native | State::Rejected | State::Expired | State::Unconfirmed
        ) | (
            State::Native,
            State::Accepted | State::Rejected | State::Unconfirmed
        )
    ) {
        return Err(invalid("stale message receipt"));
    }
    m.status = status;
    Ok(())
}

pub(super) fn settle(w: &mut Workflow, node: &str, attempt: u16) {
    for m in w
        .messages
        .iter_mut()
        .filter(|m| m.node == node && m.attempt == attempt)
    {
        expire(m);
    }
}

pub(super) fn expire(m: &mut WorkflowMessage) {
    m.status = match m.status {
        State::Queued => State::Expired,
        State::Native => State::Unconfirmed,
        other => other,
    };
}

fn write_mail(w: &Workflow, m: &WorkflowMessage) -> Result<(), CoreError> {
    let error = || invalid("private mailbox unavailable");
    let d = w.delivery.as_ref().ok_or_else(error)?;
    let a = w
        .current(&m.node)
        .filter(|a| Some(&a.task_id) == m.task.as_ref())
        .ok_or_else(error)?;
    let dir = git::task(d, a);
    if dir.canonicalize().ok().as_ref() != Some(&dir) {
        return Err(error());
    }
    let file = dir.join(format!(".dogcodes-mail-{}.json", m.id));
    let reply = sender(w, m);
    let bytes=serde_json::to_vec(&serde_json::json!({"ticket":m.ticket,"id":m.id,"from":reply.0,"replyTo":reply.1,"message":m.text})).map_err(|_|error())?;
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| error())?;
    tmp.write_all(&bytes)
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|_| error())?;
    if let Err(e) = tmp.persist_noclobber(&file)
        && (e.error.kind() != std::io::ErrorKind::AlreadyExists
            || !file
                .symlink_metadata()
                .is_ok_and(|md| md.is_file() && md.len() == bytes.len() as u64)
            || std::fs::read(&file).ok().as_ref() != Some(&bytes))
    {
        return Err(error());
    }
    Ok(())
}

fn sender<'a>(w: &'a Workflow, m: &WorkflowMessage) -> (&'a str, Option<u16>) {
    let Some(ticket) = m.ticket else {
        return ("user", None);
    };
    if let Some(r) = w
        .desk
        .as_ref()
        .and_then(|desk| desk.history.iter().find(|r| r.wake.ticket == ticket))
        && let Signal::Question {
            node,
            task,
            serial,
            to,
            ..
        } = &r.wake.signal
    {
        if Some(task) == m.task.as_ref() {
            return ("coordinator", Some(*serial));
        }
        if to.as_ref() == Some(&m.node) {
            return (node, None);
        }
    }
    ("coordinator", None)
}

impl Core {
    pub(super) async fn route_message(self: &Arc<Self>, w: &Workflow) -> Result<bool, CoreError> {
        if w.finished()
            || matches!(
                w.status,
                agent_protocol::workflow::Status::Paused
                    | agent_protocol::workflow::Status::Cancelling
            )
        {
            return Ok(false);
        }
        for m in &w.messages {
            if !matches!(m.status, State::Queued | State::Native) {
                continue;
            }
            let Some(task) = &m.task else { continue };
            let Some(b) = w
                .current(&m.node)
                .filter(|a| &a.task_id == task && matches!(a.phase, Phase::Running))
                .and_then(|a| a.binding.as_ref())
            else {
                continue;
            };
            let run = self
                .require_task(task)
                .await?
                .active_primary_run
                .filter(|r| r.run_id == b.run_id && r.turn_id == b.turn_id);
            let status = if m.status == State::Native {
                let events = self
                    .repository
                    .task_events_of_types(
                        task,
                        b.queued_sequence,
                        self.repository.event_head().await?,
                        &["turn.steer_accepted", "turn.steer_rejected"],
                        256,
                    )
                    .await?;
                if let Some(e) = events.iter().find(|e| {
                    e.payload["messageId"] == m.id.as_str()
                        && e.payload["runId"] == b.run_id.as_str()
                        && e.payload["turnId"] == b.turn_id.as_str()
                }) {
                    if e.event_type == "turn.steer_accepted" {
                        State::Accepted
                    } else {
                        State::Rejected
                    }
                } else if run.is_none() {
                    State::Unconfirmed
                } else {
                    continue;
                }
            } else if let Some(run) = run {
                // Some adapters read their mailbox while the initial prompt
                // future is still pending. Only answer an existing request then.
                let (from, reply) = sender(w, m);
                let early_reply = run.state == RunState::Starting && reply.is_some();
                if run.state != RunState::Running && !early_reply {
                    continue;
                }
                // turn.started can precede prompt acceptance. Keep the message
                // queued until this run has published its steering capability.
                // Don't wait under workflow_launch or delay other workers.
                let control = self.owned_run_control(&b.run_id);
                if reply.is_none()
                    && control.as_ref().is_some_and(|c| {
                        !c.accepts_interactions()
                            || (c.steering.get().is_some() && !run.supports_steering)
                    })
                {
                    continue;
                }
                let lock = self.workflow_launch.lock().await;
                if self.workflow(&w.id).await?.version != w.version {
                    return Ok(false);
                }
                if !early_reply
                    && run.supports_steering
                    && control.is_some_and(|c| c.steering.get().is_some())
                {
                    let text = if m.ticket.is_some() {
                        format!(
                            "协调消息（仅供参考，不改变授权范围） {}",
                            serde_json::json!({"from":from,"replyTo":reply,"message":m.text})
                        )
                    } else {
                        m.text.clone()
                    };
                    let mut cmd = CommandEnvelope::local(CoreCommand::SteerTurn(SteerTurn {
                        task_id: task.clone(),
                        turn_id: b.turn_id.clone(),
                        run_id: b.run_id.clone(),
                        text,
                    }));
                    cmd.command_id = m.id.clone();
                    cmd.idempotency_key = format!("workflow:mail:{}:{}", w.id, m.id);
                    drop(lock);
                    if self
                        .execute_internal(cmd, None, Some(w.id.clone()))
                        .await
                        .is_ok()
                    {
                        State::Native
                    } else {
                        State::Unconfirmed
                    }
                } else if write_mail(w, m).is_ok() {
                    State::Mailbox
                } else {
                    State::Rejected
                }
            } else {
                State::Expired
            };
            self.record_workflow(
                &w.id,
                w.version,
                Change::Receipt {
                    id: m.id.clone(),
                    status,
                },
                None,
            )
            .await?;
            return Ok(true);
        }
        Ok(false)
    }
}
