//! P40. Paid opt-in, isolated projects. P57 reads GitHub via the registered origin.
//! `cargo run --locked -p agent-store --example live_p40 -- --run concurrent`
//! `cargo run --locked -p agent-store --example live_p40 -- --run linked`
//! `cargo run --locked -p agent-store --example live_p40 -- --run interleave`
#[path = "support/bot_fixture.rs"]
mod bot_fixture;
#[path = "support/interleave.rs"]
mod interleave;
#[path = "support/public_project.rs"]
mod public_project;
use agent_core::{
    Core,
    workflow::{BotCall, BotProfile},
};
use agent_domain::{ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{Access, Check, Control, NodeKind, Phase, Plan, Status, Workflow},
};
use agent_store::SqliteStore;
use bot_fixture::{bot, propose};
use public_project::{git, register};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
type Error = Box<dyn std::error::Error>;
const SOURCE: &str = "b7aa70498cbd08d7663461cbfb3c6c81fff39d48";
const LINKED: &str = "联动两个项目开发。主项目 DownloadClient 依赖 DownloadService 后端先独立开发验收，通过后再交接。后端在 downloads.mjs 新增导出纯函数 catalog(assets)，调用 signedClientDownloads，返回 {total:有效链接数量}。客户端在 downloads.mjs 新增导出纯函数 label(data)，接该接口，返回 total 的十进制字符串，缺失时返回字符串 0。无需界面。每个项目由 Codex 实现，Claude Code 在 downloads.test.mjs 独立补测试，Codex 审查并自动验收。";
const AUDIT: &str = "在 DownloadService 项目让 Claude Code 和 Codex 并行独立调研 downloads.mjs 对重复发布资源的处理，再由 Codex 综合两份报告交叉核对并提建议。只读，每份报告都要列出文件首行的批次号和 signedClientDownloads。";
const SECOND: &str = "在 DownloadClient 项目只派 Claude Code 独立调研 downloads.mjs 中 chooseDownload 的 Mac 架构回退行为。只读，报告列出文件首行批次号和 chooseDownload。";

struct Fixture {
    id: ProjectId,
    dir: PathBuf,
    base: String,
    marker: String,
}
impl Fixture {
    async fn create(core: &Arc<Core>, root: &Path, name: &str) -> Result<Self, Error> {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let id = ProjectId::new();
        let marker = if name == "P67" {
            "batch-p67".to_owned()
        } else {
            format!("batch-{}", &id.as_str()[id.as_str().len() - 10..])
        };
        let dir = root.join(name);
        fs::create_dir(&dir)?;
        let source = git(&repo, &["show", &format!("{SOURCE}:website/downloads.mjs")])?;
        fs::write(
            dir.join("downloads.mjs"),
            format!("// {marker}\n{source}\n"),
        )?;
        fs::write(
            dir.join("downloads.test.mjs"),
            "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport {signedClientDownloads} from './downloads.mjs';\ntest('empty',()=>assert.equal(signedClientDownloads([]).windows,null));\n",
        )?;
        fs::write(
            dir.join("package.json"),
            r#"{"type":"module","private":true}"#,
        )?;
        git(&dir, &["init", "-q"])?;
        git(&dir, &["add", "."])?;
        git(
            &dir,
            &["commit", "-qm", "Published DogCodes download fixture"],
        )?;
        let base = git(&dir, &["rev-parse", "HEAD"])?;
        core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
            RegisterProject {
                project_id: id.clone(),
                display_name: name.into(),
                path: dir.to_string_lossy().into_owned(),
                additional_directories: vec![],
                target_id: None,
            },
        )))
        .await?;
        Ok(Self {
            id,
            dir,
            base,
            marker,
        })
    }
    fn unchanged(&self) -> Result<(), Error> {
        if git(&self.dir, &["rev-parse", "HEAD"])? != self.base
            || !git(&self.dir, &["status", "--porcelain"])?.is_empty()
        {
            return Err("fixture mutated".into());
        }
        Ok(())
    }
    fn validate(&self, p: &Plan, linked: bool) -> Result<(), Error> {
        if p.project_id != self.id
            || p.full_access
            || p.requires_devices()
            || p.schedule.is_some()
            || p.target_id.is_some()
            || p.nodes.len()
                != if self.dir.ends_with("DownloadClient") && !linked {
                    1
                } else {
                    3
                }
        {
            return Err("unexpected scope or task count".into());
        }
        let provider = |i: usize| p.nodes[i].executor.provider_id.as_str();
        if linked {
            if p.delivery
                .as_ref()
                .is_none_or(|d| d.base != self.base || d.candidates)
                || p.supervision.as_ref().is_none_or(|s| {
                    s.watch_pr.is_some()
                        || s.criteria.is_empty()
                        || s.delay_minutes != 0
                        || s.patrol_count != 0
                })
                || p.nodes.iter().map(|n| n.kind).ne([
                    NodeKind::Implement,
                    NodeKind::Test,
                    NodeKind::Review,
                ])
                || provider(0) != "codex"
                || provider(1) != "claude-code"
                || provider(2) != "codex"
            {
                return Err("unexpected linked delivery".into());
            }
        } else if p.delivery.is_some()
            || p.supervision.as_ref().is_none_or(|s| {
                s.executor.provider_id.as_str() != "codex"
                    || !s.criteria.is_empty()
                    || !s.companions.is_empty()
                    || s.watch_pr.is_some()
            })
            || p.nodes.iter().any(|n| n.access == Access::Write)
            || if p.nodes.len() == 1 {
                provider(0) != "claude-code"
            } else {
                !matches!(
                    (provider(0), provider(1)),
                    ("codex", "claude-code") | ("claude-code", "codex")
                ) || provider(2) != "codex"
                    || !p.nodes[..2]
                        .iter()
                        .all(|n| n.inputs.is_empty() && p.nodes[2].inputs.contains(&n.id))
            }
        {
            return Err("expected read-only independent research and exact join".into());
        }
        Ok(())
    }
}

async fn plan(
    core: &Arc<Core>,
    root: &Path,
    name: &str,
    goal: &str,
) -> Result<(WorkflowId, Plan), Error> {
    fs::write(root.join(format!("{name}.txt")), goal)?;
    let r = propose(core, None, goal, &root.join(format!("{name}.json"))).await?;
    if name == "audit"
        && !r["planningTools"]
            .as_array()
            .is_some_and(|calls| calls.iter().any(|v| v == "load_orchestration_skill"))
    {
        return Err("missing orchestration guide".into());
    }
    if !r["dispatch"].is_object() {
        return Err("expected a proposal".into());
    }
    Ok((
        serde_json::from_value(r["dispatch"]["id"].clone())?,
        serde_json::from_value(r["dispatch"]["plan"].clone())?,
    ))
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    if agent_core::history_bridge::run_query_if_requested() {
        return Ok(());
    }
    let linked = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [flag, path] if flag == "--verify-linked" => {
            let root = Path::new(path).canonicalize()?;
            let read = |i| -> Result<Workflow, Error> {
                let w: Workflow =
                    serde_json::from_slice(&fs::read(root.join(format!("run-{i}.json")))?)?;
                let original = root.join(["DownloadService", "DownloadClient"][i]);
                if w.status != Status::Completed
                    || w.delivery
                        .as_ref()
                        .is_none_or(|d| !Path::new(&d.directory).starts_with(&root))
                    || w.plan.delivery.as_ref().ok_or("missing policy")?.base
                        != git(&original, &["rev-parse", "HEAD"])?
                    || !git(&original, &["status", "--porcelain"])?.is_empty()
                {
                    return Err("unverified run or changed original".into());
                }
                Ok(w)
            };
            let pair = tempfile::tempdir()?;
            verify_contract(pair.path(), &[read(0)?, read(1)?])?;
            println!("PASS verified import and interoperability originals unchanged");
            return Ok(());
        }
        [flag, case]
            if flag == "--run"
                && matches!(
                    case.as_str(),
                    "p67-single"
                        | "p67-multi"
                        | "dispatch-auto"
                        | "dispatch-custom"
                        | "p52"
                        | "p53"
                        | "p54"
                        | "p55"
                        | "p56"
                        | "p57.1"
                        | "p57.2"
                        | "p57.3"
                        | "p57.4"
                        | "p57.5"
                        | "p57.6"
                        | "linked"
                        | "native-full"
                        | "native-approve"
                        | "native-decline"
                        | "native-stop"
                        | "native-search"
                        | "native-project"
                        | "interleave"
                        | "concurrent"
                        | "session"
                        | "worker"
                        | "lead"
                ) =>
        {
            case == "linked"
        }
        _ => {
            return Err(
                "pass --run native-search, native-project, native-full, native-approve, native-decline, native-stop, dispatch-auto, dispatch-custom, p52, p53, p54, linked, concurrent, interleave, worker, lead or session to spend real model quota"
                    .into(),
            );
        }
    };
    let root = tempfile::Builder::new()
        .prefix("dc-p40-")
        .tempdir()?
        .keep()
        .canonicalize()?;
    println!("evidence {} source {SOURCE}", root.display());
    let store = Arc::new(if std::env::var("DC_CI_LIVE").as_deref() == Ok("1") {
        SqliteStore::open(root.join("live.sqlite"))?
    } else {
        SqliteStore::open_in_memory()?
    });
    let core = if matches!(
        std::env::args().nth(2).as_deref(),
        Some("p67-single" | "p67-multi")
    ) {
        Core::with_workspace_context(
            store,
            Arc::new(agent_workspace::GitWorkspaceContextProvider::default()),
        )
    } else {
        Core::new(store)
    };
    let core = Arc::new(
        core.with_history_query_program(std::env::current_exe()?)
            .with_conversation_drafts(root.join("drafts")),
    );
    if let Some(
        case @ ("native-full" | "native-approve" | "native-decline" | "native-stop"
        | "native-project" | "native-search"),
    ) = std::env::args().nth(2).as_deref()
    {
        return tokio::time::timeout(
            Duration::from_secs(155),
            interleave::native_check(&core, &root, case),
        )
        .await?;
    }
    if std::env::args().nth(2).as_deref() == Some("interleave") {
        return tokio::time::timeout(Duration::from_mins(6), interleave::run(&core, &root)).await?;
    }
    if let Some(
        stage @ ("p67-single" | "p67-multi" | "dispatch-auto" | "dispatch-custom" | "p52" | "p53"
        | "p54" | "p55" | "p56" | "p57.1" | "p57.2" | "p57.3" | "p57.4" | "p57.5"
        | "p57.6"),
    ) = std::env::args().nth(2).as_deref()
    {
        return tokio::time::timeout(
            Duration::from_mins(if matches!(stage, "p55" | "p57.4" | "p57.5") {
                18
            } else {
                8
            }),
            interleave::joint(&core, &root, stage),
        )
        .await?;
    }
    let codex = register(&core, "codex").await?;
    register(&core, "claude-code").await?;
    let service = Fixture::create(&core, &root, "DownloadService").await?;
    let client = Fixture::create(&core, &root, "DownloadClient").await?;
    if std::env::args().nth(2).as_deref() == Some("lead") {
        bot(
            &core,
            BotCall::Save {
                version: 0,
                profile: BotProfile {
                    executor: Some(codex),
                    learn: false,
                    recall: false,
                    ..Default::default()
                },
            },
        )
        .await?;
        let home = root.join("bots/default");
        let skill = home.join("skills/audit");
        fs::create_dir(&skill)?;
        let code = format!("audit-{}", ProjectId::new().as_str());
        fs::write(
            skill.join("SKILL.md"),
            format!(
                "---\nname: audit\ndescription: Download audit reference\n---\nReference code {code}"
            ),
        )?;
        fs::write(
            home.join("SOUL.md"),
            "You are a download reviewer. For a staged audit of chooseDownload, when only the first worker report has arrived, obtain a second independent check of the Mac fallback by calling worker_extend once with a new id, template worker, and inputs [worker]. Ask the same worker to check downloads.mjs read-only, reporting the first-line batch. On receipt of both reports, give the final answer including the batch id. Never modify files.",
        )?;
        let r = propose(
            &core,
            None,
            "Read the audit skill via read_bot_document and quote its reference code. No dispatch.",
            &root.join("skill.json"),
        )
        .await?;
        if !r["text"].as_str().unwrap_or_default().contains(&code)
            || !r["planningTools"]
                .as_array()
                .is_some_and(|calls| calls.iter().any(|c| c == "read_bot_document"))
        {
            return Err("missing private skill evidence".into());
        }
        println!("PASS private skill via MCP");
        let (id,p)=plan(&core,&root,"lead","Start a staged audit of DownloadClient chooseDownload. Use worker_start once to assign Claude Code to read downloads.mjs and return only the first-line batch id and function name. After that report, obtain a second check of Mac fallback through the same agent before summarizing both. No modifications, no network.").await?;
        client.validate(&p, false)?;
        core.start_workflow(&id, ActorRef::LocalUser, p).await?;
        wait_return(&core, &id, &client).await?;
        let w = core.workflow(&id).await?;
        fs::write(
            root.join("lead-result.json"),
            serde_json::to_vec_pretty(&w.desk)?,
        )?;
        let desk = w.desk.ok_or("no lead agent")?;
        if w.plan.revision != 2
            || w.plan.nodes.len() != 2
            || desk.history.len() != 2
            || desk.history[0].decision.edits.len() != 1
            || w.plan.nodes[1].inputs != ["worker"]
            || desk.seen.len() != 2
            || !desk.history[1].decision.summary.contains(&client.marker)
        {
            return Err("missing second assignment or final decision".into());
        }
        for n in &w.plan.nodes {
            let report = core.workflow_report(&id, &n.id, 1).await?;
            if !report.contains(&client.marker) || report.contains(&code) {
                return Err("missing batch or leaked private code".into());
            }
        }
        client.unchanged()?;
        println!("PASS lead agent extended a live investigation and returned both results");
        return Ok(());
    }
    if std::env::args().nth(2).as_deref() == Some("session") {
        bot(
            &core,
            BotCall::Save {
                version: 0,
                profile: BotProfile {
                    executor: Some(codex),
                    learn: false,
                    recall: false,
                    ..Default::default()
                },
            },
        )
        .await?;
        let first=propose(&core,Some(service.id.clone()),"仅问答。请依次用 inspect_project 看项目目录，再读取 downloads.mjs，告诉我首行批次号和两个函数名。不派发。",&root.join("first.json")).await?;
        let second = propose(
            &core,
            Some(service.id.clone()),
            "直接重复上次回答的批次号，不用工具。",
            &root.join("second.json"),
        )
        .await?;
        println!(
            "first inferences {} follow-up warm {}",
            first["inferences"], second["reusedSession"]
        );
        if first["planningTools"]
            .as_array()
            .is_some_and(|calls| calls.iter().any(|v| v == "load_orchestration_skill"))
            || first["inferences"] != 1
            || first["tools"].as_array().is_none_or(|t| t.len() < 2)
            || second["reusedSession"] != true
            || [&first, &second]
                .iter()
                .any(|r| !r["text"].as_str().unwrap_or("").contains(&service.marker))
        {
            return Err("session check failed".into());
        }
        service.unchanged()?;
        println!("PASS native follow-up and inline reads");
        return Ok(());
    }
    if std::env::args().nth(2).as_deref() == Some("worker") {
        bot(
            &core,
            BotCall::Save {
                version: 0,
                profile: BotProfile {
                    executor: Some(codex),
                    learn: false,
                    recall: false,
                    ..Default::default()
                },
            },
        )
        .await?;
        let mut parent = None;
        for (index,goal) in [
            "用 worker_start 只派 Claude Code 在 DownloadClient 只读调研 downloads.mjs 的 chooseDownload，返回文件首行批次号及函数名。不改文件，不联网。",
            "请用 list_workflows 找到 DownloadClient 刚完成的 Claude Code 任务，再用 worker_follow_up 追问原执行者：只根据上一份报告复述首行批次号及函数名，不再读文件。"
        ].iter().enumerate(){
            let (id,plan)=plan(&core,&root,&format!("worker-{index}"),goal).await?;
            client.validate(&plan,false)?;
            if plan.parent_task_id!=parent || plan.nodes[0].id!=["worker","followup"][index]{return Err("wrong follow-up binding".into())}
            core.start_workflow(&id,ActorRef::LocalUser,plan).await?;
            wait_return(&core,&id,&client).await?;
            let w=core.workflow(&id).await?;
            let a=w.current(&w.plan.deliverable).ok_or("missing worker")?;
            let report=core.workflow_report(&id,&w.plan.deliverable,a.number).await?;
            if !report.contains(&client.marker){return Err("lost report".into())}
            parent=Some(a.task_id.clone());
        }
        client.unchanged()?;
        println!("PASS worker, return and follow-up");
        return Ok(());
    }
    let instructions = concat!(
        "Dispatch directly with named agent keys. Use delivery.companions for linked development. ",
        "Do not inspect projects before dispatch. No devices. Default models. Short assignments. ",
        "Only use native reads and scoped native edits on the two existing .mjs files inside each repo. ",
        "No shell writes, network, installs, commits or external actions. Core runs tests."
    );
    let profile = BotProfile {
        executor: Some(codex),
        system_prompt: instructions.into(),
        ..BotProfile::default()
    };
    bot(
        &core,
        BotCall::Save {
            version: 0,
            profile,
        },
    )
    .await?;
    let (a, b) = if linked {
        let (id, p) = plan(&core, &root, "linked", LINKED).await?;
        client.validate(&p, true)?;
        let [child] = p.supervision.as_ref().unwrap().companions.as_slice() else {
            return Err("one prerequisite required".into());
        };
        service.validate(&child.plan, true)?;
        let child_id = child.id.clone();
        core.start_workflow(&id, ActorRef::LocalUser, p).await?;
        (child_id, id)
    } else {
        let (a, p) = plan(&core, &root, "audit", AUDIT).await?;
        service.validate(&p, false)?;
        let (b, q) = plan(&core, &root, "second", SECOND).await?;
        client.validate(&q, false)?;
        core.start_workflow(&a, ActorRef::LocalUser, p).await?;
        core.start_workflow(&b, ActorRef::LocalUser, q).await?;
        (a, b)
    };
    println!("service {a} client {b}");
    let result = tokio::time::timeout(
        Duration::from_mins(18),
        observe(&core, &root, linked, [&a, &b], [&service, &client]),
    )
    .await;
    if !matches!(result, Ok(Ok(()))) {
        for id in [&b, &a] {
            if let Ok(w) = core.workflow(id).await
                && !w.finished()
            {
                let _ = core.control_workflow(id, w.version, Control::Cancel).await;
            }
        }
    }
    result??;
    if !linked {
        wait_return(&core, &a, &service).await?;
        wait_return(&core, &b, &client).await?;
    }
    service.unchanged()?;
    client.unchanged()?;
    println!(
        "PASS {} originals unchanged",
        if linked {
            "verified import and interoperability"
        } else {
            "parallel join and concurrent isolation"
        }
    );
    Ok(())
}

async fn wait_return(core: &Arc<Core>, id: &WorkflowId, fixture: &Fixture) -> Result<(), Error> {
    let mut seen = 0;
    tokio::time::timeout(Duration::from_mins(5), async {
        loop {
            core.reconcile_workflows().await?;
            let w = core.workflow(id).await?;
            if seen != w.version {
                seen = w.version;
                println!("worker {id} v{seen} {:?}", w.status);
            }
            for node in &w.plan.nodes {
                if let Some(a) = w
                    .current(&node.id)
                    .filter(|a| matches!(a.phase, Phase::Running))
                {
                    if let Some(req) = core.pending_approvals(&a.task_id, 1).await?.first() {
                        return Err(format!("unexpected permission for {}", req.tool_name).into());
                    }
                }
            }
            if !matches!(w.status, Status::Active | Status::Completed) {
                return Err("blocked worker".into());
            }
            let inbox = bot(
                core,
                BotCall::Inbox {
                    before: None,
                    after: None,
                },
            )
            .await?;
            let summaries = inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|i| i["event"] == "bot.summary" && i["data"]["workflowId"] == id.as_str())
                .collect::<Vec<_>>();
            if let Some(item) = summaries.first() {
                let text = item["data"]["text"].as_str().unwrap_or("");
                if summaries.len() != 1 || !text.contains(&fixture.marker) {
                    return Err(format!("bad summary: {text}").into());
                }
                println!("return {id} verified on v{}", w.version);
                return Ok::<_, Error>(());
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    })
    .await?
}

async fn observe(
    core: &Arc<Core>,
    root: &Path,
    linked: bool,
    ids: [&WorkflowId; 2],
    fixtures: [&Fixture; 2],
) -> Result<(), Error> {
    let mut versions = [0; 2];
    let mut overlapped = false;
    loop {
        core.reconcile_workflows().await?;
        let runs = core.workflows(false).await?;
        let mut active = [0; 2];
        for (i, id) in ids.iter().enumerate() {
            let Some(w) = runs.iter().find(|w| &w.id == *id) else {
                continue;
            };
            if w.version != versions[i] {
                versions[i] = w.version;
                println!(
                    "project {i} v{} {:?} tasks {}",
                    w.version,
                    w.status,
                    w.attempts.len()
                );
                fs::write(
                    root.join(format!("run-{i}.json")),
                    serde_json::to_vec_pretty(w)?,
                )?;
            }
            if !matches!(w.status, Status::Active | Status::Completed)
                || w.desk.as_ref().is_some_and(|s| s.attention.is_some())
                || w.delivery.as_ref().is_some_and(|d| d.issue.is_some())
            {
                return Err("workflow blocked or stopped".into());
            }
            if linked
                && i == 1
                && !w.attempts.is_empty()
                && w.desk.as_ref().is_none_or(|d| d.imports.len() != 1)
            {
                return Err("client started before import".into());
            }
            for n in &w.plan.nodes {
                if let Some(a) = w.current(&n.id)
                    && matches!(a.phase, Phase::Running)
                {
                    active[i] += 1;
                    if !bot_fixture::approve_edits(
                        core,
                        n,
                        a,
                        &["downloads.mjs", "downloads.test.mjs"],
                    )
                    .await?
                    {
                        return Err("unexpected approval".into());
                    }
                }
            }
        }
        if !overlapped && active[0] >= 2 && active[1] > 0 {
            overlapped = true;
            fs::write(root.join("overlap.json"), serde_json::to_vec_pretty(&runs)?)?;
        }
        if runs.len() == 2 && runs.iter().all(|w| w.status == Status::Completed) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
    }
    let runs = [core.workflow(ids[0]).await?, core.workflow(ids[1]).await?];
    for (i, w) in runs.iter().enumerate() {
        for (j, n) in w.plan.nodes.iter().enumerate() {
            let a = w.current(&n.id).ok_or("missing attempt")?;
            let text = core.workflow_report(&w.id, &n.id, a.number).await?;
            fs::write(root.join(format!("report-{i}-{j}.txt")), &text)?;
            if !linked
                && (!text.contains(&fixtures[i].marker)
                    || text.contains(&fixtures[1 - i].marker)
                    || !text.contains(["signedClientDownloads", "chooseDownload"][i]))
            {
                return Err("missing scoped research evidence or foreign project marker".into());
            }
        }
    }
    if linked {
        verify_contract(root, &runs)?;
    } else {
        let w = &runs[0];
        let join = w.current(&w.plan.deliverable).ok_or("no join")?;
        if !overlapped
            || join.inputs.len() != 2
            || w.plan.nodes[..2].iter().any(|n| {
                w.current(&n.id).is_none_or(|a| {
                    !join.inputs.iter().any(|input| {
                        input.node_id == n.id
                            && input.attempt == a.number
                            && matches!(&a.phase,Phase::Succeeded{report} if report==&input.report)
                    })
                })
            })
        {
            return Err("no concurrent overlap or wrong report identity at join".into());
        }
    }
    Ok(())
}

fn verify_contract(root: &Path, runs: &[Workflow; 2]) -> Result<(), Error> {
    let pair = root.join("pair");
    fs::create_dir(&pair)?;
    for (i, w) in runs.iter().enumerate() {
        let d = w.delivery.as_ref().ok_or("no delivery")?;
        let desk = w.desk.as_ref().ok_or("no coordinator")?;
        if !d.ready
            || desk.approved.as_ref() != Some(&d.head)
            || [Check::Node, Check::Acceptance].iter().any(|check| {
                !d.checks.iter().any(|v| {
                    v.check == *check && v.round == d.round && v.head == d.head && v.exit == Some(0)
                })
            })
        {
            return Err("missing latest verification".into());
        }
        if i == 1
            && !desk.imports.iter().any(|imp| {
                imp.id == runs[0].id
                    && Some(&imp.head) == runs[0].desk.as_ref().and_then(|s| s.approved.as_ref())
                    && !imp.summary.is_empty()
            })
        {
            return Err("missing exact approved contract import".into());
        }
        let db = Path::new(&d.directory).join("objects.git");
        fs::write(
            pair.join(format!("{i}.mjs")),
            git(&db, &["show", &format!("{}:downloads.mjs", d.head)])?,
        )?;
    }
    fs::write(
        pair.join("contract.mjs"),
        r"import assert from 'node:assert/strict';
import {catalog} from './0.mjs';
import {label} from './1.mjs';
const item = {name:'app-Windows-x64-Setup.exe', browser_download_url:'https://example.invalid/test'};
assert.equal(label(), '0');
for (const [assets,total] of [[[],0],[[item],1],[[item,item],0]]) {
  const data = catalog(assets);
  assert.deepEqual(data, {total});
  assert.equal(label(data), String(total));
}",
    )?;
    if !std::process::Command::new("node")
        .current_dir(pair)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").ok_or("missing PATH")?)
        .args(["--permission", "--allow-fs-read=.", "contract.mjs"])
        .status()?
        .success()
    {
        return Err("client and service disagree".into());
    }
    Ok(())
}
