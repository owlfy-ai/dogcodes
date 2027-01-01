//! Share only aggregate routing advice with the lead. Keep account identities, raw usage and historical prompts local.
use super::{
    directory::AgentEntry, intent::IntentNode, orchestrate::worker_mode, project::BotProject,
};
use crate::Core;
use agent_domain::ExecutorRef;
use agent_protocol::workflow::{Node, NodeKind, Phase, RouteEvidence};
use driver_api::{ModelCatalog, PermissionCatalog, QuotaSnapshot};
use std::{cmp::Reverse, time::Duration};
use tokio::time::timeout;

struct Sample {
    role: NodeKind,
    ok: bool,
    model: Option<String>,
    micros: Option<u64>,
}
struct Candidate<'a> {
    agent: &'a AgentEntry,
    permissions: PermissionCatalog,
    catalog: Option<ModelCatalog>,
    quota: Option<QuotaSnapshot>,
    active: u16,
    history: Vec<Sample>,
}
pub(super) struct Pool<'a>(Vec<Candidate<'a>>);

// Callers clamp to a finite non-negative range before rounding.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn remaining(q: &QuotaSnapshot, model: Option<&str>, now: i64) -> Option<u8> {
    if q.stale_after_unix_ms <= now {
        return None;
    }
    q.windows
        .iter()
        .filter(|w| {
            w.scope.as_deref().is_none_or(|s| Some(s) == model)
                && w.resets_at_unix.is_none_or(|t| t > now / 1000)
        })
        .filter_map(|w| w.used_percent.filter(|u| u.is_finite() && *u >= 0.0))
        .map(|used| (100.0 - used).clamp(0.0, 100.0).ceil() as u8)
        .min()
}

fn score(e: &RouteEvidence) -> i64 {
    let wins = i64::from(e.successes);
    let total = wins + i64::from(e.failures);
    // Smooth small samples. Unknown price stays neutral, never a free call.
    let price = e.mean_cost_micros.map_or(0, |m| {
        12 - i64::try_from((m / 25_000).min(36)).unwrap_or(36)
    });
    (wins + 1) * 100 / (total + 2)
        + i64::from(e.remaining_percent.unwrap_or(50)) / 2
        + price
        + 8 * i64::from(e.same_project)
        - i64::from(e.active) * 28
}

fn evidence(
    c: &Candidate<'_>,
    kind: NodeKind,
    model: Option<&str>,
    free: Option<u8>,
) -> RouteEvidence {
    let mut e = RouteEvidence {
        candidates: 0,
        active: c.active,
        successes: 0,
        failures: 0,
        remaining_percent: free,
        mean_cost_micros: None,
        same_project: !c.history.is_empty(),
    };
    let mut costs = 0u64;
    let mut priced = 0;
    for sample in &c.history {
        if sample.role != kind || (model.is_some() && sample.model.as_deref() != model) {
            continue;
        }
        if sample.ok {
            e.successes += 1;
        } else {
            e.failures += 1;
        }
        if let Some(cost) = sample.micros {
            costs = costs.saturating_add(cost);
            priced += 1;
        }
    }
    e.mean_cost_micros = costs.checked_div(priced);
    e
}
impl<'a> Pool<'a> {
    pub(super) fn advice(&self, key: &str, model: &str, full: bool) -> serde_json::Value {
        use NodeKind::{Evaluate, Implement, Plan, Propose, Research, Review, Test};
        let Some(c) = self.0.iter().find(|c| c.agent.key == key) else {
            return serde_json::Value::Null;
        };
        let free = c
            .quota
            .as_ref()
            .and_then(|q| remaining(q, Some(model), chrono::Utc::now().timestamp_millis()));
        let scores = [Research, Propose, Evaluate, Plan, Implement, Test, Review]
            .into_iter()
            .filter(|kind| {
                free != Some(0)
                    && worker_mode(
                        &c.agent.provider,
                        &c.permissions,
                        matches!(kind, Implement | Test),
                        false,
                        full,
                    )
                    .is_some()
            })
            .map(|kind| (kind, score(&evidence(c, kind, Some(model), free))))
            .collect::<std::collections::BTreeMap<_, _>>();
        serde_json::json!({"scores": scores, "remainingPercent":free, "active":c.active})
    }

    pub(super) fn pick(
        &self,
        step: &IntentNode,
        prior: &[Node],
        delivery: bool,
        full: bool,
        recurring: bool,
    ) -> Option<(&'a AgentEntry, Option<String>, RouteEvidence)> {
        if step.model.is_some() {
            return None;
        }
        let now = chrono::Utc::now().timestamp_millis();
        let write = matches!(step.kind, NodeKind::Implement | NodeKind::Test);
        let mut options = Vec::new();
        let mut count = 0u16;
        for c in &self.0 {
            if !step.devices.is_subset(&c.agent.devices)
                || worker_mode(
                    &c.agent.provider,
                    &c.permissions,
                    write || (delivery && !step.devices.is_empty()),
                    !step.devices.is_empty(),
                    full,
                )
                .is_none_or(|mode| recurring && mode != "read-only")
            {
                continue;
            }
            let mut models = vec![None];
            if let Some(cat) = &c.catalog
                && !cat.models.is_empty()
            {
                models = cat.models.iter().map(|m| Some(m.id.as_str())).collect();
                models.sort_by_key(|m| *m != cat.default_model.as_deref());
            }
            let mut eligible = false;
            for model in models {
                let free = c.quota.as_ref().and_then(|q| remaining(q, model, now));
                if free == Some(0) {
                    continue;
                }
                eligible = true;
                let e = evidence(c, step.kind, model, free);
                let mut rank = score(&e);
                for node in prior {
                    if node.executor.provider_id == c.agent.executor.provider_id {
                        if matches!(step.kind, NodeKind::Review | NodeKind::Test)
                            && node.kind == NodeKind::Implement
                        {
                            rank -= 65;
                        } else if node.inputs == step.inputs {
                            rank -= 35;
                        } else if step.inputs.contains(&node.id)
                            && node.executor == c.agent.executor
                        {
                            rank += 6;
                        }
                    }
                }
                options.push((rank, c.agent, model, e));
            }
            count += u16::from(eligible);
        }
        let (_, agent, model, mut e) = options.into_iter().min_by_key(|o| Reverse(o.0))?;
        e.candidates = count;
        Some((agent, model.map(str::to_owned), e))
    }
}

impl Core {
    pub(super) async fn routing_pool<'a>(
        &self,
        p: &BotProject,
        agents: &'a [AgentEntry],
        allowed: &[ExecutorRef],
        owner: Option<&str>,
    ) -> Pool<'a> {
        let eligible = agents
            .iter()
            .filter(|a| a.projects.contains(&p.key) && allowed.contains(&a.executor));
        let prepare = futures::future::join_all(eligible.map(|a| async move {
            let cap = Duration::from_millis(1800);
            // A cold CLI may serialize its permission and model probes. Permissions
            // are required for admission, unlike optional pricing and quota data.
            // When a cold probe runs past the normal window, join the existing
            // cache flight once more. Never infer access from an absent catalog.
            let (mode, models, quota) = tokio::join!(
                timeout(
                    Duration::from_secs(8),
                    self.cached_permission_catalog(&a.executor, None, false)
                ),
                timeout(cap, async {
                    if a.catalog.is_some() {
                        a.catalog.clone()
                    } else {
                        self.bot_models(a).await
                    }
                }),
                timeout(
                    cap,
                    self.quota_snapshots_for(None, a.executor.installation_id.as_deref())
                )
            );
            let permissions = match mode {
                Ok(result) => result.ok()?,
                Err(_) => timeout(
                    Duration::from_secs(8),
                    self.cached_permission_catalog(&a.executor, None, false),
                )
                .await
                .ok()?
                .ok()?,
            };
            let quota = quota
                .unwrap_or_default()
                .into_iter()
                .find(|q| {
                    q.provider_id == a.provider
                        && q.account_id == a.executor.account_id
                        && Some(q.installation_id.as_str()) == a.executor.installation_id.as_deref()
                })
                .and_then(|q| q.quota);
            Some(Candidate {
                agent: a,
                permissions,
                catalog: models.ok().flatten(),
                quota,
                active: 0,
                history: vec![],
            })
        }));
        let (prepared, workflows, snapshot) = tokio::join!(
            prepare,
            self.repository.workflows(false),
            self.repository.bootstrap()
        );
        let mut pool: Vec<_> = prepared.into_iter().flatten().collect();
        if let Ok(s) = snapshot {
            for run in s.active_runs {
                if let Some(c) = pool.iter_mut().find(|c| c.agent.executor == run.executor) {
                    c.active = c.active.saturating_add(1);
                }
            }
        }
        for w in workflows
            .unwrap_or_default()
            .iter()
            .filter(|w| w.plan.project_id == p.id && w.plan.bot_id.as_deref() == owner)
            .take(32)
        {
            for n in &w.plan.nodes {
                for a in w.attempts.get(&n.id).into_iter().flatten().rev() {
                    let Some(c) = pool
                        .iter_mut()
                        .find(|c| c.agent.executor == *a.executor.as_ref().unwrap_or(&n.executor))
                    else {
                        continue;
                    };
                    let ok = match &a.phase {
                        Phase::Succeeded { .. } => true,
                        Phase::Failed { reason, .. } if reason != "user_stopped" => false,
                        _ => continue,
                    };
                    if c.history.len() >= 24 {
                        continue;
                    }
                    let mut sample = Sample {
                        role: n.kind,
                        ok,
                        model: None,
                        micros: None,
                    };
                    if let (Some(b), Some(end)) = (&a.binding, a.terminal_sequence)
                        && let Ok(events) = self
                            .repository
                            .task_events_of_types(
                                &a.task_id,
                                b.queued_sequence,
                                end,
                                &["turn.usage_recorded"],
                                4,
                            )
                            .await
                        && let Some(ev) = events
                            .iter()
                            .find(|ev| ev.payload["turnId"] == b.turn_id.as_str())
                    {
                        let usage = &ev.payload["usage"];
                        sample.model = usage["models"][0].as_str().map(str::to_owned);
                        if usage["partial"] == false {
                            sample.micros = usage["costUsd"]
                                .as_f64()
                                .filter(|v| v.is_finite() && *v >= 0.0)
                                .and_then(|v| format!("{:.0}", v * 1_000_000.0).parse().ok());
                        }
                    }
                    c.history.push(sample);
                }
            }
        }
        Pool(pool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_protocol::workflow::Device;
    use driver_api::{ModelOption, QuotaWindow};

    fn entry(n: &Node) -> AgentEntry {
        AgentEntry {
            key: n.id.clone(),
            executor: n.executor.clone(),
            provider: n.executor.provider_id.to_string(),
            names: vec![],
            projects: vec![],
            devices: std::collections::BTreeSet::default(),
            catalog: None,
        }
    }

    fn candidate(a: &AgentEntry) -> Candidate<'_> {
        Candidate {
            agent: a,
            permissions: driver_api::permissions::codex(),
            catalog: None,
            quota: None,
            active: 0,
            history: vec![],
        }
    }

    #[test]
    fn assignment_priority_and_model_handles_are_scoped() {
        let mut profile = super::super::BotProfile::default();
        let nodes = super::super::tests::plan().nodes;
        let mut agent = entry(&nodes[0]);
        let mut model = ModelOption::new("actual", "Example");
        model.thinking_options.push(driver_api::ThinkingOption {
            id: "high".into(),
            label: "High".into(),
        });
        agent.catalog = Some(ModelCatalog {
            models: vec![model],
            default_model: None,
        });
        let mut task:IntentNode=serde_json::from_value(serde_json::json!({"id":"x","kind":"research","agent":"a1","model":"m1","thinking":"high","inputs":[],"instruction":"read"})).unwrap();
        assert!(profile.assignment(&task).is_none());
        assert_eq!(agent.worker_model("m1", Some("high")), Some("actual"));
        assert_eq!(agent.worker_model("m2", None), None);
        assert_eq!(agent.worker_model("m1", Some("low")), None);
        assert_eq!(entry(&nodes[1]).worker_model("m1", None), None);
        profile.assignments.insert(
            NodeKind::Research.into(),
            super::super::WorkerChoice {
                executor: nodes[1].executor.clone(),
                model: None,
                thinking: None,
            },
        );
        assert_eq!(
            profile.assignment(&task).unwrap().executor,
            nodes[1].executor
        );
        task.user_specified = true;
        assert!(profile.assignment(&task).is_none());
        task.user_specified = false;
        task.kind = NodeKind::Review;
        assert!(profile.assignment(&task).is_none());
    }

    #[test]
    fn specialties_round_trip_and_override_only_their_stage() {
        use super::super::{AssignmentRole, BotProfile, WorkerChoice};
        use agent_protocol::workflow::Specialty;
        let mut profile = BotProfile::default();
        let nodes = super::super::tests::plan().nodes;
        let choice = |i: usize| WorkerChoice {
            executor: nodes[i].executor.clone(),
            model: None,
            thinking: None,
        };
        profile
            .assignments
            .insert(NodeKind::Implement.into(), choice(1));
        profile
            .assignments
            .insert(AssignmentRole::Specialty(Specialty::Frontend), choice(2));
        let json = serde_json::to_value(&profile).unwrap();
        assert!(json["assignments"]["implement"].is_object());
        assert!(json["assignments"]["frontend"].is_object());
        let profile: BotProfile = serde_json::from_str(&json.to_string()).unwrap();
        let mut task: IntentNode = serde_json::from_value(serde_json::json!({
            "id":"ui","kind":"implement","specialty":"frontend","agent":"a1","inputs":[],"instruction":"UI"
        })).unwrap();
        assert_eq!(
            profile.assignment(&task).unwrap().executor,
            nodes[2].executor
        );
        task.user_specified = true;
        assert!(profile.assignment(&task).is_none());
        task.user_specified = false;
        task.specialty = Some(Specialty::Backend);
        assert_eq!(
            profile.assignment(&task).unwrap().executor,
            nodes[1].executor
        );
        task.specialty = None;
        assert_eq!(
            profile.assignment(&task).unwrap().executor,
            nodes[1].executor
        );
    }

    #[test]
    fn auto_testing_prefers_an_independent_available_provider() {
        let mut nodes = super::super::tests::plan().nodes;
        nodes[0].kind = NodeKind::Implement;
        let author = entry(&nodes[0]);
        let independent = entry(&nodes[1]);
        let step: IntentNode = serde_json::from_value(serde_json::json!({
            "id":"test","kind":"test","agent":"auto","instruction":"verify","inputs":["a"]
        }))
        .unwrap();
        let mut pool = Pool(vec![candidate(&author), candidate(&independent)]);
        let (chosen, _, evidence) = pool.pick(&step, &nodes[..1], true, false, false).unwrap();
        assert_eq!(evidence.candidates, 2);
        assert_eq!(chosen.key, independent.key);
        pool.0[1].permissions.modes.clear();
        let (chosen, _, evidence) = pool.pick(&step, &nodes[..1], true, false, false).unwrap();
        assert_eq!(evidence.candidates, 1);
        assert_eq!(chosen.key, author.key);
    }

    #[test]
    fn workload_cost_history_and_scoped_limits_influence_auto_only() {
        let nodes = super::super::tests::plan().nodes;
        let mut first = entry(&nodes[0]);
        first.devices.insert(Device::Phone);
        let second = entry(&nodes[1]);
        let mut pool = Pool(vec![candidate(&first), candidate(&second)]);
        let mut step:IntentNode=serde_json::from_value(serde_json::json!({"id":"test","kind":"propose","agent":"auto","instruction":"compare","inputs":[]})).unwrap();
        let choice = |p: &Pool<'_>, s: &IntentNode| {
            p.pick(s, &[], false, false, false)
                .map(|(a, m, e)| (a.key.clone(), m, e))
        };
        assert_eq!(choice(&pool, &step).unwrap().0, first.key);
        let advice = pool.advice(&first.key, "example", false);
        assert!(advice["scores"]["propose"].is_number());
        assert_eq!(advice["active"], 0);
        assert!(advice.get("executor").is_none());
        assert!(pool.advice("missing", "example", false).is_null());
        pool.0[0].active = 2;
        assert!(
            pool.advice(&first.key, "example", false)["scores"]["propose"].as_i64()
                < advice["scores"]["propose"].as_i64()
        );
        assert_eq!(choice(&pool, &step).unwrap().0, second.key);
        step.devices.insert(Device::Phone);
        assert_eq!(choice(&pool, &step).unwrap().0, first.key);
        step.devices.clear();
        pool.0[0].active = 0;
        for (c, price) in pool.0.iter_mut().zip([1_000_000, 25_000]) {
            c.history.push(Sample {
                role: step.kind,
                ok: true,
                model: None,
                micros: Some(price),
            });
        }
        assert_eq!(choice(&pool, &step).unwrap().0, second.key);
        for _ in 0..5 {
            pool.0[1].history.push(Sample {
                role: step.kind,
                ok: false,
                model: None,
                micros: None,
            });
        }
        assert_eq!(choice(&pool, &step).unwrap().0, first.key);
        pool.0[0].catalog = Some(ModelCatalog {
            models: vec![
                ModelOption::new("busy", "Busy"),
                ModelOption::new("free", "Free"),
            ],
            default_model: Some("busy".into()),
        });
        let mut q = QuotaSnapshot {
            stale_after_unix_ms: i64::MAX,
            windows: vec![QuotaWindow {
                scope: Some("busy".into()),
                id: "primary".into(),
                window_minutes: 60,
                used_percent: Some(100.0),
                resets_at_unix: None,
            }],
            ..Default::default()
        };
        pool.0[0].quota = Some(q.clone());
        assert_eq!(choice(&pool, &step).unwrap().1.as_deref(), Some("free"));
        q.windows[0].scope = None;
        pool.0[0].quota = Some(q.clone());
        assert_eq!(choice(&pool, &step).unwrap().0, second.key);
        q.stale_after_unix_ms = 1;
        assert_eq!(remaining(&q, None, 2), None);
        step.model = Some("m1".into());
        assert!(choice(&pool, &step).is_none());
    }
}
