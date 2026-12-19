//! P20 opt-in paid test using a Git export of the public `DogCodes` website download module.
//! Requires Node 22+ and signed-in Codex and Claude Code installations.
//! Only the two exported files can receive individual native edit approvals.
//! `cargo run --locked -p agent-store --example live_autonomous_goal -- --run`
#[path = "support/public_project.rs"]
mod public_project;
use agent_core::{
    Core,
    workflow::{BotCall, BotProfile},
};
use agent_domain::{ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{Check, Control, NodeKind, Phase, Plan, Status},
};
use agent_store::SqliteStore;
use public_project::{git, register};

use std::{path::Path, process::Command, sync::Arc, time::Duration};
type Error = Box<dyn std::error::Error>;

#[path = "support/bot_fixture.rs"]
mod bot_fixture;
use bot_fixture::{approve_edits, bot, propose};
#[tokio::main]
async fn main() -> Result<(), Error> {
    if agent_core::history_bridge::run_query_if_requested() {
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() != Some("--run") {
        return Err(
            "Pass --run to spend real model quota in an isolated public website module".into(),
        );
    }
    let temp = tempfile::Builder::new().prefix("dc-live-goal-").tempdir()?;
    let root = temp.path().canonicalize()?;
    let dir = root.join("dogcodes");
    std::fs::create_dir(&dir)?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = "b7aa70498cbd08d7663461cbfb3c6c81fff39d48";
    let (center, plan_only) = match std::env::args().nth(2).as_deref() {
        Some("--center") => (true, false),
        Some("--routing") => (true, true),
        None => (false, false),
        _ => return Err("expected --center, --routing or no scenario".into()),
    };
    let tracked = if center {
        ["taskSearch.ts", "taskSearch.test.mjs"]
    } else {
        [
            "website/downloads.mjs",
            "scripts/website-downloads.test.mjs",
        ]
    };
    let snapshot = || tracked.map(|p| std::fs::read(repo.join(p)).ok());
    let original = snapshot();
    if center {
        for path in tracked {
            std::fs::copy(
                repo.join("scripts/orchestrator/task-center").join(path),
                dir.join(path),
            )?;
        }
    } else {
        let archive = root.join("module.tar");
        git(
            &repo,
            &[
                "archive",
                "--format=tar",
                "-o",
                archive.to_str().ok_or("bad path")?,
                source,
                tracked[0],
                tracked[1],
            ],
        )?;
        if !Command::new("tar")
            .arg("-xf")
            .arg(archive)
            .current_dir(&dir)
            .status()?
            .success()
        {
            return Err("archive extraction failed".into());
        }
    }
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"website-downloads","private":true,"type":"module"}"#,
    )?;

    let before = Command::new("node")
        .arg("--test")
        .current_dir(&dir)
        .output()?;
    if !before.status.success() {
        return Err("Reference tests failed".into());
    }
    std::fs::write(root.join("original.tap"), before.stdout)?;
    git(&dir, &["init", "-q"])?;
    git(&dir, &["add", "."])?;
    git(
        &dir,
        &[
            "commit",
            "-qm",
            "Published website download module snapshot",
        ],
    )?;
    let base = git(&dir, &["rev-parse", "HEAD"])?;
    if center {
        println!("source task-center base {base}");
    } else {
        println!("source {source}:website/downloads.mjs base {base}");
    }
    let core = Core::new(Arc::new(SqliteStore::open_in_memory()?))
        .with_history_query_program(std::env::current_exe()?)
        .with_conversation_drafts(root.join("drafts"));
    let core = Arc::new(core);
    let codex = register(&core, "codex").await?;
    let claude = register(&core, "claude-code").await?;
    let probe = std::env::var_os("DOGCODES_PROBE_CLAUDE_MCP").is_some();
    let project_id = ProjectId::new();
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            project_id: project_id.clone(),
            display_name: "DogCodes".into(),
            path: dir.to_string_lossy().into_owned(),
            additional_directories: vec![],
            target_id: None,
        },
    )))
    .await?;

    let evidence = temp.keep();
    println!("evidence {}", evidence.display());
    let goal = if plan_only {
        "修复 DogCodes 任务中心搜索不识别 U+0085 的问题。自动选择执行者，安排不同的 Agent 分别负责实现和独立测试，最后审查。只修改 taskSearch.ts 和 taskSearch.test.mjs，运行 node --test 验收。"
    } else if center {
        "改进 DogCodes 任务中心搜索。指定 Codex 实现，Claude Code 独立测试，Codex 审查。仅用 taskSearch.ts 的 matchesTask(query: string, fields: readonly string[]) （保持类型签名）实现跨项目名、任务名、Agent 字段的多关键词筛选。修复当前遗漏的 U+0085 空白字符，分词必须覆盖 Unicode White_Space 集合和 U+FEFF，先分词再归一化。保持现有语义：顺序不限，每个词必须命中至少一个字段，NFKC 后使用 JS toLowerCase 并统一希腊词尾 sigma，按字面量子串匹配，空查询显示全部。新增 U+0085 和 U+FEFF 的纯空白与跨字段混合回归测试。只修改 taskSearch.ts 和 taskSearch.test.mjs，独立补测试并审查，运行 node --test 验收，无需操作 UI。"
    } else {
        "请为 DogCodes 官网下载模块新增并导出纯函数 countAvailableDownloads，统计已有平台中具备非空下载链接的平台数，缺少数据时返回零，自主完成开发和验收。"
    };
    std::fs::write(evidence.join("goal.txt"), goal)?;
    let instructions = concat!(
        "Inspect the selected project with inspect_project before autonomous dispatch. ",
        "Use auto allocation only for unspecified roles. Core checks that implementation and testing use different providers. ",
        "Review the feature and test results. Keep assignments under 100 words. ",
        "Allow read-only inspection, including git diff in this worktree. Only edit the relevant ",
        "existing files with native edit tools. No shell writes, network, installs, commits or ",
        "external actions. Core runs Node tests."
    );
    bot(
        &core,
        BotCall::Save {
            version: 0,
            profile: BotProfile {
                executor: Some(if probe {claude}else{codex}),
                system_prompt: if probe {format!("{instructions} Use the orchestrator MCP for planning. Call create_plan, add_tasks then submit_plan in separate tool calls.")}else{instructions.into()},
                ..BotProfile::default()
            },
        },
    )
    .await?;
    let reply = propose(
        &core,
        Some(project_id.clone()),
        goal,
        &evidence.join("reply.json"),
    )
    .await?;
    println!("planning MCP {}", reply["planningTools"]);
    if probe
        && !["create_plan", "add_tasks", "submit_plan"]
            .iter()
            .all(|name| {
                reply["planningTools"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|s| s == name))
            })
    {
        return Err("incremental MCP plan was not observed".into());
    }
    if reply["tools"].as_array().is_none_or(|tools| {
        !tools.iter().any(|v| v == "inspect_project")
            || tools.last().is_none_or(|v| v != "dispatch")
    }) {
        return Err("missing inspection or dispatch".into());
    }
    let id: WorkflowId = serde_json::from_value(reply["dispatch"]["id"].clone())?;
    let plan: Plan = serde_json::from_value(reply["dispatch"]["plan"].clone())?;
    for n in &plan.nodes {
        println!(
            "{} {:?} {} {} candidates={:?}",
            n.id,
            n.kind,
            n.executor.provider_id,
            n.permission_mode,
            n.routing.as_ref().map(|r| r.candidates)
        );
    }
    let independent = plan.nodes.iter().any(|i| {
        i.kind == NodeKind::Implement
            && plan.nodes.iter().any(|t| {
                t.kind == NodeKind::Test && t.executor.provider_id != i.executor.provider_id
            })
    });
    if !independent
        || plan.project_id != project_id
        || plan.requires_devices()
        || plan.full_access
        || plan.schedule.is_some()
        || plan
            .delivery
            .as_ref()
            .is_none_or(|d| d.base != base || d.candidates)
        || plan.supervision.as_ref().is_none_or(|s| {
            s.criteria.is_empty() || s.watch_pr.is_some() || !s.companions.is_empty()
        })
        || !plan.nodes.iter().any(|n| n.kind == NodeKind::Review)
    {
        return Err("autonomous development plan failed confirmation checks".into());
    }
    if plan_only {
        if plan
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::Implement | NodeKind::Test))
            .any(|n| n.routing.as_ref().is_none_or(|r| r.candidates < 2))
        {
            return Err("expected two eligible agents and automatic routing".into());
        }
        println!("PASS automatic routing, no tasks dispatched");
        return Ok(());
    }
    // Confirm the exact plan emitted by the Bot, unchanged.
    core.start_workflow(&id, ActorRef::LocalUser, plan).await?;
    println!("workflow {id} evidence {}", evidence.display());
    let mut version = 0;
    let limit = tokio::time::Instant::now() + Duration::from_mins(18);
    loop {
        core.reconcile_workflows().await?;
        let w = core.workflow(&id).await?;
        if version != w.version {
            version = w.version;
            let desk = w.desk.as_ref().ok_or("missing supervisor")?;
            println!(
                "v{version} {:?} turns={} round={} attention={:?} issue={:?}",
                w.status,
                desk.turns,
                w.delivery.as_ref().map_or(0, |d| d.round),
                desk.attention,
                w.delivery.as_ref().and_then(|d| d.issue.as_deref())
            );
            std::fs::write(evidence.join("run.json"), serde_json::to_vec_pretty(&w)?)?;
            for step in &w.plan.nodes {
                let node = step.id.as_str();
                if let Some(a) = w.current(node)
                    && matches!(a.phase, Phase::Succeeded { .. })
                {
                    let path = evidence.join(format!("{node}-{}.txt", a.number));
                    if !path.exists() {
                        std::fs::write(path, core.workflow_report(&id, node, a.number).await?)?;
                    }
                }
            }
        }
        if w.status == Status::Completed {
            let d = w.delivery.as_ref().ok_or("missing delivery")?;
            for v in &d.checks {
                println!("r{} {} {:?} exit={:?}", v.round, v.head, v.check, v.exit);
            }

            if !d.ready
                || !d.checks.iter().any(|v| {
                    v.round == 0 && v.check == Check::Node && v.head == base && v.exit == Some(0)
                })
                || w.desk
                    .as_ref()
                    .is_none_or(|s| s.approved.as_ref() != Some(&d.head))
                || [Check::Node, Check::Acceptance].iter().any(|check| {
                    !d.checks.iter().any(|v| {
                        v.check == *check
                            && v.round == d.round
                            && v.head == d.head
                            && v.exit == Some(0)
                    })
                })
                || w.plan.nodes.iter().any(|step| {
                    w.current(&step.id)
                        .is_none_or(|a| !matches!(a.phase, Phase::Succeeded { .. }))
                })
            {
                return Err("missing final evidence or approval".into());
            }
            let db = Path::new(&d.directory).join("objects.git");
            let changed = git(&db, &["diff", "--name-only", &base, &d.head])?;
            if !changed.lines().any(|p| p == tracked[0])
                || !changed.lines().any(|p| p.contains(".test."))
                || git(&dir, &["rev-parse", "HEAD"])? != base
                || !git(&dir, &["status", "--porcelain"])?.is_empty()
                || snapshot() != original
            {
                return Err("missing implementation/tests or original changed".into());
            }
            if center {
                if changed.lines().any(|p| !tracked.contains(&p)) {
                    return Err("unexpected change".into());
                }
                for path in tracked {
                    std::fs::write(
                        evidence.join(path),
                        git(&db, &["show", &format!("{}:{path}", d.head)])?,
                    )?;
                }
                let assertions = r"import {matchesTask as m} from './taskSearch.ts';
                    const fields = ['DogCodes', '修复订单', 'Claude Code'];
                    if (!m('订单  ＤＯＧ\tclaude', fields) || m('订单 grok', fields)
                        || m('.*', fields) || !m(' ', []) || !m('\u0085', []) || !m('订单\u0085dog',fields)
                        || !m('订单\uFEFFdog',fields) || m('dog￣codes', ['dog','￣codes'])
                        || !m('ΚΟΣ agent',['ΚΟΣΜΟΣ','Agent-1'])) process.exit(1)";
                if !Command::new("node")
                    .current_dir(&evidence)
                    .args(["--input-type=module", "-e", assertions])
                    .status()?
                    .success()
                {
                    return Err("independent task search assertions failed".into());
                }
            }
            println!("PASS accepted {} original unchanged", d.head);
            return Ok(());
        }
        if w.finished() {
            return Err("ended without acceptance".into());
        }
        let mut stop = tokio::time::Instant::now() > limit
            || w.desk.as_ref().is_some_and(|s| s.attention.is_some())
            || w.delivery.as_ref().is_some_and(|d| d.issue.is_some());
        for step in &w.plan.nodes {
            let Some(attempt) = w.current(&step.id) else {
                continue;
            };
            if matches!(attempt.phase, Phase::Running) && !stop {
                stop = !approve_edits(&core, step, attempt, &tracked).await?;
            }
            if matches!(attempt.phase, Phase::Unknown { .. })
                || matches!(attempt.phase, Phase::Failed { .. })
                    && attempt.number >= w.plan.max_attempts
            {
                stop = true;
            }
        }
        if stop && w.status != Status::Cancelling {
            core.control_workflow(&id, w.version, Control::Cancel)
                .await?;
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
    }
}
