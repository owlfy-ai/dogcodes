//! One explicit text-only call can draft a graph. The model never sees the
//! registry, project files, prior reports or memory, and has no dispatch API.
use super::{intent::Intent, invalid};
use crate::{
    Core, CoreError,
    commit_summary::{TextPurpose, run_text_session},
};
use agent_domain::ExecutorRef;
use agent_protocol::workflow::NodeKind;
use std::collections::BTreeSet;

const CONTRACT: &str = r#"Translate one user request into a workflow proposal, without doing any of the work. Return ONLY compact JSON (no markdown), exactly:
{"projectMention":null,"goal":"...","nodes":[{"id":"n1","kind":"research","agent":"claude","model":null,"instruction":"...","inputs":[]}]}
Use the user's language. projectMention is the exact project name in the request, or null. Use 1 to 8 nodes, sorted topologically. id is unique ASCII. kind is research, propose, evaluate, plan, implement, test or review. The inputs array lists the direct prerequisite node IDs whose reports this step needs. For independent inspections or proposals, use one node per agent with empty inputs and no extra synthesis turn. In all other cases every branch must lead to the last node. Preserve explicit agents, parallelism, sequence, negative instructions and stopping points. Use claude for Claude, codex for GPT, gemini for Gemini, kimi for Kimi, otherwise the requested provider name or "choose". Copy any explicitly requested model string verbatim into model. Do not pick a model otherwise. Only implement and test edit code, only if explicitly authorized. Split parallel feature development by owner. Test nodes consume all implementation results, then review the integrated result. Never invent authorization, host, project, external commands or permission settings. If unclear or not a workflow, return {}. The following is a JSON string containing the request.
"#;

impl Core {
    pub(super) async fn propose_intent(
        &self,
        executor: ExecutorRef,
        model: Option<&str>,
        text: &str,
        allow_write: bool,
    ) -> Result<Intent, CoreError> {
        if text.trim().is_empty()
            || text.len() > 8192
            || self.redactor.redact(text).finding_count() > 0
        {
            return Err(invalid("invalid or sensitive planner input"));
        }
        let execution = self.admit_execution(&executor).await?.execution();
        if !execution.driver.supports_tool_free_session() {
            return Err(invalid("planner requires a tool-free session"));
        }
        let policy = if allow_write {
            "One explicit editing step may be proposed."
        } else {
            "No editing steps allowed."
        };
        let request = serde_json::to_string(text).map_err(|_| invalid("invalid planner input"))?;
        let output = run_text_session(
            execution.driver,
            format!("{policy}\n{CONTRACT}{request}"),
            model,
            Some(execution.auxiliary_activity.lease(None)),
            TextPurpose::Workflow,
        )
        .await
        .map_err(CoreError::CapabilityUnavailable)?;
        if self.redactor.redact(&output).finding_count() > 0 {
            return Err(invalid("sensitive planner output"));
        }
        decode(&output, text, allow_write)
    }
}

pub(super) fn decode(output: &str, text: &str, allow_write: bool) -> Result<Intent, CoreError> {
    let bad = || invalid("invalid workflow proposal");
    let draft: Intent = serde_json::from_str(output).map_err(|_| bad())?;
    if draft
        .nodes
        .iter()
        .filter_map(|n| n.model.as_deref())
        .any(|name| !text.contains(name))
    {
        return Err(bad());
    }
    validate(draft, text, allow_write)
}

// The Bot supplies model references from a tool result, never arbitrary model IDs.
// The legacy planner above must still quote the model name verbatim.
pub(super) fn validate(draft: Intent, text: &str, allow_write: bool) -> Result<Intent, CoreError> {
    let bad = || invalid("invalid workflow proposal");
    if !(1..=8).contains(&draft.nodes.len())
        || draft.goal.trim().is_empty()
        || draft
            .project_mention
            .as_ref()
            .is_some_and(|name| name.trim().is_empty() || !text.contains(name))
    {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut leaves = BTreeSet::new();

    for node in &draft.nodes {
        if node.id.is_empty()
            || node.id.len() > 64
            || !node
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            || node.agent.trim().is_empty()
            || node.agent.len() > 64
            || node.instruction.trim().is_empty()
            || node
                .model
                .as_ref()
                .is_some_and(|name| name.trim().is_empty())
            || node.inputs.iter().collect::<BTreeSet<_>>().len() != node.inputs.len()
            || node.inputs.iter().any(|id| !seen.contains(id))
            || !seen.insert(&node.id)
        {
            return Err(bad());
        }
        if matches!(node.kind, NodeKind::Implement | NodeKind::Test)
            && (!allow_write
                || [
                    "不要改",
                    "不改",
                    "只出方案",
                    "不写",
                    "禁止修改",
                    "禁止改",
                    "禁止写",
                    "不要写",
                    "只读",
                    "do not edit",
                    "read-only",
                ]
                .iter()
                .any(|w| text.to_lowercase().contains(w)))
        {
            return Err(bad());
        }
        for id in &node.inputs {
            leaves.remove(id);
        }
        leaves.insert(&node.id);
    }
    let independent = draft.nodes.iter().all(|node| {
        node.inputs.is_empty()
            && matches!(
                node.kind,
                NodeKind::Research | NodeKind::Propose | NodeKind::Implement
            )
    });
    if leaves.len() != 1 && !independent {
        return Err(bad());
    }
    Ok(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn proposal_cannot_choose_project_model_permissions_or_edit_without_consent() {
        let raw = json!({"goal":"订单","projectMention":"钵钵虾","nodes":[{"id":"n1","kind":"implement","instruction":"订单","agent":"gemini","model":"Neon","inputs":[]}]});
        let prompt = "在钵钵虾用 Neon 实现";
        assert!(decode(&raw.to_string(), prompt, true).is_ok());
        assert!(decode(&raw.to_string(), prompt, false).is_err());
        for input in ["钵钵虾", "Neon", "钵钵虾 Neon 只出方案"] {
            assert!(decode(&raw.to_string(), input, true).is_err());
        }
        let mut illegal = raw;
        illegal["nodes"][0]["permissionMode"] = json!("full-access");
        assert!(decode(&illegal.to_string(), prompt, true).is_err());
    }
    #[test]
    fn draft_requires_ordered_connected_graph() {
        let mut raw = json!({"goal":"研究","nodes":[{"id":"a","kind":"research","instruction":"A","agent":"claude","inputs":[]},{"id":"b","kind":"plan","instruction":"B","agent":"codex","inputs":["a"]}]});
        assert!(decode(&raw.to_string(), "研究", false).is_ok());
        let mut independent = raw.clone();
        independent["nodes"][1]["inputs"] = json!([]);
        independent["nodes"][1]["kind"] = json!("research");
        assert!(decode(&independent.to_string(), "研究", false).is_ok());
        for inputs in [json!([]), json!(["b"]), json!(["a", "a"]), json!(["x"])] {
            raw["nodes"][1]["inputs"] = inputs;
            assert!(decode(&raw.to_string(), "研究", false).is_err());
        }
    }
}
