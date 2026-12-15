//! Derive metrics from durable receipts. Do not combine currencies or count
//! missing prices as zero. The native usage record covers worker turns only.
use crate::{Core, CoreError};
use agent_protocol::workflow::Workflow;
use serde_json::{Value, json};

impl Core {
    pub(super) async fn workflow_metrics(&self, w: &Workflow) -> Result<Value, CoreError> {
        let mut total = 0.0;
        let mut priced = 0;
        let mut attempts = 0;
        let mut switches = 0;
        let mut waits = vec![];
        let mut duplicates = 0;
        let mut approvals = 0;
        let head = self.repository.event_head().await?;
        for history in w.attempts.values() {
            for pair in history.windows(2) {
                if pair[0].executor != pair[1].executor {
                    switches += 1;
                }
            }
            for a in history {
                attempts += 1;
                let Some(b) = &a.binding else {
                    continue;
                };
                let mut queued = None;
                let mut started = None;
                let mut cost = None;
                let mut after = b.queued_sequence.saturating_sub(1);
                let end = a.terminal_sequence.unwrap_or(head);
                while after < end {
                    let events = self
                        .repository
                        .task_events_of_types(
                            &a.task_id,
                            after,
                            end,
                            &[
                                "turn.queued",
                                "driver.turn_started",
                                "turn.usage_recorded",
                                "approval.requested",
                            ],
                            128,
                        )
                        .await?;
                    let Some(last) = events.last() else { break };
                    after = last.sequence;
                    for ev in events {
                        if ev.payload["turnId"]
                            .as_str()
                            .is_some_and(|v| v != b.turn_id.as_str())
                        {
                            continue;
                        }
                        let at = ev.occurred_at.timestamp_millis();
                        match ev.event_type.as_str() {
                            "turn.queued" => {
                                if queued.replace(at).is_some() {
                                    duplicates += 1;
                                }
                            }
                            "driver.turn_started" => {
                                started.get_or_insert(at);
                            }
                            "turn.usage_recorded" if ev.payload["usage"]["partial"] == false => {
                                cost = ev.payload["usage"]["costUsd"].as_f64();
                            }
                            "approval.requested" => approvals += 1,
                            _ => {}
                        }
                    }
                }
                if let Some(value) = cost.filter(|c| c.is_finite() && *c >= 0.0) {
                    total += value;
                    priced += 1;
                }
                if let (Some(q), Some(s)) = (queued, started) {
                    waits.push((s - q).max(0));
                }
            }
        }
        Ok(
            json!({"attempts":attempts,"switches":switches,"priced":priced,"workerCostUsd":(priced>0).then_some(total),
           "waitMs":(!waits.is_empty()).then(||waits.iter().sum::<i64>()),"timed":waits.len(),"duplicates":duplicates,"approvals":approvals,
           "automatic":w.plan.nodes.iter().filter(|n|n.routing.is_some()).count()}),
        )
    }
}
