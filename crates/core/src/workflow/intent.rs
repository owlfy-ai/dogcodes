//! 中文自然语言工作流意图解析。
//!
//! 只做确定性的常见模板匹配：项目、目标、执行者、动作、先后与评选终点。
//! 无法准确覆盖的表达返回 Err，交由上层规划确认，这里不替换、不猜测。

use agent_protocol::workflow::NodeKind;
use serde::{Deserialize, Serialize};

const MAX_INPUT_CHARS: usize = 500;
const MAX_PROJECT_CHARS: usize = 20;
const MAX_NODES: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Intent {
    pub project_mention: Option<String>,
    pub goal: String,
    pub nodes: Vec<IntentNode>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntentNode {
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub devices: std::collections::BTreeSet<agent_protocol::workflow::Device>,
    pub id: String,
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specialty: Option<agent_protocol::workflow::Specialty>,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user_specified: bool,
    pub instruction: String,
    pub inputs: Vec<String>,
}

/// 小写别名 → 规范 agent 标记。实际安装由后端映射。
const AGENT_ALIASES: &[(&str, &str)] = &[
    ("claude", "claude"),
    ("kimi", "kimi"),
    ("muse code", "muse"),
    ("muse", "muse"),
    ("grok", "grok"),
    ("opencode", "opencode"),
    ("zcode", "zcode"),
    ("codebuddy", "codebuddy"),
    ("workbuddy", "workbuddy"),
    ("kiro", "kiro"),
    ("qoder", "qoder"),
    ("minimax", "minimax-code"),
    ("克劳德", "claude"),
    ("克洛德", "claude"),
    ("gemini", "gemini"),
    ("双子座", "gemini"),
    ("codex", "codex"),
    ("chatgpt", "codex"),
    ("gpt", "codex"),
];

/// 明确点名但当前不支持的执行者，出现即交由上层确认。
const UNKNOWN_AGENTS: &[&str] = &[
    "deepseek", "qwen", "llama", "mistral", "copilot", "cursor", "通义", "豆包", "文心",
];

/// 紧跟执行者之后的模型、版本或产品变体。
const VARIANT_WORDS: &[&str] = &[
    "opus", "sonnet", "haiku", "pro", "flash", "mini", "turbo", "ultra", "max", "nano", "code",
    "preview", "thinking", "4o", "o1", "o3",
];

const KIND_WORDS: &[(NodeKind, &[&str])] = &[
    (NodeKind::Propose, &["提出方案", "出方案", "提方案", "提案"]),
    (
        NodeKind::Research,
        &[
            "调研",
            "研究",
            "调查",
            "看看",
            "看一看",
            "检查",
            "分析",
            "排查",
        ],
    ),
    (NodeKind::Plan, &["写方案", "写计划", "做计划", "汇总"]),
    (NodeKind::Evaluate, &["综合评选", "评选"]),
    (
        NodeKind::Implement,
        &[
            "修改代码",
            "改代码",
            "写代码",
            "编码",
            "实现",
            "开发",
            "修改",
        ],
    ),
    (
        NodeKind::Review,
        &["审查", "审核", "复审", "评审", "review"],
    ),
];

/// 无执行者的子句以这些词开头时视为目标描述。
const GOAL_WORDS: &[&str] = &[
    "新增", "添加", "增加", "修复", "优化", "重构", "开发", "实现",
];
const STOP_WORDS: &[&str] = &["就停", "到此为止", "到此结束", "就结束"];
const NEGATIONS: &[&str] = &[
    "不要",
    "不用",
    "不许",
    "不能",
    "不需要",
    "无需",
    "不必",
    "禁止",
    "不是",
    "没有",
    "未",
    "别",
    "不改",
    "不写",
    "不做",
    "不会",
    "不可",
];
/// 明确的「不改代码」限制：只约束不生成写入节点，不算否定歧义。
const READ_ONLY_PHRASES: &[&str] = &[
    "不要修改代码",
    "不要改代码",
    "不修改代码",
    "不改代码",
    "不要写代码",
    "不写代码",
];
const SEQUENCE_WORDS: &[&str] = &["然后", "接着", "随后", "之后", "最后", "再"];
const FILLERS: &[&str] = &["一个", "一份", "一项", "一下"];
const PRONOUN_PROJECTS: &[&str] = &["当前", "这个", "这里", "该", "本"];

pub fn parse_intent(text: &str) -> Result<Intent, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("输入为空".into());
    }
    if text.chars().count() > MAX_INPUT_CHARS {
        return Err(format!("输入超过 {MAX_INPUT_CHARS} 字符，需上层确认"));
    }
    let lower = text.to_ascii_lowercase();
    if let Some(name) = UNKNOWN_AGENTS.iter().find(|name| lower.contains(**name)) {
        return Err(format!("未知执行者「{name}」，需上层确认"));
    }

    let mut body = text.to_string();
    let mut read_only = false;
    for &phrase in READ_ONLY_PHRASES {
        if body.contains(phrase) {
            read_only = true;
            body = body.replace(phrase, "，");
        }
    }
    let negation_check = body.replace("分别", "各自");
    if let Some(&word) = NEGATIONS
        .iter()
        .find(|word| negation_check.contains(**word))
    {
        return Err(format!("含有否定表达「{word}」，需上层确认"));
    }

    let (project_mention, rest) = split_project(&body);
    let rest = normalize(rest);
    let mut builder = Builder {
        read_only,
        ..Builder::default()
    };
    let mut pending = String::new();
    let pieces = split_pieces(&rest);
    // A leading topic followed by a separately addressed inspection is
    // the shared goal, even if the topic itself is a question.
    let mut pieces = pieces.as_slice();
    if let [topic, assignment, ..] = pieces
        && find_agents(topic)?.is_empty()
        && !GOAL_WORDS.iter().any(|w| topic.starts_with(w))
        && !STOP_WORDS.iter().any(|w| topic.contains(w))
        && let action = analyze(assignment)?
        && !action.agents.is_empty()
        && action.kinds == [NodeKind::Research]
    {
        builder.goal = Some(topic.clone());
        pieces = &pieces[1..];
    }
    for piece in pieces.iter().cloned() {
        pending = if pending.is_empty() {
            piece
        } else {
            format!("{pending} {piece}")
        };
        let analysis = analyze(&pending)?;
        if analysis.has_content() {
            let clause = std::mem::take(&mut pending);
            builder.push(&clause, analysis)?;
        }
    }
    if !pending.is_empty() {
        return Err(format!("无法理解「{pending}」，需上层确认"));
    }
    builder.finish(project_mention)
}

/// 「在 X 项目中」「在 X 中」形式的项目指定；「当前项目」等视为未指定。
pub(super) fn split_project(text: &str) -> (Option<String>, &str) {
    let trimmed = text.trim_start();
    let prefix = [
        "能不能帮我在",
        "能帮我在",
        "请帮我在",
        "帮我在",
        "请在",
        "在",
        "请帮我给",
        "帮我给",
        "请给",
        "给",
        "请帮我为",
        "帮我为",
        "请为",
        "为",
    ]
    .iter()
    .find_map(|p| trimmed.strip_prefix(p));
    // Keep action-first clauses intact. A later occurrence of 项目 can
    // be the object of a task, e.g. 让 Claude 调研这个项目.
    if prefix.is_none()
        && [
            "这是", "请", "帮我", "让", "如何", "怎么", "查看", "分析", "调研", "创建", "新建",
        ]
        .iter()
        .any(|verb| trimmed.starts_with(verb))
    {
        return (None, text);
    }
    let after = prefix.unwrap_or(trimmed);
    // A leading possessive is only a hint. The live lookup requires
    // an exact registered name before attaching any project context.
    if let Some((subject, topic)) = after.split_once('的') {
        let name = subject
            .trim()
            .trim_matches(['「', '」', '“', '”', '《', '》']);
        if !name.is_empty()
            && !name.contains("项目")
            && name.chars().count() <= MAX_PROJECT_CHARS
            && !name.chars().any(is_delimiter)
            && ![
                "我", "你", "我们", "你们", "它", "之前", "刚才", "现在", "目前",
            ]
            .contains(&name)
            && !PRONOUN_PROJECTS.contains(&name)
            && find_agents(name).is_ok_and(|agents| agents.is_empty())
        {
            return (Some(name.to_owned()), topic.trim_start());
        }
    }
    let marker = ["项目中", "项目里", "项目内", "项目下", "项目"]
        .into_iter()
        .filter_map(|m| after.find(m).map(|at| (at, m.len())))
        .min_by_key(|&(at, len)| (at, std::cmp::Reverse(len)))
        .or_else(|| {
            if !trimmed[..trimmed.len() - after.len()].ends_with('在') {
                return None;
            }
            ["中", "里", "内"]
                .iter()
                .filter_map(|m| after.find(m).filter(|&i| i > 0).map(|at| (at, m.len())))
                .min()
        });
    let Some((at, len)) = marker else {
        return (None, text);
    };
    let name = after[..at]
        .trim()
        .trim_matches(['「', '」', '“', '”', '《', '》']);
    let rest = after[at + len..].trim_start_matches(['：', ':', ' ']);
    if name.is_empty() || name.chars().count() > MAX_PROJECT_CHARS || name.chars().any(is_delimiter)
    {
        return (None, text);
    }
    if PRONOUN_PROJECTS.contains(&name) {
        return (None, rest);
    }
    if name.ends_with("这个") || name.ends_with("当前") {
        return (None, text);
    }
    (Some(name.to_string()), rest)
}

/// 合并语音转写产生的逐字母空格（「g p t」→「gpt」），并去掉数量词修饰。
fn normalize(text: &str) -> String {
    let mut s = join_spelled_letters(text).replace("看一下", "看看");
    for &filler in FILLERS {
        s = s.replace(filler, "");
    }
    s
}

fn join_spelled_letters(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut letters = String::new();
    for token in text.split_whitespace() {
        if token.len() == 1 && token.as_bytes()[0].is_ascii_alphabetic() {
            letters.push_str(token);
            continue;
        }
        if !letters.is_empty() {
            out.push(std::mem::take(&mut letters));
        }
        out.push(token.to_string());
    }
    if !letters.is_empty() {
        out.push(letters);
    }
    out.join(" ")
}

fn is_delimiter(c: char) -> bool {
    matches!(
        c,
        '，' | ',' | '、' | '。' | '；' | ';' | '！' | '!' | '？' | '?' | '\n' | '\r'
    )
}

fn split_pieces(text: &str) -> Vec<String> {
    let mut s = text.to_string();
    for &word in SEQUENCE_WORDS {
        s = s.replace(word, "，");
    }
    s.split(is_delimiter)
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Default)]
struct Analysis {
    agents: Vec<&'static str>,
    kinds: Vec<NodeKind>,
    goal: bool,
    stop: bool,
}

impl Analysis {
    fn has_content(&self) -> bool {
        self.goal || self.stop || !self.kinds.is_empty()
    }
}

fn analyze(text: &str) -> Result<Analysis, String> {
    let mut agents: Vec<&'static str> = Vec::new();
    for agent in find_agents(text)? {
        if !agents.contains(&agent) {
            agents.push(agent);
        }
    }
    let lower = text.to_ascii_lowercase();
    let mut kinds = Vec::new();
    for &(kind, words) in KIND_WORDS {
        if words.iter().any(|w| lower.contains(*w)) {
            kinds.push(kind);
        }
    }
    Ok(Analysis {
        goal: agents.is_empty() && GOAL_WORDS.iter().any(|w| text.starts_with(*w)),
        stop: STOP_WORDS.iter().any(|w| text.contains(*w)),
        agents,
        kinds,
    })
}

/// 按出现顺序找出执行者；别名必须是完整词，避免把 chatgpt 当成 gpt 之外的内容。
fn find_agents(text: &str) -> Result<Vec<&'static str>, String> {
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut skip_to = 0;
    for (start, _) in lower.char_indices() {
        if start < skip_to {
            continue;
        }
        let hit = AGENT_ALIASES.iter().find(|(alias, _)| {
            lower[start..].starts_with(*alias)
                && (!alias.is_ascii() || word_boundary(&lower, start, start + alias.len()))
        });
        let Some(&(alias, agent)) = hit else {
            continue;
        };
        let end = start + alias.len();
        check_variant(&text[end..])?;
        found.push(agent);
        skip_to = end;
    }
    Ok(found)
}

fn word_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    let after = text[end..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    before && after
}

/// 执行者后面紧跟版本号、模型名或产品变体时拒绝，不替换成默认执行者。
fn check_variant(rest: &str) -> Result<(), String> {
    let dashed = rest
        .strip_prefix('-')
        .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_alphanumeric()));
    let trimmed = rest.trim_start();
    let digit = trimmed.starts_with(|c: char| c.is_ascii_digit());
    let word = trimmed
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    if dashed || digit || VARIANT_WORDS.contains(&word.as_str()) {
        return Err("指定了模型或产品变体，需上层确认".into());
    }
    Ok(())
}

#[derive(Default)]
struct Builder {
    read_only: bool,
    goal: Option<String>,
    nodes: Vec<IntentNode>,
    /// 上一子句产生的节点，作为本子句的依赖。
    prev: Vec<String>,
    last_plan: Option<String>,
    finished: bool,
}

impl Builder {
    fn push(&mut self, text: &str, analysis: Analysis) -> Result<(), String> {
        if self.finished {
            return Err("终点之后仍有步骤，需上层确认".into());
        }
        if analysis.goal {
            if self.goal.is_some() {
                return Err("出现多个目标描述，需上层确认".into());
            }
            self.goal = Some(text.to_string());
            self.finished |= analysis.stop;
            return Ok(());
        }
        if analysis.agents.is_empty() {
            // 没有执行者时只接受「汇总」或「就停」作为终点说明。
            if analysis.kinds.is_empty() || analysis.kinds == [NodeKind::Plan] {
                self.finished = true;
                return Ok(());
            }
            return Err(format!("「{text}」缺少执行者，需上层确认"));
        }
        let &[kind] = analysis.kinds.as_slice() else {
            return Err(format!("「{text}」的动作不明确，需上层确认"));
        };
        if analysis.agents.len() > 1 && !matches!(kind, NodeKind::Propose | NodeKind::Research) {
            return Err(format!("「{text}」让多个执行者承担同一步骤，需上层确认"));
        }
        if kind == NodeKind::Implement && self.nodes.iter().any(|n| n.kind == kind) {
            return Err("单个工作流只允许一个写入节点，需上层确认".into());
        }
        let mut inputs = self.prev.clone();
        if matches!(kind, NodeKind::Evaluate | NodeKind::Review) && inputs.is_empty() {
            return Err(format!("「{text}」缺少待评选或待审查的上游，需上层确认"));
        }
        if kind == NodeKind::Review
            && let Some(plan) = &self.last_plan
            && !inputs.contains(plan)
        {
            inputs.push(plan.clone());
        }
        if kind == NodeKind::Research
            && self.goal.is_none()
            && self.nodes.is_empty()
            && ["看看", "看一看", "检查", "分析", "排查"]
                .iter()
                .any(|v| text.contains(v))
        {
            self.goal = Some(text.to_owned());
        }
        let mut group = Vec::new();
        for agent in analysis.agents {
            let id = self.next_id(kind);
            group.push(id.clone());
            self.nodes.push(IntentNode {
                specialty: None,
                devices: std::collections::BTreeSet::new(),
                id,
                kind,
                agent: String::from(agent),
                model: None,
                thinking: None,
                user_specified: true,
                instruction: String::new(),
                inputs: inputs.clone(),
            });
        }
        if kind == NodeKind::Plan {
            self.last_plan = group.last().cloned();
        }
        self.prev = group;
        self.finished |= analysis.stop;
        if self.nodes.len() > MAX_NODES {
            return Err(format!("步骤超过 {MAX_NODES} 个，需上层确认"));
        }
        Ok(())
    }

    fn next_id(&self, kind: NodeKind) -> String {
        let n = self.nodes.iter().filter(|node| node.kind == kind).count() + 1;
        format!("{}{n}", kind_prefix(kind))
    }

    fn finish(self, project_mention: Option<String>) -> Result<Intent, String> {
        if self.nodes.is_empty() {
            return Err("未识别到执行步骤，需上层确认".into());
        }
        if self.read_only && self.nodes.iter().any(|n| n.kind == NodeKind::Implement) {
            return Err("「不要改代码」与修改步骤冲突，需上层确认".into());
        }
        let goal = self.goal.unwrap_or_default();
        let nodes = self
            .nodes
            .into_iter()
            .map(|mut node| {
                node.instruction = instruction(node.kind);
                node
            })
            .collect();
        Ok(Intent {
            project_mention,
            goal,
            nodes,
        })
    }
}

fn kind_prefix(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Research => "r",
        NodeKind::Propose => "p",
        NodeKind::Evaluate => "e",
        NodeKind::Plan => "plan",
        NodeKind::Implement => "impl",
        NodeKind::Test => "test",
        NodeKind::Review => "review",
    }
}

fn instruction(kind: NodeKind) -> String {
    let label = match kind {
        NodeKind::Research => "调研",
        NodeKind::Propose => "提出方案",
        NodeKind::Evaluate => "综合评选并推荐",
        NodeKind::Plan => "汇总并写方案",
        NodeKind::Implement => "修改代码",
        NodeKind::Test => "编写和验证测试",
        NodeKind::Review => "审查结果",
    };
    label.to_string()
}

#[cfg(test)]
#[path = "intent_tests.rs"]
mod tests;
