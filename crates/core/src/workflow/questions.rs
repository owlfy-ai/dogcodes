//! Native questions only. Command approvals remain on the approval surface.
//! approval.resolved is the sole durable copy of the answer. A claim without a
//! receipt means delivery is uncertain, so it must never be replayed.
use super::{Attempt, Phase, Status, Workflow, invalid};
use crate::{AppendRequest, Core, CoreError};
use agent_domain::{CommandId, WorkflowId};
use agent_protocol::{
    CommandEnvelope, CoreCommand, EventEnvelope, NewEvent, RespondToApproval, StreamRef, StreamType,
};
use serde_json::{Value, json};
use std::sync::Arc;

struct Question {
    id: String,
    sequence: u64,
    form: Value,
    state: &'static str,
    resolved: Option<EventEnvelope>,
}

fn project(rows: &mut Vec<Question>, e: EventEnvelope, id: &WorkflowId) {
    let p = &e.payload;
    let Some(key) = p["approvalId"].as_str() else {
        return;
    };
    if e.event_type == "approval.requested" {
        for q in rows
            .iter_mut()
            .filter(|q| q.id == key && matches!(q.state, "pending" | "queued"))
        {
            q.state = "expired";
        }
        if p["toolName"] == "user_question" && p["question"].is_object() {
            rows.push(Question {
                id: key.into(),
                sequence: e.sequence,
                form: p["question"].clone(),
                state: "pending",
                resolved: None,
            });
        }
        return;
    }
    let Some(q) = rows.iter_mut().rev().find(|q| {
        q.id == key
            && (e.event_type == "approval.expired" || p["requestedAtSequence"] == q.sequence)
    }) else {
        return;
    };
    if e.event_type == "approval.expired" {
        if matches!(q.state, "pending" | "queued") {
            q.state = "expired";
        }
        return;
    }
    if e.event_type.starts_with("approval.delivery_")
        && q.resolved
            .as_ref()
            .is_none_or(|r| r.causation_id.as_deref() != p["commandId"].as_str())
    {
        return;
    }
    match e.event_type.as_str() {
        "approval.resolved" if q.state == "pending" => {
            q.state = if p["workerWorkflowId"] == id.as_str() {
                "queued"
            } else {
                "unknown"
            };
            q.resolved = Some(e);
        }
        "approval.delivery_started" if q.state == "queued" => q.state = "unknown",
        "approval.delivery_sent" => q.state = "sent",
        "approval.delivery_failed" => q.state = "failed",
        _ => {}
    }
}

impl Core {
    async fn question_log(&self, w: &Workflow, a: &Attempt) -> Result<Vec<Question>, CoreError> {
        let mut rows = vec![];
        let Some(b) = &a.binding else { return Ok(rows) };
        let head = self.repository.event_head().await?;
        let mut after = b.queued_sequence;
        while after < head {
            let events = self
                .repository
                .task_events_of_types(
                    &a.task_id,
                    after,
                    head,
                    &[
                        "approval.requested",
                        "approval.expired",
                        "approval.resolved",
                        "approval.delivery_started",
                        "approval.delivery_sent",
                        "approval.delivery_failed",
                    ],
                    128,
                )
                .await?;
            let Some(last) = events.last() else { break };
            after = last.sequence;
            for e in events {
                if e.payload["turnId"] == b.turn_id.as_str() {
                    project(&mut rows, e, &w.id);
                }
            }
        }
        Ok(rows)
    }

    pub(super) async fn worker_questions(&self, w: &Workflow) -> Result<Value, CoreError> {
        let mut out = vec![];
        for n in &w.plan.nodes {
            let Some(a) = w.current(&n.id) else { continue };
            let Some(b) = &a.binding else { continue };
            for q in self.question_log(w, a).await? {
                let mut state = q.state;
                if matches!(state, "pending" | "queued")
                    && (!matches!(a.phase, Phase::Running)
                        || w.finished()
                        || w.status == Status::Cancelling)
                {
                    state = "expired";
                }
                let title = q.form["title"]
                    .as_str()
                    .filter(|t| !t.starts_with("backendText."))
                    .or_else(|| {
                        q.form["schema"]["properties"]
                            .as_object()?
                            .values()
                            .find_map(|v| {
                                v["title"]
                                    .as_str()
                                    .filter(|s| !s.starts_with("backendText."))
                            })
                    })
                    .unwrap_or("");
                out.push(json!({"node":n.id,"attempt":a.number,"provider":a.executor.as_ref().unwrap_or(&n.executor).provider_id,
                    "taskId":a.task_id,"turnId":b.turn_id,"approvalId":q.id,"requestedAtSequence":q.sequence,
                    "state":state,"title":title,"form":(state=="pending").then_some(&q.form)}));
            }
        }
        out.sort_by_key(|v| v["requestedAtSequence"].as_u64());
        Ok(Value::Array(out))
    }

    pub(super) async fn answer_worker(
        self: &Arc<Self>,
        id: &WorkflowId,
        node: &str,
        attempt: u16,
        response: RespondToApproval,
    ) -> Result<(), CoreError> {
        let _order = self.workflow_launch.lock().await;
        let w = self.workflow(id).await?;
        let Some(a) = w.current(node) else {
            return Err(invalid("unknown worker"));
        };
        if w.status != Status::Active
            || a.number != attempt
            || !matches!(a.phase, Phase::Running)
            || a.task_id != response.task_id
            || a.binding.as_ref().is_none_or(|b| {
                b.turn_id != response.turn_id || b.queued_sequence >= response.requested_at_sequence
            })
            || response.answer.is_none()
            || !response.option_id.is_empty()
            || !self.workflow_may_launch(id, &a.task_id).await
        {
            return Err(invalid("inactive worker question"));
        }
        let task = self.require_task(&a.task_id).await?;
        let mut env = CommandEnvelope::local(CoreCommand::RespondToApproval(response));
        env.expected_stream_version = Some(task.stream_version);
        // Native validation checks pending sequence, form, ownership and live turn.
        Box::pin(self.execute_internal(env, None, Some(id.clone()))).await?;
        Ok(())
    }

    pub(super) async fn resume_worker_answers(
        self: &Arc<Self>,
        w: &Workflow,
    ) -> Result<(), CoreError> {
        for n in &w.plan.nodes {
            let Some(a) = w
                .current(&n.id)
                .filter(|a| matches!(a.phase, Phase::Running))
            else {
                continue;
            };
            let Some(b) = &a.binding else { continue };
            if !self.repository.may_have_worker_answers(&a.task_id).await? {
                continue;
            }
            // Fence the read: replacement, expiry or a competing claim changes
            // the task version, causing append to fail and the next pass to reread.
            let task = self.require_task(&a.task_id).await?;
            let Some(active) = task
                .active_primary_run
                .filter(|r| r.turn_id == b.turn_id && r.run_id == b.run_id)
            else {
                continue;
            };
            if self
                .owned_run_control(&active.run_id)
                .is_none_or(|c| !c.accepts_interactions())
            {
                continue;
            }
            for q in self
                .question_log(w, a)
                .await?
                .into_iter()
                .filter(|q| q.state == "queued")
            {
                let Some(e) = q.resolved else { continue };
                let Some(operation) = e
                    .causation_id
                    .as_deref()
                    .and_then(|s| CommandId::parse(s).ok())
                else {
                    continue;
                };
                let command = RespondToApproval {
                    task_id: a.task_id.clone(),
                    turn_id: b.turn_id.clone(),
                    approval_id: q.id,
                    requested_at_sequence: q.sequence,
                    answer: Some(
                        serde_json::from_value(e.payload["answer"].clone())
                            .map_err(|_| invalid("invalid stored answer"))?,
                    ),
                    option_id: String::new(),
                };
                let _order = self.workflow_launch.lock().await;
                let now = self.workflow(&w.id).await?;
                if now.version != w.version
                    || now.status != Status::Active
                    || !self.workflow_may_launch(&w.id, &a.task_id).await
                {
                    return Ok(());
                }
                let event = NewEvent::hub(
                    StreamRef {
                        stream_type: StreamType::Task,
                        stream_id: a.task_id.to_string(),
                    },
                    "approval.delivery_started",
                    json!({"taskId":a.task_id,"turnId":b.turn_id,"approvalId":command.approval_id,"requestedAtSequence":q.sequence,"commandId":operation}),
                );
                let result = self
                    .repository
                    .append(AppendRequest {
                        command_id: CommandId::new(),
                        idempotency_key: format!("workflow:question:{operation}"),
                        request_fingerprint: Some(operation.to_string()),
                        expected_stream_version: Some(task.stream_version),
                        events: vec![event],
                        artifacts: vec![],
                    })
                    .await?;
                if !result.duplicate {
                    self.publish(&result.events);
                    let core = Arc::clone(self);
                    let turn = b.turn_id.clone();
                    tokio::spawn(async move {
                        core.deliver_approval_response(command, Some(turn), operation)
                            .await;
                    });
                }
                break;
            }
        }
        Ok(())
    }
}
