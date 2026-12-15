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
        ),
        read_private_context: bool,
    ) -> Value {
        let Ok(intent) = planner::validate(intent, text, true) else {
            return json!({"error":"invalid_dispatch"});
        };
        let mut plan = match self
            .bind_dispatch(&intent, project, agents, delivery.0)
            .await
        {
            Ok(plan) => plan,
            Err(error) => return error,
        };
        plan.supervision = delivery.1.map(Box::new);
        let id = WorkflowId::new();
        if let Some(s) = &mut plan.supervision {
            for partner in &mut s.companions {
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
        let auto = project.selected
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
        json!({"dispatch":{"id":id,"plan":plan}})
    }

    pub(super) async fn bind_dispatch(
        &self,
        intent: &Intent,
        selected: &BotProject,
        agents: &[AgentEntry],
        delivery: Option<super::tools::DeliveryRequest>,
    ) -> Result<Plan, Value> {
        let project_id = &selected.id;
        let unavailable = || json!({"error":"unavailable"});
        let project = self
            .repository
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
            .ok_or_else(|| json!({"error":"project_required"}))?;
        let candidates = self
            .available_execution_candidates()
            .await
            .map_err(|_| unavailable())?;
        let mut nodes = Vec::new();
        for step in &intent.nodes {
            let agent = agents
                .iter()
                .find(|a| a.key == step.agent)
                .ok_or_else(|| json!({"error":"agent_required"}))?;
            let problem = || json!({"error":"agent_required","agent":agent.provider});
            let executor = &agent.executor;
            if !step.devices.is_subset(&agent.devices)
                || !candidates.contains(executor)
                || !self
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
            let mode = if write {
                [
                    "default",
                    "ask",
                    "desktop-approvals",
                    "promptUnmatched",
                    "configured",
                    "build",
                ]
                .into_iter()
                .find(|id| {
                    permissions
                        .modes
                        .iter()
                        .any(|m| m.id == *id && !m.dangerous)
                })
                .map(String::from)
            } else if !step.devices.is_empty() {
                permissions.device_analysis_mode().ok().flatten()
            } else {
                permissions.analysis_mode().ok().flatten()
            }
            .ok_or_else(problem)?;
            if driver_api::permissions::is_dangerous_mode_id(&mode) {
                return Err(problem());
            }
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
                None
            };
            nodes.push(Node {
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
        let delivery = if writers > 1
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
        };
        scheduler::validate(&plan).map_err(|_| json!({"error":"invalid_dispatch"}))?;
        Ok(plan)
    }
}
