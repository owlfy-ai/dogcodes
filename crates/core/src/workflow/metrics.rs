//! Derive metrics from durable receipts. Do not combine currencies or count
//! missing prices as zero. Report observed turns separately by role.
use crate::{Core, CoreError};
use agent_protocol::workflow::{MailStatus, Phase, Status, Workflow};
use serde_json::{Value, json};

fn observed(rows: &[Value]) -> Value {
    let mut out = json!({"receipts":rows.len()});
    for field in [
        "inputTokens",
        "outputTokens",
        "cacheReadTokens",
        "cacheWriteTokens",
        "requestCount",
    ] {
        let mut values = rows
            .iter()
            .filter_map(|r| r["usage"][field].as_u64())
            .peekable();
        if values.peek().is_some() {
            out[field] = json!(values.fold(0u64, u64::saturating_add));
        }
    }
    out["completeTokenReceipts"] = json!(
        rows.iter()
            .filter(|r| r["usage"]["inputTokens"].is_u64()
                && r["usage"]["outputTokens"].is_u64()
                && r["usage"]["partial"] == false
                && r["usage"]["completeness"] == "complete")
            .count()
    );
    out
}

impl Core {
    pub(super) async fn workflow_metrics(&self, w: &Workflow) -> Result<Value, CoreError> {
        let lead = self
            .repository
            .workflow_lead_usage(w.plan.bot_id.as_deref(), &w.id)
            .await?;
        let mut workers = vec![];
        let mut total = 0.0;
        let mut priced = 0;
        let mut attempts = 0;
        let mut switches = 0;
        let mut first: Option<i64> = None;
        let mut waits = vec![];
        let mut duplicates = 0;
        let mut approvals = 0;
        let head = self.repository.event_head().await?;
        for (node, history) in &w.attempts {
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
                let mut usage = Value::Null;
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
                                first = Some(first.map_or(at, |v| v.min(at)));
                                if queued.replace(at).is_some() {
                                    duplicates += 1;
                                }
                            }
                            "driver.turn_started" => {
                                started.get_or_insert(at);
                            }
                            "turn.usage_recorded" => usage = ev.payload["usage"].clone(),
                            "approval.requested" => approvals += 1,
                            _ => {}
                        }
                    }
                }
                let cost = usage["costUsd"]
                    .as_f64()
                    .filter(|_| usage["partial"] == false);
                workers.push(json!({"node":node,"attempt":a.number,"usage":usage}));
                if let Some(value) = cost.filter(|c| c.is_finite() && *c >= 0.0) {
                    total += value;
                    priced += 1;
                }
                if let (Some(q), Some(s)) = (queued, started) {
                    waits.push((s - q).max(0));
                }
            }
        }
        let mut restored = 0;
        let mut quota_failures = 0;
        let mut stopped_restarts = 0;
        for history in w.attempts.values() {
            for attempt in history {
                restored += usize::from(attempt.resume_tree.is_some());
                if matches!(&attempt.phase, Phase::Failed {reason, ..} if reason == "quota_exhausted")
                {
                    quota_failures += 1;
                }
            }
            for pair in history.windows(2) {
                if matches!(&pair[0].phase, Phase::Failed {reason, ..} if reason == "user_stopped")
                {
                    stopped_restarts += 1;
                }
            }
        }
        let mut coordinator_switches = 0;
        if let (Some(policy), Some(desk)) = (&w.plan.supervision, &w.desk) {
            let mut previous = &policy.executor;
            for receipt in &desk.history {
                let current = receipt
                    .wake
                    .coordinator
                    .as_ref()
                    .unwrap_or(&policy.executor);
                if current != previous {
                    coordinator_switches += 1;
                }
                previous = current;
            }
        }
        // Report-only workflows and competing candidates have no single integrated head.
        let verified = w.plan.delivery.as_ref().filter(|p| !p.candidates).map(|p| {
            w.status == Status::Completed
                && w.delivery.as_ref().is_some_and(|d| {
                    d.ready
                        && !d.checking
                        && d.issue.is_none()
                        && d.head != p.base
                        && !p.checks.is_empty()
                        && super::delivery::passed(p, d, &w.plan)
                        && (w.plan.supervision.is_none()
                            || w.desk.as_ref().and_then(|s| s.approved.as_ref()) == Some(&d.head))
                })
        });
        let unresolved = w
            .messages
            .iter()
            .filter(|m| {
                m.ticket.is_none()
                    && matches!(
                        m.status,
                        MailStatus::Expired | MailStatus::Rejected | MailStatus::Unconfirmed
                    )
            })
            .count();
        Ok(
            json!({"leadObserved":observed(&lead),"workerObserved":observed(&workers),"coordinationReceipts":lead.iter().filter(|r|r["phase"]=="coordination").count(),"executionMs":first.map(|start|(w.updated_at-start).max(0)),"leadUsage":lead,"workerUsage":workers,"attempts":attempts,"switches":switches,"priced":priced,"workerCostUsd":(priced>0).then_some(total),
           "waitMs":(!waits.is_empty()).then(||waits.iter().sum::<i64>()),"timed":waits.len(),"duplicates":duplicates,"approvals":approvals,
           "verified":verified, "coordinatorSwitches":coordinator_switches, "restoredAttempts":restored,
           "quotaFailures":quota_failures, "retriesAfterStopIncludingManual":stopped_restarts,
           "unconfirmedInstructions":unresolved, "reworks":w.delivery.as_ref().map(|d|d.round.saturating_sub(1)),
           "automatic":w.plan.nodes.iter().filter(|n|n.routing.is_some()).count()}),
        )
    }
}

#[test]
fn missing_receipts_are_not_free_and_cache_is_separate() {
    let out = observed(&[
        json!({"usage":{"inputTokens":80,"cacheReadTokens":50,"outputTokens":12,"partial":false,"completeness":"complete"}}),
        json!({"usage":null}),
    ]);
    assert_eq!(out["receipts"], 2);
    assert_eq!(out["completeTokenReceipts"], 1);
    assert_eq!(out["inputTokens"], 80);
    assert_eq!(out["cacheReadTokens"], 50);
    assert!(out["cacheWriteTokens"].is_null());
}
