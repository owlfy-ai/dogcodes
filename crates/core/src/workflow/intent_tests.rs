use super::*;
use agent_protocol::workflow::NodeKind;

fn parse(text: &str) -> Intent {
    parse_intent(text).unwrap_or_else(|err| panic!("应当解析成功，实际错误：{err}"))
}

fn node<'a>(intent: &'a Intent, id: &str) -> &'a IntentNode {
    intent
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("缺少节点 {id}"))
}

#[test]
fn proposal_example_builds_three_proposals_and_one_evaluation() {
    let intent = parse(
        "在钵钵虾项目中新增一个订单统计功能，让 Claude、GPT、Gemini 各自出一个方案，然后让 Claude 综合评选。",
    );

    assert_eq!(intent.project_mention.as_deref(), Some("钵钵虾"));
    assert_eq!(intent.goal, "新增订单统计功能");
    assert_eq!(intent.nodes.len(), 4);

    let agents: Vec<(&str, NodeKind, &str)> = intent
        .nodes
        .iter()
        .take(3)
        .map(|n| (n.id.as_str(), n.kind, n.agent.as_str()))
        .collect();
    assert_eq!(
        agents,
        vec![
            ("p1", NodeKind::Propose, "claude"),
            ("p2", NodeKind::Propose, "codex"),
            ("p3", NodeKind::Propose, "gemini"),
        ]
    );
    assert!(intent.nodes.iter().take(3).all(|n| n.inputs.is_empty()));

    let judge = node(&intent, "e1");
    assert_eq!(judge.kind, NodeKind::Evaluate);
    assert_eq!(judge.agent, "claude");
    assert_eq!(judge.inputs, ["p1", "p2", "p3"]);
}

#[test]
fn research_example_builds_two_one_one_one_dag() {
    let intent = parse(
        "Claude 和 Gemini 一起调研，结果汇总给 Claude 写方案，然后 Gemini 修改代码，GPT 审查结果。",
    );

    assert_eq!(intent.project_mention, None);
    assert_eq!(intent.goal, "");
    let kinds: Vec<NodeKind> = intent.nodes.iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        vec![
            NodeKind::Research,
            NodeKind::Research,
            NodeKind::Plan,
            NodeKind::Implement,
            NodeKind::Review,
        ]
    );

    assert_eq!(node(&intent, "r1").agent, "claude");
    assert_eq!(node(&intent, "r2").agent, "gemini");
    assert!(node(&intent, "r1").inputs.is_empty());
    assert_eq!(node(&intent, "plan1").inputs, ["r1", "r2"]);
    assert_eq!(node(&intent, "impl1").agent, "gemini");
    assert_eq!(node(&intent, "impl1").inputs, ["plan1"]);
    let review = node(&intent, "review1");
    assert_eq!(review.agent, "codex");
    assert_eq!(review.inputs, ["impl1", "plan1"]);
}

#[test]
fn single_step_accepts_chinese_names_and_missing_project() {
    let intent = parse("克劳德出方案");
    assert_eq!(intent.project_mention, None);
    assert_eq!(intent.goal, "");
    assert_eq!(intent.nodes.len(), 1);
    assert_eq!(intent.nodes[0].kind, NodeKind::Propose);
    assert_eq!(intent.nodes[0].agent, "claude");
    assert_eq!(intent.nodes[0].instruction, "提出方案");

    let intent = parse("让 ChatGPT 修改代码");
    assert_eq!(intent.nodes.len(), 1);
    assert_eq!(intent.nodes[0].kind, NodeKind::Implement);
    assert_eq!(intent.nodes[0].agent, "codex");

    let intent = parse("双子座 出方案");
    assert_eq!(intent.nodes[0].agent, "gemini");
}

#[test]
fn different_order_and_named_evaluator_are_kept() {
    let intent = parse("让 Gemini、Claude 各自出方案，然后让 GPT 综合评选");

    assert_eq!(intent.nodes.len(), 3);
    assert_eq!(node(&intent, "p1").agent, "gemini");
    assert_eq!(node(&intent, "p2").agent, "claude");
    let judge = node(&intent, "e1");
    assert_eq!(judge.agent, "codex");
    assert_eq!(judge.inputs, ["p1", "p2"]);
}

#[test]
fn research_summary_stops_without_plan_node() {
    let intent = parse("Claude 和 Gemini 调研，汇总结果就停");

    let kinds: Vec<NodeKind> = intent.nodes.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, vec![NodeKind::Research, NodeKind::Research]);
    assert!(intent.nodes.iter().all(|n| n.inputs.is_empty()));
}

#[test]
fn messy_punctuation_spacing_and_spelled_letters_are_normalized() {
    let intent = parse("在 钵钵虾 项目中 , 让 claude , g p t 出方案 ; 然后 让 gemini 评选");

    assert_eq!(intent.project_mention.as_deref(), Some("钵钵虾"));
    assert_eq!(intent.nodes.len(), 3);
    assert_eq!(node(&intent, "p1").agent, "claude");
    assert_eq!(node(&intent, "p2").agent, "codex");
    let judge = node(&intent, "e1");
    assert_eq!(judge.agent, "gemini");
    assert_eq!(judge.inputs, ["p1", "p2"]);
}

#[test]
fn current_project_is_treated_as_unspecified() {
    let intent = parse("在当前项目中让 Claude 出方案");
    assert_eq!(intent.project_mention, None);
    assert_eq!(intent.nodes.len(), 1);
}

#[test]
fn read_only_phrase_keeps_proposal_only() {
    let intent = parse("Claude 只出方案，不要改代码");
    assert_eq!(intent.nodes.len(), 1);
    assert_eq!(intent.nodes[0].kind, NodeKind::Propose);
}

#[test]
fn serialized_intent_uses_camel_case_and_round_trips() {
    let intent = parse("在钵钵虾项目中，让 Claude 和 Gemini 各自出方案");
    let value = serde_json::to_value(&intent).expect("序列化");

    assert_eq!(value["projectMention"], "钵钵虾");
    assert_eq!(value["nodes"][0]["kind"], "propose");
    assert_eq!(value["nodes"][0]["inputs"], serde_json::json!([]));
    let back: Intent = serde_json::from_value(value).expect("反序列化");
    assert_eq!(back, intent);
}

#[test]
fn empty_and_overlong_input_are_rejected() {
    assert!(parse_intent("   ").is_err());
    let long = "出".repeat(MAX_INPUT_CHARS + 1);
    assert!(parse_intent(&long).is_err());
}

#[test]
fn explicit_models_and_variants_are_rejected() {
    for text in [
        "Claude Opus 出方案",
        "GPT-4o 出方案",
        "Gemini 2.5 出方案",
        "让 Claude Code 出方案",
        "Gemini Pro 出方案",
    ] {
        assert!(parse_intent(text).is_err(), "应拒绝：{text}");
    }
}

#[test]
fn unknown_agents_are_rejected() {
    assert!(parse_intent("DeepSeek 出方案").is_err());
    assert!(parse_intent("让通义出方案").is_err());
}

#[test]
fn ambiguous_negation_is_rejected() {
    assert!(parse_intent("不要让 Claude 出方案").is_err());
    assert!(parse_intent("Claude 出方案，不要评选").is_err());
}

#[test]
fn no_edit_phrase_conflicting_with_implementation_is_rejected() {
    assert!(parse_intent("Gemini 修改代码，不要改代码").is_err());
}

#[test]
fn unsupported_assignments_are_rejected() {
    // 多执行者承担写入或评选
    assert!(parse_intent("Claude 和 Gemini 修改代码").is_err());
    assert!(parse_intent("Claude 出方案，Claude 和 GPT 综合评选").is_err());
    // 多个写入节点
    assert!(parse_intent("Gemini 修改代码，GPT 修改代码").is_err());
    // 评选或审查缺少上游
    assert!(parse_intent("让 Claude 综合评选").is_err());
    assert!(parse_intent("GPT 审查结果").is_err());
    // 无法识别的动作和执行者
    assert!(parse_intent("Claude 去部署一下").is_err());
    assert!(parse_intent("Claude 出方案，GPT").is_err());
    assert!(parse_intent("新增订单统计功能，综合评选").is_err());
}

#[test]
fn steps_after_terminal_point_are_rejected() {
    assert!(parse_intent("Claude 出方案，就停，GPT 审查").is_err());
}

#[test]
fn missing_goal_is_left_empty_not_invented() {
    let intent = parse("Gemini 出方案");
    assert_eq!(intent.goal, "");
    assert_eq!(intent.nodes[0].instruction, "提出方案");
}

#[test]
fn recognizes_product_in_spoken_project_prefixes() {
    for prefix in [
        "请帮我在钵钵虾项目里",
        "给钵钵虾项目",
        "钵钵虾项目：",
        "在「钵钵虾」项目中",
    ] {
        let text =
            format!("{prefix}新增订单统计，让 Claude 和 Gemini 各自出方案，然后让 GPT 综合评选");
        assert_eq!(
            parse_intent(&text).unwrap().project_mention.as_deref(),
            Some("钵钵虾")
        );
    }
}

#[test]
fn action_first_project_references_preserve_the_agent_and_instruction() {
    for phrase in [
        "让 Claude 调研这个项目",
        "Claude 调研当前项目",
        "帮我新建一个项目",
    ] {
        assert_eq!(split_project(phrase), (None, phrase));
    }
    let intent = parse("让 Claude 调研这个项目");
    assert!(intent.project_mention.is_none());
    assert_eq!(intent.nodes.len(), 1);
}

#[test]
fn colloquial_product_inspection_keeps_the_question_as_a_shared_goal() {
    for text in [
        "钵钵虾的功能还有什么不完善的，claude和kimi都看一下",
        "钵钵虾的功能还有什么不完善的？Claude 和 Kimi 都看看。",
        "在钵钵虾项目中功能还有什么不完善的，让 Claude 和 Kimi 分别检查",
    ] {
        let intent = parse(text);
        assert_eq!(intent.project_mention.as_deref(), Some("钵钵虾"));
        assert_eq!(intent.goal, "功能还有什么不完善的");
        assert_eq!(intent.nodes.len(), 2);
        assert_eq!(node(&intent, "r1").agent, "claude");
        assert_eq!(node(&intent, "r2").agent, "kimi");
        assert!(
            intent
                .nodes
                .iter()
                .all(|n| n.kind == NodeKind::Research && n.inputs.is_empty())
        );
    }
    for text in [
        "我的代码怎么样",
        "Claude 的功能",
        "刚才的功能",
        "这是我的建议",
    ] {
        assert_eq!(split_project(text).0, None);
    }
}
