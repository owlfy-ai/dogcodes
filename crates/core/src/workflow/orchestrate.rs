//! The Bot interprets the turn. Only Core can bind an intent to local resources.
use super::{intent::Intent, planner, project::BotProject, scheduler};
use crate::Core;
use agent_domain::WorkflowId;
use agent_protocol::{
    ActorRef,
    workflow::{Access, Node, NodeKind, Plan},
};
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

impl Core {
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
        read_private_context: bool,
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

        // No history replay can enter here. Automatic execution is restricted
        // to native enforced read-only access and an explicitly scoped request.
        let auto = plan.schedule.is_none()
            && !plan.full_access
            && project.selected
            && !read_private_context
            && !plan.requires_devices()
            && plan.nodes.iter().all(|n| n.access == Access::ReadOnly)
            && !text.contains(['`', '“', '”', '"'])
            && super::intent::parse_intent(text).is_ok_and(|local| {
                local.nodes.len() == intent.nodes.len()
                    && local.nodes.iter().zip(&intent.nodes).all(|(a, b)| {
                        a.kind == b.kind
                            && agents.iter().any(|entry| {
                                entry.key == b.agent
                                    && (entry.provider == a.agent
                                        || entry
                                            .names
                                            .iter()
                                            .any(|n| n.eq_ignore_ascii_case(&a.agent)))
                            })
                            && a.model.is_none()
                            && b.model.is_none()
                    })
            });
        if auto
            && self
                .start_workflow(&id, ActorRef::LocalUser, plan.clone())
                .await
                .is_ok()
        {
            return json!({"started":id});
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
        let routing = if intent.nodes.iter().any(|n| n.agent == "auto") {
            Some(
                self.routing_pool(selected, agents, &candidates, profile.bot_id.as_deref())
                    .await,
            )
        } else {
            None
        };
        for step in &intent.nodes {
            let (agent, automatic_model, evidence) = if step.agent == "auto" {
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
            let model = if let Some(key) = &step.model {
                let chosen = agent
                    .catalog
                    .as_ref()
                    .and_then(|c| {
                        c.models
                            .iter()
                            .enumerate()
                            .find(|(i, _)| key == &format!("m{}", i + 1))
                            .map(|(_, m)| &m.id)
                    })
                    .ok_or_else(problem)?;
                if !self
                    .bot_models(agent)
                    .await
                    .is_some_and(|catalog| catalog.models.iter().any(|m| m.id == *chosen))
                {
                    return Err(problem());
                }
                Some(chosen.clone())
            } else {
                automatic_model
            };
            nodes.push(Node {
                pinned: evidence.is_none(),
                routing: evidence,
                devices: step.devices.clone(),
                id: step.id.clone(),
                kind: step.kind,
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
