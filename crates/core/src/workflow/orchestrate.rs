//! The Bot interprets the turn. Only Core can bind an intent to local resources.
use super::{intent::Intent, planner, project::ProjectResolution, scheduler};
use crate::Core;
use agent_domain::{ExecutorRef, ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef,
    workflow::{Access, Node, NodeKind, Plan},
};
use serde_json::{Value, json};

pub(super) const ROUTING: &str = r#"
You are also the orchestrator for DogCodes. Choose the response based on the current user message, in any language. The host can dispatch coding agents even though you have no tools.
For conversation, explanations, hypothetical examples, quotations, progress questions and follow-ups about existing results, answer normally as plain text. Never dispatch from previous messages, notes or reports.
For a request to have agents do work, including informal requests to inspect a product or find feature gaps, output ONLY this JSON object with no fences or prose:
{"dispatch":{"projectMention":null,"goal":"specific shared task","nodes":[{"id":"r1","kind":"research","agent":"claude","model":null,"instruction":"specific assignment","inputs":[]}]}}
Use the user's language for goal/instructions. projectMention is the exact product or project name verbatim in the current user input, including implicit product references, without suffixes. Use null if absent. Never invent a path, ID, permission or command. Use the provider identifiers claude, codex (GPT), gemini, kimi, grok, opencode, zcode, minimax-code, deepseek-harness, kiro, codebuddy or the requested provider. Use "choose" if unspecified. Use null for model unless the user specifies an exact model string. Preserve every named worker and the requested order.
Use 1 to 8 nodes in topological order. Unique short ASCII ids. Inputs are direct predecessor report ids. Kinds are research, propose, plan, evaluate, implement or review. For "both take a look" and independent inspections create one research node per worker with empty inputs. Independent proposals also have empty inputs. Do not add a synthesis turn unless requested. Otherwise the last node consumes all branches directly or indirectly. Only implement may edit files, at most once, and only for explicit edit requests. Never infer edits from asking what is missing or how to improve. Ask a concise clarification in plain text when necessary. Never include context secrets or prior conversation in assignments."#;

/// Distinguish the structured response from ordinary chat (including code
/// examples). No scanning embedded JSON or extracting commands from prose.
fn dispatch_intent(reply: &str, text: &str) -> Result<Option<Intent>, ()> {
    let raw = reply.trim();
    let raw = raw
        .strip_prefix("```json")
        .and_then(|v| v.strip_suffix("```"))
        .unwrap_or(raw)
        .trim();
    let Ok(mut value) = serde_json::from_str::<Value>(raw) else {
        return if raw.starts_with("{\"dispatch\"") {
            Err(())
        } else {
            Ok(None)
        };
    };
    if value.get("dispatch").is_none() {
        return Ok(None);
    }
    if value.as_object().is_none_or(|obj| obj.len() != 1) {
        return Err(());
    }
    planner::decode(&value["dispatch"].take().to_string(), text, true)
        .map(Some)
        .map_err(|_| ())
}

fn provider(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "claude" | "claude code" => "claude-code".into(),
        "gpt" | "chatgpt" => "codex".into(),
        "gemini" => "antigravity".into(),
        "minimax" => "minimax-code".into(),
        "deepseek" => "deepseek-harness".into(),
        _ => lower,
    }
}

impl Core {
    pub(super) async fn route_bot_reply(
        &self,
        reply: &str,
        text: &str,
        scope: Option<&ProjectId>,
        preferred: Option<&ExecutorRef>,
    ) -> Value {
        let intent = match dispatch_intent(reply, text) {
            Ok(None) => return json!({"text":self.redactor.redact(reply).text}),
            Ok(Some(intent)) if self.redactor.redact(reply).finding_count() == 0 => intent,
            _ => return json!({"error":"invalid_dispatch"}),
        };
        let project_id = match intent.project_mention.as_ref() {
            Some(name) => match self
                .resolve_mention(&ActorRef::LocalUser, name.clone())
                .await
            {
                Ok(ProjectResolution::Unique(id)) => id,
                Ok(ProjectResolution::Ambiguous(ids))
                    if scope.is_some_and(|id| ids.contains(id)) =>
                {
                    scope.unwrap().clone()
                }
                _ => return json!({"error":"project_required","mention":name}),
            },
            None => match scope {
                Some(id) => id.clone(),
                None => return json!({"error":"project_required"}),
            },
        };
        let plan = match self.bind_dispatch(&intent, &project_id, preferred).await {
            Ok(plan) => plan,
            Err(error) => return error,
        };
        let id = WorkflowId::new();
        // No history replay can enter here. Automatic execution is restricted
        // to native enforced read-only access and an explicitly scoped request.
        let auto = scope == Some(&project_id)
            && plan.nodes.iter().all(|n| n.access == Access::ReadOnly)
            && !text.contains(['`', '“', '”', '"'])
            && super::intent::parse_intent(text).is_ok_and(|local| {
                local.nodes.len() == intent.nodes.len()
                    && local.nodes.iter().zip(&intent.nodes).all(|(a, b)| {
                        a.kind == b.kind
                            && provider(&a.agent) == provider(&b.agent)
                            && a.model == b.model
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

    async fn bind_dispatch(
        &self,
        intent: &Intent,
        project_id: &ProjectId,
        preferred: Option<&ExecutorRef>,
    ) -> Result<Plan, Value> {
        let unavailable = || json!({"error":"unavailable"});
        let project = self
            .repository
            .bootstrap()
            .await
            .map_err(|_| unavailable())?
            .projects
            .into_iter()
            .find(|p| {
                &p.project_id == project_id && p.display_name != agent_domain::SCRATCH_PROJECT_NAME
            })
            .ok_or_else(|| json!({"error":"project_required"}))?;
        let mut candidates = vec![];
        for ex in self
            .available_execution_candidates()
            .await
            .map_err(|_| unavailable())?
        {
            if self
                .repository
                .executor_matches_project_target(project_id, &ex)
                .await
                .map_err(|_| unavailable())?
            {
                candidates.push(ex);
            }
        }
        let mut nodes = Vec::new();
        for step in &intent.nodes {
            let requested = provider(&step.agent);
            let problem =
                || json!({"error":"agent_required","agent":step.agent,"model":step.model});
            let matches: Vec<_> = candidates
                .iter()
                .filter(|e| requested == "choose" || e.provider_id.as_str() == requested)
                .collect();
            let executor = match matches.as_slice() {
                [single] => *single,
                _ => preferred
                    .filter(|p| matches.contains(p))
                    .or_else(|| {
                        let mut defaults = matches.iter().copied().filter(|e| {
                            requested == "choose" && e.provider_id.as_str() == "claude-code"
                        });
                        defaults.next().filter(|_| defaults.next().is_none())
                    })
                    .ok_or_else(problem)?,
            };
            let write = step.kind == NodeKind::Implement;
            let permissions = self
                .cached_permission_catalog(executor, None, false)
                .await
                .map_err(|_| problem())?;
            let mode = if write {
                ["default", "ask", "desktop-approvals", "configured", "build"]
                    .into_iter()
                    .find(|id| {
                        permissions
                            .modes
                            .iter()
                            .any(|m| m.id == *id && !m.dangerous)
                    })
                    .map(String::from)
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
            let gemini = step.agent.eq_ignore_ascii_case("gemini");
            let model = if gemini || step.model.is_some() {
                let catalog = self
                    .cached_model_catalog(executor, None, None, false)
                    .await
                    .map_err(|_| problem())?;
                let mut available = catalog.models.iter().filter(|m| {
                    m.unavailable_reason.is_none()
                        && (!gemini
                            || format!("{} {}", m.id, m.label)
                                .to_ascii_lowercase()
                                .contains("gemini"))
                        && step.model.as_ref().is_none_or(|s| {
                            m.id.eq_ignore_ascii_case(s) || m.label.eq_ignore_ascii_case(s)
                        })
                });
                let choice = available
                    .clone()
                    .find(|m| Some(&m.id) == catalog.default_model.as_ref())
                    .or_else(|| available.next())
                    .ok_or_else(problem)?;
                Some(choice.id.clone())
            } else {
                None
            };
            nodes.push(Node {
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
        let plan = Plan {
            revision: 1,
            project_id: project.project_id,
            project_version: project.stream_version,
            target_id: project.target_id,
            parent_task_id: None,
            goal: intent.goal.clone(),
            deliverable: nodes.last().ok_or_else(unavailable)?.id.clone(),
            additional_deliverables: if independent {
                nodes[..nodes.len() - 1]
                    .iter()
                    .map(|n| n.id.clone())
                    .collect()
            } else {
                vec![]
            },
            max_parallel: 8,
            max_attempts: 3,
            nodes,
            memories: vec![],
        };
        scheduler::validate(&plan).map_err(|_| json!({"error":"invalid_dispatch"}))?;
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_structured_current_turn_dispatches_can_propose_work() {
        let text = "钵钵虾的功能还有什么不完善的，claude和kimi都看一下";
        let reply = json!({"dispatch":{"projectMention":"钵钵虾","goal":"检查功能缺口","nodes":[
            {"id":"a","agent":"claude","kind":"research","instruction":"分析功能缺口","inputs":[]},
            {"id":"b","agent":"kimi","kind":"research","instruction":"独立检查","inputs":[]}
        ]}})
        .to_string();
        assert_eq!(
            dispatch_intent(&reply, text).unwrap().unwrap().nodes.len(),
            2
        );
        assert!(dispatch_intent(&reply, "别的产品").is_err());
        assert!(
            dispatch_intent(&format!("例如 {reply}"), text)
                .unwrap()
                .is_none()
        );
        assert!(dispatch_intent("普通聊天", text).unwrap().is_none());
    }
}
