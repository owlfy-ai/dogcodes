//! The Bot interprets the turn. Only Core can bind an intent to local resources.
use super::{intent::Intent, planner, project::BotProject, scheduler};
use crate::{Core, CoreError};
use agent_domain::WorkflowId;
use agent_protocol::workflow::{Access, Node, NodeKind, Plan};
use serde_json::{Value, json};

use super::directory::AgentEntry;

// Native auto modes retain the provider's own protection for exceptional
// operations. Never convert arbitrary tool text into an approval.
pub(super) fn worker_mode(
    provider: &str,
    catalog: &driver_api::PermissionCatalog,
    workspace_write: bool,
    devices: bool,
    full_access: bool,
) -> Option<String> {
    if full_access && let Some(mode) = catalog.most_permissive_mode() {
        return Some(mode);
    }
    let safe = |id: &str| {
        catalog.modes.iter().any(|m| {
            m.id == id
                && !m.dangerous
                && !m.unverified
                && !scheduler::requires_full_access(provider, id)
        })
    };
    if workspace_write {
        // UI probes may build and launch the app in their disposable copy.
        for id in [
            "auto",
            "guarded",
            "acceptEdits",
            "accept-edits",
            "edit",
            "onRequest",
            "yolo",
            "default",
            "off",
            "ask",
            "desktop-approvals",
            "promptUnmatched",
            "configured",
            "build",
        ] {
            if safe(id) {
                return Some(id.into());
            }
        }
        if !devices {
            return None;
        }
    }
    let mode = if devices {
        catalog.device_analysis_mode()
    } else {
        catalog.analysis_mode()
    };
    mode.ok().flatten().filter(|id| safe(id))
}

impl super::BotProfile {
    pub(super) fn assignment(
        &self,
        step: &super::intent::IntentNode,
    ) -> Option<&super::WorkerChoice> {
        if step.user_specified {
            return None;
        }
        step.specialty
            .and_then(|role| {
                self.assignments
                    .get(&super::AssignmentRole::Specialty(role))
            })
            .or_else(|| self.assignments.get(&step.kind.into()))
    }
}

impl AgentEntry {
    // An mN handle belongs to this exact account's catalog in this turn.
    pub(super) fn worker_model(&self, key: &str, thinking: Option<&str>) -> Option<&str> {
        let index = key
            .strip_prefix('m')?
            .parse::<usize>()
            .ok()?
            .checked_sub(1)?;
        let m = self.catalog.as_ref()?.models.get(index)?;
        (key == format!("m{}", index + 1)
            && m.unavailable_reason.is_none()
            && thinking.is_none_or(|id| m.thinking_options.iter().any(|t| t.id == id)))
        .then_some(&m.id)
    }
}

impl Core {
    pub(super) async fn validate_worker_choice(
        &self,
        executor: &agent_domain::ExecutorRef,
        model: Option<&str>,
        thinking: Option<&str>,
    ) -> Result<(), CoreError> {
        let bad = || super::invalid("worker model or effort unavailable");
        let Some(id) = model else {
            return if thinking.is_none() {
                Ok(())
            } else {
                Err(bad())
            };
        };
        if id.trim().is_empty()
            || id.len() > 256
            || self.redactor.redact(id).finding_count() > 0
            || thinking.is_some_and(|t| {
                t.trim().is_empty() || t.len() > 128 || self.redactor.redact(t).finding_count() > 0
            })
        {
            return Err(bad());
        }
        let catalog = self
            .cached_model_catalog(executor, Some(id), None, false)
            .await?;
        if !catalog.models.iter().any(|m| {
            m.id == id
                && m.unavailable_reason.is_none()
                && thinking.is_none_or(|t| m.thinking_options.iter().any(|v| v.id == t))
        }) {
            return Err(bad());
        }
        Ok(())
    }

    pub(super) async fn dispatch_bot_work(
        &self,
        text: &str,
        project: &BotProject,
        agents: &[AgentEntry],
        intent: Intent,
        delivery: (
            Option<super::tools::DeliveryRequest>,
            Option<agent_protocol::workflow::Supervision>,
            &super::BotProfile,
            Option<agent_protocol::workflow::Schedule>,
            &[agent_domain::PromptAttachment],
        ),
    ) -> Value {
        let Ok(intent) = planner::validate(intent, text, true) else {
            return json!({"error":"invalid_dispatch"});
        };
        let (delivery, supervision, profile, schedule, attachments) = delivery;
        let mut plan = match self
            .bind_dispatch(
                &intent,
                project,
                agents,
                delivery,
                profile,
                schedule.is_some(),
            )
            .await
        {
            Ok(plan) => plan,
            Err(error) => return error,
        };
        plan.schedule = schedule;
        plan.supervision = supervision.map(Box::new);
        plan.attachments = attachments.to_vec();
        let id = WorkflowId::new();
        if let Some(s) = &mut plan.supervision {
            for partner in &mut s.companions {
                partner.plan.attachments = attachments.to_vec();
                if let Some(child) = &mut partner.plan.supervision {
                    child.parent = Some(id.clone());
                }
            }
        }
        if scheduler::validate(&plan).is_err() {
            return json!({"error":"invalid_dispatch"});
        }

        let mut dispatch = json!({"id":id,"plan":plan});
        if let Some(directory) = project.preview() {
            dispatch["directory"] = json!(directory);
        }
        json!({"dispatch":dispatch})
    }

    pub(super) async fn bind_dispatch(
        &self,
        intent: &Intent,
        selected: &BotProject,
        agents: &[AgentEntry],
        delivery: Option<super::tools::DeliveryRequest>,
        profile: &super::BotProfile,
        recurring: bool,
    ) -> Result<Plan, Value> {
        let full_access = profile.full_access && !recurring;
        let project_id = &selected.id;
        let unavailable = || json!({"error":"unavailable"});
        let project = if let Some(preview) = selected.preview() {
            if recurring || super::folders::resolve(&preview.path).as_ref() != Some(&selected.root)
            {
                return Err(json!({"error":"project_required"}));
            }
            preview
        } else {
            self.repository
                .bootstrap()
                .await
                .map_err(|_| unavailable())?
                .projects
                .into_iter()
                .find(|p| {
                    &p.project_id == project_id
                        && p.stream_version == selected.version
                        && p.display_name != agent_domain::SCRATCH_PROJECT_NAME
                })
                .ok_or_else(|| json!({"error":"project_required"}))?
        };
        let candidates = self
            .available_execution_candidates()
            .await
            .map_err(|_| unavailable())?;
        let mut nodes = Vec::new();
        let routing = if intent
            .nodes
            .iter()
            .any(|n| n.agent == "auto" && profile.assignment(n).is_none())
        {
            Some(
                self.routing_pool(selected, agents, &candidates, profile.bot_id.as_deref())
                    .await,
            )
        } else {
            None
        };
        for step in &intent.nodes {
            // Explicit requests override saved role bindings. Only an unbound fallback
            // is ranked locally. Never transplant an mN key across different accounts.
            let assigned = profile.assignment(step);
            let (agent, automatic_model, evidence) = if let Some(choice) = assigned {
                let agent = agents
                    .iter()
                    .find(|a| a.executor == choice.executor)
                    .ok_or_else(|| json!({"error":"agent_required","role":step.kind}))?;
                (agent, choice.model.clone(), None)
            } else if step.agent == "auto" {
                let (agent, model, evidence) = routing
                    .as_ref()
                    .and_then(|pool| {
                        pool.pick(step, &nodes, delivery.is_some(), full_access, recurring)
                    })
                    .ok_or_else(|| json!({"error":"agent_required"}))?;
                (agent, model, Some(evidence))
            } else {
                (
                    agents
                        .iter()
                        .find(|a| a.key == step.agent)
                        .ok_or_else(|| json!({"error":"agent_required"}))?,
                    None,
                    None,
                )
            };
            let problem = || json!({"error":"agent_required","agent":agent.provider});
            let executor = &agent.executor;
            if !step.devices.is_subset(&agent.devices)
                || !candidates.contains(executor)
                || !agent.projects.contains(&selected.key)
                || !selected.temporary
                    && !self
                        .repository
                        .executor_matches_project_target(project_id, executor)
                        .await
                        .map_err(|_| unavailable())?
            {
                return Err(problem());
            }
            let write = matches!(step.kind, NodeKind::Implement | NodeKind::Test);
            let permissions = self
                .cached_permission_catalog(executor, None, false)
                .await
                .map_err(|_| problem())?;
            let mode = worker_mode(
                executor.provider_id.as_str(),
                &permissions,
                write || (delivery.is_some() && !step.devices.is_empty()),
                !step.devices.is_empty(),
                full_access,
            )
            .ok_or_else(problem)?;
            let access = if write {
                Access::Write
            } else if mode == "read-only" {
                Access::ReadOnly
            } else {
                Access::Supervised
            };
            let thinking = match assigned {
                Some(choice) => choice.thinking.clone(),
                None => step.thinking.clone(),
            };
            let model = if let Some(key) = step.model.as_ref().filter(|_| assigned.is_none()) {
                Some(
                    agent
                        .worker_model(key, thinking.as_deref())
                        .ok_or_else(problem)?
                        .to_owned(),
                )
            } else {
                automatic_model
            };
            self.validate_worker_choice(executor, model.as_deref(), thinking.as_deref())
                .await
                .map_err(|_| problem())?;
            nodes.push(Node {
                pinned: assigned.is_some() || step.user_specified,
                thinking,
                routing: evidence,
                devices: step.devices.clone(),
                id: step.id.clone(),
                kind: step.kind,
                specialty: step.specialty,
                executor: executor.clone(),
                instruction: step.instruction.clone(),
                permission_mode: mode,
                model,
                access,
                after: vec![],
                inputs: step.inputs.clone(),
            });
        }
        let independent = nodes.len() > 1 && nodes.iter().all(|n| n.inputs.is_empty());
        let writers = nodes.iter().filter(|n| n.access == Access::Write).count();
        let shadow_writer = writers == 1
            && project.target_id.is_none()
            && super::delivery::shadow::classify(std::path::Path::new(&project.path))
                .await
                .map_err(|reason| json!({"error":"delivery_unavailable","reason":reason}))?
                .is_some();
        let delivery = if writers > 1
            || (writers > 0 && selected.temporary)
            || shadow_writer
            || nodes.iter().any(|n| n.kind == NodeKind::Test)
            || delivery.is_some()
        {
            let request = delivery.unwrap_or_default();
            Some(
                super::delivery::policy_for(
                    &project,
                    request.candidates,
                    request.max_reworks,
                    &request.criteria,
                )
                .await
                .map_err(|reason| json!({"error":"delivery_unavailable","reason":reason}))?,
            )
        } else {
            None
        };
        let plan = Plan {
            schedule: None,
            bot_id: profile.bot_id.clone(),
            full_access,
            supervision: None,
            revision: 1,
            project_id: project.project_id,
            project_version: project.stream_version,
            target_id: project.target_id,
            parent_task_id: None,
            goal: intent.goal.clone(),
            deliverable: nodes.last().ok_or_else(unavailable)?.id.clone(),
            delivery,
            upstream: vec![],
            additional_deliverables: if independent {
                nodes[..nodes.len() - 1]
                    .iter()
                    .map(|n| n.id.clone())
                    .collect()
            } else {
                vec![]
            },
            max_parallel: 8,
            max_attempts: 5,
            nodes,
            memories: vec![],
            attachments: vec![],
        };
        scheduler::validate(&plan).map_err(|_| json!({"error":"invalid_dispatch"}))?;
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::worker_mode;
    use driver_api::permissions::{antigravity_acp, claude_for, codex, grok, zcode};
    #[test]
    fn execution_policy_is_native_and_opt_in() {
        for (provider, catalog, auto, full) in [
            ("codex", codex(), "default", "full-access"),
            (
                "claude-code",
                claude_for(true, true),
                "auto",
                "bypassPermissions",
            ),
            (
                "claude-code",
                claude_for(false, true),
                "acceptEdits",
                "bypassPermissions",
            ),
            ("grok", grok(), "auto", "always-approve"),
            ("zcode", zcode(), "guarded", "yolo"),
            (
                "antigravity",
                antigravity_acp(),
                "auto",
                "dangerously-skip-permissions",
            ),
            (
                "kimi",
                driver_api::PermissionCatalog::new(
                    "default",
                    &[
                        ("default", "", "", false),
                        ("auto", "", "", true),
                        ("yolo", "", "", false),
                    ],
                ),
                "yolo",
                "auto",
            ),
            (
                "kiro",
                driver_api::PermissionCatalog::new(
                    "off",
                    &[("off", "", "", false), ("on", "", "", true)],
                ),
                "off",
                "on",
            ),
        ] {
            assert_eq!(
                worker_mode(provider, &catalog, true, false, false).as_deref(),
                Some(auto)
            );
            assert_eq!(
                worker_mode(provider, &catalog, true, true, false).as_deref(),
                Some(auto)
            );
            assert_eq!(
                worker_mode(provider, &catalog, true, true, true).as_deref(),
                Some(full)
            );
        }
        assert_eq!(
            worker_mode("codex", &codex(), false, false, false).as_deref(),
            Some("read-only")
        );
        assert_eq!(
            worker_mode("codex", &codex(), false, true, false).as_deref(),
            Some("read-only")
        );
        assert_eq!(
            worker_mode("claude-code", &claude_for(true, false), true, false, true).as_deref(),
            Some("auto")
        );
    }
}
