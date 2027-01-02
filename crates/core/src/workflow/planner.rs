//! Validate structured MCP plans before admission.
use super::{intent::Intent, invalid};
use crate::CoreError;
use agent_protocol::workflow::NodeKind;
use std::collections::BTreeSet;

// The Bot supplies model references from a tool result, never arbitrary model IDs.
pub(super) fn validate(draft: Intent, text: &str, allow_write: bool) -> Result<Intent, CoreError> {
    let bad = || invalid("invalid workflow proposal");
    if !(1..=super::scheduler::MAX_NODES).contains(&draft.nodes.len())
        || draft.goal.trim().is_empty()
        || draft
            .project_mention
            .as_ref()
            .is_some_and(|name| name.trim().is_empty() || !text.contains(name))
    {
        return Err(bad());
    }
    let instructions = text.to_lowercase();
    let scoped_review = draft.nodes.iter().any(|n| {
        n.kind == NodeKind::Review
            && n.inputs.iter().any(|key| {
                draft
                    .nodes
                    .iter()
                    .any(|owner| &owner.id == key && owner.kind == NodeKind::Implement)
            })
    });
    let mut seen = BTreeSet::new();
    let mut leaves = BTreeSet::new();

    for node in &draft.nodes {
        if node.specialty.is_some_and(|s| s.kind() != node.kind)
            || node.id.is_empty()
            || node.id.len() > 64
            || !node
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            || node.agent.trim().is_empty()
            || node.agent.len() > 64
            || node.agent == "auto" && (node.model.is_some() || node.user_specified)
            || node
                .thinking
                .as_ref()
                .is_some_and(|t| node.model.is_none() || t.trim().is_empty() || t.len() > 128)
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
                    "do not edit",
                ]
                .iter()
                .any(|w| instructions.contains(w))
                || global_read_only(&instructions, scoped_review))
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

// Read-only stays global unless explicitly scoped to a subsequent reviewer.
fn global_read_only(text: &str, scoped_review: bool) -> bool {
    ["只读", "read-only"].iter().any(|marker| {
        text.match_indices(marker).any(|(pos, _)| {
            let before = &text[..pos];
            let after = &text[pos + marker.len()..];
            if !scoped_review {
                return true;
            }
            let Some((work, reviewer)) = before.rsplit_once(['，', ',']) else {
                return true;
            };
            let reviewer = reviewer.trim();
            let owner = work
                .rsplit(['。', '！', '？', '!', '?', ';', '；', '\n'])
                .next()
                .unwrap_or_default();
            let assigned = ["再由", "然后由", "再让", "then "]
                .iter()
                .any(|prefix| reviewer.starts_with(prefix))
                && !reviewer.contains(['。', '；', ';', '\n'])
                && reviewer.chars().count() < 64;
            let development = ["实现", "开发", "修改", "implement ", "fix "]
                .iter()
                .any(|v| owner.contains(v));
            let check = ["审查", "评审", "检查", "复核", "review"]
                .iter()
                .any(|v| after.trim_start().starts_with(v));
            !(assigned && development && check)
        })
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn review_scope_does_not_grant_a_global_write() {
        let p = serde_json::json!({"goal":"fix","nodes":[{"id":"a","kind":"implement","agent":"a1","inputs":[],"instruction":"fix"},{"id":"b","kind":"review","agent":"a2","inputs":["a"],"instruction":"check"}]});
        assert!(check(&p, "请实现功能，再由 ZCode 只读检查", true).is_ok());
        for goal in [
            "只读检查",
            "只读，先开发，再由 ZCode 只读检查",
            "禁止修改，再由 ZCode 只读检查",
            "implement feature, read-only review",
            "先开发，再由 ZCode 只读访问",
        ] {
            assert!(check(&p, goal, true).is_err());
        }
    }

    #[test]
    fn specialties_require_the_matching_kind() {
        let mut draft = serde_json::json!({"goal":"UI","nodes":[
            {"id":"ui","kind":"propose","specialty":"product_design","agent":"a1","inputs":[],"instruction":"flow"}
        ]});
        assert!(check(&draft, "UI", true).is_ok());
        draft["nodes"][0]["specialty"] = "frontend".into();
        assert!(check(&draft, "UI", true).is_err());
        draft["nodes"][0]["kind"] = "implement".into();
        assert!(check(&draft, "UI", true).is_ok());
        draft["nodes"][0]["specialty"] = "ui_design".into();
        assert!(check(&draft, "UI", true).is_err());
    }

    fn check(
        input: &serde_json::Value,
        text: &str,
        allow_write: bool,
    ) -> Result<Intent, CoreError> {
        validate(
            serde_json::from_value(input.clone()).map_err(|_| invalid("invalid test plan"))?,
            text,
            allow_write,
        )
    }
    use super::*;
    use serde_json::json;
    #[test]
    fn proposal_checks_project_permissions_and_edit_consent() {
        let raw = json!({"goal":"订单","projectMention":"钵钵虾","nodes":[{"id":"n1","kind":"implement","instruction":"订单","agent":"gemini","model":"Neon","inputs":[]}]});
        let prompt = "在钵钵虾用 Neon 实现";
        assert!(check(&raw, prompt, true).is_ok());
        assert!(check(&raw, prompt, false).is_err());
        for input in ["Neon", "钵钵虾 Neon 只出方案"] {
            assert!(check(&raw, input, true).is_err());
        }
        let mut illegal = raw;
        illegal["nodes"][0]["permissionMode"] = json!("full-access");
        assert!(check(&illegal, prompt, true).is_err());
    }
    #[test]
    fn worker_effort_requires_a_concrete_model_and_agent() {
        let mut request = json!({"goal":"evaluate","nodes":[{"id":"a","kind":"research","agent":"a1","instruction":"inspect","inputs":[],"thinking":"high"}]});
        assert!(check(&request, "evaluate", false).is_err());
        request["nodes"][0]["model"] = json!("m1");
        assert!(check(&request, "evaluate", false).is_ok());
        request["nodes"][0]["agent"] = json!("auto");
        assert!(check(&request, "evaluate", false).is_err());
        request["nodes"][0]["model"] = json!(null);
        request["nodes"][0]["thinking"] = json!(null);
        assert!(check(&request, "evaluate", false).is_ok());
        request["nodes"][0]["userSpecified"] = json!(true);
        assert!(check(&request, "evaluate", false).is_err());
    }

    #[test]
    fn draft_requires_ordered_connected_graph() {
        let mut raw = json!({"goal":"研究","nodes":[{"id":"a","kind":"research","instruction":"A","agent":"claude","inputs":[]},{"id":"b","kind":"plan","instruction":"B","agent":"codex","inputs":["a"]}]});
        assert!(check(&raw, "研究", false).is_ok());
        let mut independent = raw.clone();
        independent["nodes"][1]["inputs"] = json!([]);
        independent["nodes"][1]["kind"] = json!("research");
        assert!(check(&independent, "研究", false).is_ok());
        for inputs in [json!([]), json!(["b"]), json!(["a", "a"]), json!(["x"])] {
            raw["nodes"][1]["inputs"] = inputs;
            assert!(check(&raw, "研究", false).is_err());
        }
    }
}
