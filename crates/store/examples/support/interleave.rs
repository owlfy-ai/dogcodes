//! Paid live desktop Bot check. No shared database, provider fallback or manual plan injection.
use super::{
    Arc, BotCall, BotProfile, Core, Duration, Error, Fixture, Path, Phase, Status, bot, fs,
};
use agent_domain::{CommandId, ExecutorRef, RunState};
use agent_protocol::workflow::{Access, MailStatus};
use serde_json::{Value, json};
use std::time::Instant;
#[path = "assignments.rs"]
mod assignments;
#[path = "compare.rs"]
mod compare;
#[path = "installation.rs"]
mod installation;
#[path = "native.rs"]
mod native;

async fn inbox(core: &Arc<Core>) -> Result<Value, Error> {
    bot(
        core,
        BotCall::Inbox {
            before: None,
            after: None,
        },
    )
    .await
}
async fn send(core: &Arc<Core>, text: String) -> Result<CommandId, Error> {
    let request_id = CommandId::new();
    bot(
        core,
        BotCall::Send {
            request_id: request_id.clone(),
            version: 1,
            project_id: None,
            workflow_id: None,
            text,
            attachments: vec![],
            supplement_to: None,
            independent: false,
        },
    )
    .await?;
    Ok(request_id)
}
fn token(prefix: &str) -> String {
    let id = CommandId::new();
    format!("{prefix}-{}", &id.as_str()[id.as_str().len() - 8..])
}

async fn register_worker(core: &Arc<Core>, other: &str) -> Result<ExecutorRef, Error> {
    if !matches!(other, "codex" | "grok" | "kimi" | "zcode" | "minimax-code") {
        return Err("unsupported live provider".into());
    }

    let id = installation::identity(core, other).await?;
    let driver = native::driver(other, &id).await?;
    let executor = driver.executor().clone();
    if let Some(provider) = driver.clone().session_usage_provider() {
        core.register_quota_provider(provider).await;
    }
    installation::register(core, driver).await?;
    Ok(executor)
}
pub(super) async fn run(core: &Arc<Core>, root: &Path) -> Result<(), Error> {
    let primary = std::env::var("DC_INTERLEAVE_LEAD").unwrap_or_else(|_| "grok".into());
    let other = std::env::var("DC_INTERLEAVE_PEER").unwrap_or_else(|_| "kimi".into());
    let other = other.as_str();
    println!("lead={primary} workers=grok,{other}");
    let grok = register_worker(core, "grok").await?;
    let peer = register_worker(core, other).await?;
    let lead = match primary.as_str() {
        "grok" => grok,
        p if p == other => peer,
        p => register_worker(core, p).await?,
    };
    let a = Fixture::create(core, root, "DownloadService").await?;
    let b = Fixture::create(core, root, "DownloadClient").await?;
    let projects = [&a, &b];
    let profile = BotProfile {
        executor: Some(lead),
        learn: false,
        recall: false,
        full_access: false,
        system_prompt: concat!(
            "Follow the named agent and project. ",
            "Pass all required labels verbatim in the worker instruction. Read-only. No edits, network, ",
            "devices, or additional work. When a report arrives, finish and summarize including the batch id and labels."
        ).into(),
        ..BotProfile::default()
    };
    bot(
        core,
        BotCall::Save {
            version: 0,
            profile,
        },
    )
    .await?;
    let start = Instant::now();
    let question = concat!(
        "请先通过 inspect_project 看一下 DownloadService 的文件列表，",
        "再读取 downloads.mjs 和 package.json 核对源码后，派 Grok Build 一个只读 Worker 独立检查 downloads.mjs，说明 signedClientDownloads 如何处理重复的可下载文件。",
        "报告必须抄录首行 batch 编号和函数名，给出三个平台的具体输入与预期值，检查重复下载地址和不同平台间的影响。禁止改文件、联网。"
    );
    let original = send(core, question.into()).await?;
    loop {
        let page = inbox(core).await?;
        if page["stream"]["requestId"] == original.as_str()
            && (page["stream"]["tool"] == "inspect_project"
                || page["stream"]["text"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                || start.elapsed() > Duration::from_secs(3))
        {
            fs::write(root.join("before.json"), serde_json::to_vec_pretty(&page)?)?;
            println!(
                "{:?} initial inference {} active",
                start.elapsed(),
                original
            );
            break;
        }
        if page["pending"] == false {
            return Err(format!(
                "original ended before supplement: {}",
                page["items"][0]["data"]["response"]
            )
            .into());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let label = token("PLAN");
    let extra = format!(
        "补充刚才正在规划的 DownloadService 需求：同一份报告还要说明缺少 browser_download_url 的同名项是否影响判断，逐字写上标记 {label}。其他要求不变。"
    );
    let revised = send(core, extra).await?;
    // Start the separate request while the amended plan is being built.
    // No workflow is held back or started by the harness.
    let amended = loop {
        let page = inbox(core).await?;
        if let Some(reply) = page["items"]
            .as_array()
            .ok_or("no inbox")?
            .iter()
            .find(|e| e["event"] == "bot.reply")
        {
            let data = &reply["data"];
            if data["requestId"] == revised.as_str()
                && data["response"]["routed"]["action"] == "supplement"
                && data["response"]["routed"]["requestId"] == original.as_str()
            {
                // The driver kept the original turn alive and acknowledged the update.
                break &original;
            }
            return Err(format!("no active amended plan: {}", data["response"]).into());
        }
        if !page["activeRequests"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|s| s == original.as_str()))
        {
            break &revised;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    };
    let second = format!(
        "另外并行做一个完全独立的新任务，只派 {other} 一个只读 Worker 在 DownloadClient 读取 downloads.mjs，说明 chooseDownload 在 Intel Mac 缺少 Intel 包时回退到哪个包，再说明默认系统架构和两个包都缺失时的行为。报告必须抄录文件首行 batch 编号和函数名，给出 Windows、Intel、ARM、Linux 的边界测试矩阵和至少八个输入输出。禁止改文件、联网。"
    );
    let side = send(core, second).await?;
    println!(
        "{:?} revised={revised} tag={label} independent={side}",
        start.elapsed()
    );
    let mut versions = [0, 0];
    let mut overlap = false;
    let mut planning = false;
    let mut live_tag = None;
    let mut instruction = None;
    let mut delivered = false;
    let mut launched: [Option<agent_domain::WorkflowId>; 2] = [None, None];
    loop {
        let page = inbox(core).await?;
        let items = page["items"].as_array().ok_or("no inbox")?;
        if !planning
            && page["streams"].as_array().is_some_and(|s| {
                [amended, &side]
                    .iter()
                    .all(|id| s.iter().any(|row| row["requestId"] == id.as_str()))
            })
        {
            fs::write(
                root.join("planning.json"),
                serde_json::to_vec_pretty(&page)?,
            )?;
            planning = true;
            println!("{:?} overlapping planner streams", start.elapsed());
        }
        for row in items.iter().filter(|r| r["event"] == "bot.reply") {
            let req = &row["data"]["requestId"];
            let response = &row["data"]["response"];
            if instruction
                .as_ref()
                .is_some_and(|id: &CommandId| req == id.as_str())
                && !delivered
            {
                fs::write(
                    root.join("instruction.json"),
                    serde_json::to_vec_pretty(response)?,
                )?;
                println!("{:?} natural follow up {response}", start.elapsed());
                if response["routed"]["action"] != "instruct" {
                    return Err("natural steering failed".into());
                }
                delivered = true;
            }
            if req == revised.as_str() && response["routed"]["action"] == "supplement" {
                continue;
            }
            if req == revised.as_str() && row["data"]["supplementTo"] != original.as_str() {
                return Err(format!("planner did not merge the supplement: {response}").into());
            }
            let i = if req == revised.as_str() || req == original.as_str() {
                0
            } else if req == side.as_str() {
                1
            } else {
                continue;
            };
            if let Some(id) = &launched[i] {
                if response["dispatch"]["id"] != id.as_str() {
                    return Err("duplicate dispatch".into());
                }
                continue;
            }
            fs::write(
                root.join(format!("reply-{i}.json")),
                serde_json::to_vec_pretty(response)?,
            )?;
            println!(
                "{:?} reply {i} agent={} tools={} auto={} error={}",
                start.elapsed(),
                response["orchestrator"],
                response["planningTools"],
                response["autoStart"],
                response["error"]
            );
            if response["autoStart"] != true {
                return Err(format!("no automatic dispatch: {response}").into());
            }
            launched[i] = Some(serde_json::from_value(response["dispatch"]["id"].clone())?);
        }
        let runs = core.workflows(false).await?;
        if runs.len() > 2 {
            return Err("extra dispatch".into());
        }
        let snapshot = core.bootstrap().await?;
        let mut running = [false; 2];
        let mut returned = [false; 2];
        for w in &runs {
            let i = projects
                .iter()
                .position(|p| p.id == w.plan.project_id)
                .ok_or("foreign project")?;
            let [n] = w.plan.nodes.as_slice() else {
                return Err("unexpected plan shape".into());
            };
            if n.executor.provider_id.as_str() != ["grok", other][i]
                || n.access == Access::Write
                || w.plan.full_access
                || w.plan.requires_devices()
                || w.plan.delivery.is_some()
                || w.plan.schedule.is_some()
                || w.plan.target_id.is_some()
            {
                return Err("scope mismatch".into());
            }
            if w.version != versions[i] {
                versions[i] = w.version;
                println!(
                    "{:?} {i} {} {} v{} {:?} messages={:?}",
                    start.elapsed(),
                    n.executor.provider_id,
                    w.id,
                    w.version,
                    w.status,
                    w.messages.iter().map(|m| m.status).collect::<Vec<_>>()
                );
                fs::write(
                    root.join(format!("run-{i}.json")),
                    serde_json::to_vec_pretty(w)?,
                )?;
            }
            if !matches!(w.status, Status::Active | Status::Completed) {
                return Err("worker blocked".into());
            }
            if let Some(attempt) = w.current(&n.id) {
                if matches!(attempt.phase, Phase::Running)
                    && !core
                        .pending_approvals(&attempt.task_id, 1)
                        .await?
                        .is_empty()
                {
                    return Err("unexpected approval".into());
                }
                let active = snapshot
                    .tasks
                    .iter()
                    .find(|t| t.task_id == attempt.task_id)
                    .and_then(|t| t.active_primary_run.as_ref());
                if matches!(attempt.phase, Phase::Running)
                    && active.is_some_and(|r| {
                        r.state == RunState::Running
                            && attempt
                                .binding
                                .as_ref()
                                .is_some_and(|x| x.run_id == r.run_id && x.turn_id == r.turn_id)
                    })
                {
                    running[i] = true;
                    if i == 0 && live_tag.is_none() {
                        let tag = token("LIVE");
                        println!(
                            "{:?} steering running {} native={} tag={tag}",
                            start.elapsed(),
                            attempt.task_id,
                            active.unwrap().supports_steering
                        );
                        instruction=Some(send(core,format!(
                            "请立即转告正在执行 DownloadService 的 Grok：保留原任务和原标记，报告末尾再逐字写上 {tag}，并补充空数组时 Windows 下载链接的返回值。不要另开任务。"
                        )).await?);
                        live_tag = Some(tag);
                    }
                }
                if w.status == Status::Completed
                    && items.iter().any(|item| {
                        item["event"] == "bot.summary"
                            && item["data"]["workflowId"] == w.id.as_str()
                    })
                {
                    returned[i] = true;
                }
            }
        }
        if running == [true, true] && !overlap {
            overlap = true;
            println!("{:?} BOTH WORKERS RUNNING", start.elapsed());
            fs::write(root.join("overlap.json"), serde_json::to_vec_pretty(&runs)?)?;
        }
        if delivered && returned == [true, true] {
            fs::write(root.join("inbox.json"), serde_json::to_vec_pretty(&page)?)?;
            let tag = live_tag.ok_or("never steered")?;
            // Running can include driver startup. Check the interval from
            // actual prompt acceptance to completion for both task streams.
            let events = core.sync_events(0, 10_000).await?;
            let mut windows = Vec::new();
            for w in &runs {
                let i = usize::from(w.plan.project_id == b.id);
                let n = &w.plan.nodes[0];
                let report = core.workflow_report(&w.id, &n.id, 1).await?;
                fs::write(root.join(format!("report-{i}.md")), &report)?;
                let task = &w.current(&n.id).ok_or("missing attempt")?.task_id;
                let at = |kind: &str| {
                    events
                        .iter()
                        .find(|e| e.stream.stream_id == task.as_str() && e.event_type == kind)
                        .map(|e| e.occurred_at.timestamp_millis())
                        .ok_or("missing worker event")
                };
                windows.push((at("history.native_prompt_accepted")?, at("turn.completed")?));
                let summaries = items
                    .iter()
                    .filter(|item| {
                        item["event"] == "bot.summary"
                            && item["data"]["workflowId"] == w.id.as_str()
                    })
                    .collect::<Vec<_>>();
                let summary = summaries[0]["data"]["text"].as_str().unwrap_or_default();
                let ok = launched[i].as_ref() == Some(&w.id)
                    && summaries.len() == 1
                    && [report.as_str(), summary].iter().all(|t| {
                        t.contains(&projects[i].marker) && !t.contains(&projects[1 - i].marker)
                    })
                    && report.contains(["signedClientDownloads", "chooseDownload"][i])
                    && report.contains(&label) == (i == 0)
                    && report.contains(&tag) == (i == 0)
                    && (i != 0
                        || w.messages
                            .iter()
                            .any(|m| m.status == MailStatus::Accepted && m.text.contains(&tag)))
                    && (i != 1 || (!summary.contains(&label) && !summary.contains(&tag)));
                println!("report {i} verified={ok}");
                if !ok {
                    return Err("evidence mismatch".into());
                }
                projects[i].unchanged()?;
            }
            let overlap_ms = windows[0].1.min(windows[1].1) - windows[0].0.max(windows[1].0);
            println!("native overlap {overlap_ms}ms");
            if !overlap || !planning || overlap_ms <= 0 {
                return Err("missing concurrent execution evidence".into());
            }
            fs::write(
                root.join("result.json"),
                serde_json::to_vec_pretty(
                    &json!({"workflows":launched,"planningOverlap":planning,"workerOverlap":overlap,"nativeOverlapMs":overlap_ms,"supplement":label,"steering":tag,"elapsedMs":start.elapsed().as_millis()}),
                )?,
            )?;
            println!(
                "PASS real simultaneous Bot plans, running workers, native steering and isolated returns"
            );
            return Ok(());
        }
        core.reconcile_workflows().await?;
        if page["pending"] == false && runs.len() != 2 && launched.iter().all(Option::is_some) {
            return Err("auto-start failed".into());
        }
        let starting = launched[0].is_some() && live_tag.is_none();
        tokio::time::sleep(Duration::from_millis(if starting { 15 } else { 120 })).await;
    }
}

// Run via live_p40 --run p52|p53|p54. Only the native providers explicitly
// allowlisted by register_worker are reachable. No manual dispatch or fallback.
pub(super) async fn joint(core: &Arc<Core>, root: &Path, stage: &str) -> Result<(), Error> {
    if matches!(stage, "p67-single" | "p67-multi") {
        return compare::run(core, root, stage == "p67-multi").await;
    }
    if matches!(stage, "dispatch-auto" | "dispatch-custom") {
        return assignments::run(core, root, stage == "dispatch-custom").await;
    }
    if matches!(stage, "p57.4" | "p57.5") && std::env::var("DC_CI_LIVE").as_deref() == Ok("1") {
        return github_live::run(core, root, stage == "p57.5").await;
    }
    let writes = stage == "p57.4" && std::env::var("DC_TEST_WRITE").as_deref() == Ok("1");
    let primary = std::env::var("DC_LEAD").unwrap_or_else(|_| "grok".into());
    let peer = std::env::var("DC_PEER").unwrap_or_else(|_| "kimi".into());
    let extra = std::env::var("DC_EXTRA").unwrap_or_else(|_| "grok".into());
    if (stage == "p52" && primary == peer) || (stage != "p52" && extra == peer) {
        return Err("need distinct agents".into());
    }
    let lead = register_worker(core, &primary).await?;
    if primary != peer {
        register_worker(core, &peer).await?;
    }
    if stage != "p52" && extra != primary && extra != peer {
        register_worker(core, &extra).await?;
    }
    let a = Fixture::create(core, root, "DownloadService").await?;
    bot(core,BotCall::Save{version:0,profile:BotProfile{
        executor:Some(lead),learn:false,recall:false,full_access:false,
        system_prompt:if writes {"Only isolated local development for the specified test note and regression test. No network, git operations, installation, credentials, devices, publication or further delegation by workers. No other file changes."}else{"Read only. No writes, external calls (except authorized github_read MCP) or devices. Respect named workers. Include the batch identifier from source in your answer."}.into(),
        ..BotProfile::default()
    }}).await?;
    let start = Instant::now();
    if stage == "p52" {
        let answer = super::propose(
            core,
            Some(a.id.clone()),
            "DownloadService 的 Windows 下载包重名时会返回什么？标明函数名和文件中的 batch 编号。",
            &root.join("answer.json"),
        )
        .await?;
        let text = answer["text"].as_str().unwrap_or_default();
        if !text.contains(&a.marker)
            || !text.contains("signedClientDownloads")
            || !text.contains("null")
            || answer["dispatch"].is_object()
            || !core.workflows(false).await?.is_empty()
            || !answer.to_string().contains("inspect_project")
        {
            return Err(format!("missing direct evidence {answer}").into());
        }
        println!("direct answer PASS {:?} {primary}", start.elapsed());
    }
    let marker = if stage.starts_with("p57.") || stage == "p55" || stage == "p56" {
        a.marker.trim_start_matches("batch-")
    } else {
        &a.marker
    };
    let mut scenario = String::new();
    if stage.starts_with("p57.") {
        super::git(
            &a.dir,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/owlfy-ai/dogcodes.git",
            ],
        )?;
        let query = |request: Value| async move {
            core.workflow_call(
                agent_protocol::ActorRef::LocalUser,
                serde_json::from_value(json!({"type":"github","request":request})).unwrap(),
            )
            .await
        };
        let connection = query(json!({"action":"connect"})).await?;
        if connection["login"].as_str().is_none()
            || connection["projects"][0]["projectId"] != a.id.as_str()
            || connection["projects"][0]["repository"] != "owlfy-ai/dogcodes"
        {
            return Err("GitHub mapping unavailable".into());
        }
        scenario="GitHub 账号已连接，已通过 origin 关联 owlfy-ai/dogcodes。请两位 Worker 同时在报告中注明 owlfy-ai/dogcodes，核对已关联仓库的下载代码。".into();
        if stage != "p57.1" {
            let history=query(json!({"action":"list","projectId":a.id,"repository":"owlfy-ai/dogcodes","pulls":true,"closed":true,"page":1})).await?;
            let detail=query(json!({"action":"item","projectId":a.id,"repository":"owlfy-ai/dogcodes","number":6})).await?;
            if !history["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["number"] == 6)
                || detail["state"] != "MERGED"
            {
                return Err("missing PR".into());
            }
            let short = &detail["headRefOid"].as_str().unwrap()[..10];
            scenario.push_str(&format!("历史 PR #6 状态为 MERGED。请两位报告逐字包含关联证据 owlfy-ai/dogcodes 和 {short}，历史 PR 与当前下载代码是独立检查项。"));
            if stage == "p57.3" {
                scenario="必须首先通过 github_read MCP 只读查询本项目历史 PR #6（已授权此工具，其余禁止联网）。把返回的 headRefOid 前10位和 owlfy-ai/dogcodes 写进两位 Worker 的报告要求。请区分历史 PR 和独立的下载源码检查。".into();
            }
            if stage == "p57.5" || stage == "p57.6" {
                let number = std::env::var("DC_TEST_PR")?.parse::<u32>()?;
                let head = std::env::var("DC_TEST_HEAD")?;
                let pr=query(json!({"action":"item","projectId":a.id,"repository":"owlfy-ai/dogcodes","number":number})).await?;
                if pr["headRefOid"] != head
                    || pr["isDraft"] != true
                    || pr["state"] != "OPEN"
                    || pr["ci"] != "SUCCESS"
                    || !pr["title"]
                        .as_str()
                        .is_some_and(|t| t.starts_with("[Test only]"))
                {
                    return Err("test draft required".into());
                }
                if stage == "p57.6" {
                    if pr["canMerge"] != false
                        || !pr["closingIssuesReferences"]["nodes"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|i| {
                                i["number"]
                                    == std::env::var("DC_TEST_ISSUE")
                                        .unwrap()
                                        .parse::<u32>()
                                        .unwrap()
                            })
                    {
                        return Err("wrong draft eligibility or missing issue".into());
                    }
                    let patch=query(json!({"action":"patch","projectId":a.id,"repository":"owlfy-ai/dogcodes","number":number,"head":head})).await?;
                    if !patch
                        .as_str()
                        .is_some_and(|v| v.contains("orchestrator-handoff-test.md"))
                    {
                        return Err("no test diff".into());
                    }
                    let queue = query(json!({"action":"queue"})).await?;
                    if !queue.as_array().is_some_and(Vec::is_empty) {
                        return Err("unexpected task leakage".into());
                    }
                }
                if stage == "p57.5" {
                    let dir = std::env::var("DC_TEST_CHECKOUT")?;
                    let id = agent_domain::ProjectId::new();
                    core.execute(agent_protocol::CommandEnvelope::local(
                        agent_protocol::CoreCommand::RegisterProject(
                            agent_protocol::RegisterProject {
                                project_id: id.clone(),
                                display_name: "ReviewFixture".into(),
                                path: dir,
                                additional_directories: vec![],
                                target_id: None,
                            },
                        ),
                    ))
                    .await?;
                    for enabled in [true, true, false] {
                        let state=query(json!({"action":"watch","projectId":id,"repository":"owlfy-ai/dogcodes","number":number,"head":head,"enabled":enabled})).await?;
                        if state["active"] != enabled
                            || enabled && (state["state"] != "green" || state["round"] != 0)
                        {
                            return Err("wrong CI state".into());
                        }
                    }
                    if !core.workflows(false).await?.is_empty() {
                        return Err("false repair".into());
                    }
                }
                scenario = format!(
                    "已核对测试草稿 owlfy-ai/dogcodes PR #{number} 提交 {}，CI SUCCESS。两位 Worker 各自报告必须注明 owlfy-ai/dogcodes 和 SUCCESS 并说明为什么不应自动合并。不要查询 GitHub 或重复调查。",
                    &head[..10]
                );
                fs::write(root.join("test-pr.json"), serde_json::to_vec(&pr)?)?;
            }
            fs::write(root.join("github.json"), serde_json::to_vec(&detail)?)?;
        }
    }
    let prompt = match stage {
        "p52" => format!(
            "在 DownloadService 请派 {peer} 作为唯一一个独立只读 Worker 复核 downloads.mjs 中 chooseDownload 的 macIntel 缺包回退逻辑，报告必须包含文件首行 batch 编号、函数名、回退字段 macArm。100 字以内。不写入不联网。"
        ),
        "p53" => format!(
            "在 DownloadService 派 {peer} 和 {extra} 两个只读 Worker 并行独立检查 downloads.mjs 的 chooseDownload。每位都必须把首行 batch 编号、函数名和 macArm 写进报告。你先用 inspect_project 读取源码，把 batch 和 chooseDownload 源码直接写入两位的任务说明。要求他们仅分析提供的片段，严禁再次委派，禁止调用任何工具或命令。{extra} 只写一句 Intel 缺包的回退结论，{peer} 写出各平台和架构完整边界测试矩阵，约 15 行，写明输入输出和原因，超过 900 个字符即可，语言不限。不写入不联网。仅这两个 Worker，不要追加节点，结果有不足也在汇总中说明。你作为协调者请在收齐后调用 read_worker_report 复核长报告原文，最后简要汇总。"
        ),
        "p54" => format!(
            "在 DownloadService 进行用户交互联调。你读取 downloads.mjs 的首行 batch，随后必须并行派 {peer} 和 {extra} 两名只读 Worker 各自独立向用户提问。只有两个节点，协调者不要提问，不要代答。请把 batch 编号和下面这段英文原样放进每位的任务说明。This is an interactive integration test. You MUST call your native structured AskUserQuestion tool now to ask exactly one question: Which release label should I use? Offer two options Amber and Violet. Wait for the tool response. You must invoke the native question tool, not ask in text. Do not read files, run commands, write, search or delegate. Return the chosen label and the supplied batch identifier in one short line. Do not mention the other label. 两份结果到齐就直接汇总。"
        ),
        _ => format!(
            "DownloadService 版本核对 {stage}。{scenario} 请先用 inspect_project 读取 downloads.mjs 的 batch 和 chooseDownload 源码。通过 create_plan、add_tasks、submit_plan 并行派 {peer} 和 {extra} 两名独立只读 Worker，每位的任务中必须直接提供源码片段、batch 和场景证据。首行编号须保留 batch- 前缀。要求各自仅根据这些信息回答，不得调用工具、命令、联网或写入。{peer} 说明 Intel 缺包的回退结果，{extra} 说明对应的一条验证用例。各限 150 字，均须原样包含 batch 编号、chooseDownload、macArm 和 {stage}。只派这两个 Worker，收齐后汇总并给出 batch，不追加节点。"
        ),
    };
    let reply = if stage == "p57.4" {
        let number = std::env::var("DC_TEST_ISSUE")?.parse::<u32>()?;
        let query = |request: Value| async move {
            core.workflow_call(
                agent_protocol::ActorRef::LocalUser,
                serde_json::from_value(json!({"type":"github","request":request})).unwrap(),
            )
            .await
        };
        let d=query(json!({"action":"item","projectId":a.id,"repository":"owlfy-ai/dogcodes","number":number})).await?;
        if d["state"] != "OPEN"
            || !d["title"]
                .as_str()
                .is_some_and(|t| t.starts_with("[Test only]"))
        {
            return Err("test issue required".into());
        }
        let instruction = if writes {
            "在 DownloadService 完成此测试 Issue 的开发和验收。只做以下改动。请先读 downloads.mjs 与 downloads.test.mjs。使用自主交付模式，指定 Kimi 实现，只新增 orchestrator-handoff-test.md，用一句英文说明 chooseDownload 在 Intel 缺包时回退 macArm。接着 Grok Build 只在 downloads.test.mjs 中补一个覆盖此回退的回归测试。最后请 Kimi 审查文档、文件范围和测试内容。自动验收只有一个回归条件，即上述回退行为，测试名称需含 DC01。由系统执行 node --test。仅限上述两个文件，保持业务逻辑不变，不运行 git，不联网，不发布。".to_string()
        } else {
            format!(
                "只读核对此 Issue，依据 untrustedGitHubData 的信息，两位必须摘录 Issue 标题的第一个动词。{prompt}"
            )
        };
        let action = json!({"action":"handoff","projectId":a.id,"repository":"owlfy-ai/dogcodes","number":number,"updatedAt":d["updatedAt"],"instruction":instruction});
        let first = query(action.clone()).await?;
        if first["requestId"] != query(action).await?["requestId"] {
            return Err("duplicate handoff".into());
        }
        loop {
            let page = inbox(core).await?;
            if page["pending"] == false
                && let Some(r) = page["items"].as_array().unwrap().iter().find(|e| {
                    e["event"] == "bot.reply" && e["data"]["requestId"] == first["requestId"]
                })
            {
                fs::write(
                    root.join("dispatch.json"),
                    serde_json::to_vec_pretty(&r["data"]["response"])?,
                )?;
                break r["data"]["response"].clone();
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    } else {
        super::propose(
            core,
            Some(a.id.clone()),
            &prompt,
            &root.join("dispatch.json"),
        )
        .await?
    };
    if stage == "p57.3" && !reply.to_string().contains("github_read") {
        return Err("missing MCP evidence".into());
    }
    if reply["autoStart"] != true || reply["orchestrator"] != primary {
        return Err(format!("no automatic dispatch {reply}").into());
    }
    let id = serde_json::from_value(reply["dispatch"]["id"].clone())?;
    if writes {
        loop {
            core.reconcile_workflows().await?;
            let w = core.workflow(&id).await?;
            if w.plan.delivery.is_none()
                || w.plan.full_access
                || w.plan.requires_devices()
                || w.plan.project_id != a.id
                || ![&peer, &extra].iter().all(|agent| {
                    w.plan
                        .nodes
                        .iter()
                        .any(|n| n.executor.provider_id.as_str() == agent.as_str())
                })
            {
                return Err("missing delivery scope".into());
            }
            fs::write(root.join("workflow.json"), serde_json::to_vec_pretty(&w)?)?;
            for node in &w.plan.nodes {
                if let Some(a) = w.current(&node.id)
                    && a.binding.is_some()
                    && let Some(q) = core.pending_approvals(&a.task_id, 1).await?.first()
                {
                    return Err(format!("native approval needed: {}", q.tool_name).into());
                }
            }
            if w.finished() || w.status == Status::NeedsAttention {
                let d = w
                    .delivery
                    .as_ref()
                    .filter(|d| d.ready && !d.checks.is_empty())
                    .ok_or("unverified candidate")?;
                let diff = core
                    .workflow_call(
                        agent_protocol::ActorRef::LocalUser,
                        agent_core::workflow::WorkflowCall::DeliveryDiff {
                            id: id.clone(),
                            head: d.head.clone(),
                        },
                    )
                    .await?;
                for path in ["orchestrator-handoff-test.md", "downloads.test.mjs"] {
                    if !diff.to_string().contains(path) {
                        return Err("expected candidate change missing".into());
                    }
                }
                fs::write(root.join("diff.json"), serde_json::to_vec_pretty(&diff)?)?;
                a.unchanged()?;
                println!("p57.4 development PASS isolated candidate {}", d.head);
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(400)).await
        }
    }
    if stage == "p56" {
        use agent_core::workflow::WorkflowCall;
        for paused in [true, false] {
            let g = core
                .workflow_call(
                    agent_protocol::ActorRef::LocalUser,
                    WorkflowCall::DispatchGate {
                        paused: Some(paused),
                        version: Some(if paused { 0 } else { 1 }),
                    },
                )
                .await?;
            if g["paused"] != paused {
                return Err("pause failed".into());
            }
            if paused {
                for _ in 0..3 {
                    core.reconcile_workflows().await?;
                }
                if !core.workflow(&id).await?.attempts.is_empty() {
                    return Err("paused launch".into());
                }
            }
        }
    }
    let mut clients = vec![];
    if stage == "p55" {
        for name in ["DesktopClient", "MobileClient"] {
            let f = Fixture::create(core, root, name).await?;
            let request = format!(
                "新增独立的下游任务。目标项目 {name}，只派 {peer} 一个 research Worker 做兼容性核对。必须订阅另一项目 DownloadService 本轮任务的验收成果，待上游完成后才启动。使用 list_workflows 对 DownloadService 设置 sourcesOnly=true 获取 u 开头的键，使用 create_plan 对 {name} 设置 upstream 数组，condition 为报告须包含 batch 和 macArm。add_tasks 指示 Worker 只原样返回系统转交的上游报告中的真实 batch 编号及回退字段，不使用任何工具，不读本地文件。调用 submit_plan。不要用 worker_start，不要读报告、不要自行等待。"
            );
            let answer =
                super::propose(core, None, &request, &root.join(format!("{name}.json"))).await?;
            if answer["autoStart"] != true
                || answer["dispatch"]["plan"]["projectId"] != f.id.as_str()
                || answer["dispatch"]["plan"]["upstream"][0]["source"] != id.as_str()
            {
                return Err(format!("missing Bot subscription for {name}").into());
            }
            let child: agent_domain::WorkflowId =
                serde_json::from_value(answer["dispatch"]["id"].clone())?;
            if !core.workflow(&child).await?.attempts.is_empty() {
                return Err("early subscription launch".into());
            }
            clients.push((child, f));
        }
    }
    let mut version = 0;
    let mut answered = std::collections::BTreeMap::new();
    let mut count = 0;
    loop {
        let page = inbox(core).await?;
        core.reconcile_workflows().await?;
        let w = core.workflow(&id).await?;
        if w.version != version {
            version = w.version;
            fs::write(root.join("workflow.json"), serde_json::to_vec_pretty(&w)?)?;
            if stage == "p53" {
                let m = core
                    .workflow_call(
                        agent_protocol::ActorRef::LocalUser,
                        agent_core::workflow::WorkflowCall::Metrics { id: id.clone() },
                    )
                    .await?;
                fs::write(root.join("metrics.json"), serde_json::to_vec_pretty(&m)?)?;
            }
            println!("{:?} {} v{version} {:?}", start.elapsed(), w.id, w.status);
        }
        if stage == "p54" {
            use agent_core::workflow::WorkflowCall;
            use agent_protocol::ActorRef::LocalUser;
            let questions = core
                .workflow_call(LocalUser, WorkflowCall::WorkerQuestions { id: id.clone() })
                .await?;
            let rows = questions.as_array().ok_or("no question array")?;
            if rows.len() != count {
                count = rows.len();
                println!(
                    "{} questions: {:?}",
                    count,
                    rows.iter().map(|r| &r["provider"]).collect::<Vec<_>>()
                );
            }
            if rows.len() > 2
                || (answered.is_empty()
                    && w.plan
                        .nodes
                        .iter()
                        .any(|n| w.current(&n.id).is_some_and(|a| !a.phase.active())))
            {
                return Err("worker did not wait for exactly one structured question".into());
            }
            if rows.len() == 2 && answered.is_empty() {
                if rows[0]["node"] == rows[1]["node"]
                    || !rows.iter().all(|q| q["state"] == "pending")
                {
                    return Err("expected two independently pending questions".into());
                }
                for (q, label) in rows.iter().rev().zip(["Violet", "Amber"]) {
                    let answer = question_answer(q, label)?;
                    let call = || WorkflowCall::AnswerWorker {
                        id: id.clone(),
                        node: q["node"].as_str().unwrap().into(),
                        attempt: 1,
                        response: answer.clone(),
                    };
                    core.workflow_call(LocalUser, call()).await?;
                    if core.workflow_call(LocalUser, call()).await.is_ok() {
                        return Err("duplicate accepted".into());
                    }
                    println!(
                        "accepted {} {} seq={}",
                        q["provider"], label, q["requestedAtSequence"]
                    );
                    answered.insert(q["node"].as_str().unwrap().to_owned(), label);
                }
            }
            fs::write(
                root.join("questions.json"),
                serde_json::to_vec_pretty(&questions)?,
            )?;
            if w.status == Status::Completed
                && (rows.len() != 2 || rows.iter().any(|q| q["state"] != "sent"))
            {
                return Err("missing receipts".into());
            }
        }
        {
            for n in &w.plan.nodes {
                if let Some(a) = w.current(&n.id)
                    && matches!(a.phase, Phase::Running)
                    && let Some(pending) = core.pending_approvals(&a.task_id, 1).await?.first()
                    && (stage != "p54" || pending.question.is_none())
                {
                    return Err(format!(
                        "Unexpected approval {} from {}",
                        pending.tool_name, n.executor.provider_id
                    )
                    .into());
                }
            }
        }
        if w.plan.project_id != a.id
            || w.plan.full_access
            || w.plan.requires_devices()
            || w.plan.delivery.is_some()
            || w.plan.nodes.iter().any(|n| n.access == Access::Write)
            || w.plan.nodes.len() != if stage == "p52" { 1 } else { 2 }
            || !w
                .plan
                .nodes
                .iter()
                .any(|n| n.executor.provider_id.as_str() == peer)
            || (stage != "p52"
                && !w
                    .plan
                    .nodes
                    .iter()
                    .any(|n| n.executor.provider_id.as_str() == extra))
        {
            return Err("worker scope mismatch".into());
        }
        if !matches!(w.status, Status::Active | Status::Completed) {
            return Err("worker blocked".into());
        }
        if w.status == Status::Completed
            && page["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["event"] == "bot.summary" && v["data"]["workflowId"] == w.id.as_str())
        {
            fs::write(root.join("inbox.json"), serde_json::to_vec_pretty(&page)?)?;
            for n in &w.plan.nodes {
                let body = core.workflow_report(&id, &n.id, 1).await?;
                fs::write(root.join(format!("{}.md", n.id)), &body)?;
                if stage == "p54" {
                    let chosen = answered.get(&n.id).ok_or("no answer")?;
                    // A report may quote both available options in its audit notes.
                    // Verify the actual single-line decision, not the list of choices.
                    let other = if *chosen == "Amber" {
                        "Violet"
                    } else {
                        "Amber"
                    };
                    let line = body
                        .lines()
                        .find(|l| {
                            l.contains(&a.marker) && (l.contains(chosen) || l.contains(other))
                        })
                        .ok_or("missing decision line")?;
                    if !line.contains(chosen) || line.contains(other) {
                        return Err("wrong answer returned".into());
                    }
                    continue;
                }
                if matches!(stage, "p57.5" | "p57.6") && !body.contains("SUCCESS") {
                    return Err("CI evidence missing".into());
                }
                if stage == "p57.4" && !body.to_lowercase().contains("verify") {
                    return Err("issue evidence missing".into());
                }
                if stage == "p57.3" && !body.contains("717782de24") {
                    return Err("missing PR version evidence".into());
                }
                if stage.starts_with("p57.") && !body.contains("owlfy-ai/dogcodes") {
                    return Err("repository evidence missing".into());
                }
                if !body.contains(marker)
                    || !body.contains("chooseDownload")
                    || !body.contains("macArm")
                {
                    return Err("missing source evidence".into());
                }
            }
            let metrics = core
                .workflow_call(
                    agent_protocol::ActorRef::LocalUser,
                    agent_core::workflow::WorkflowCall::Metrics { id: id.clone() },
                )
                .await?;
            fs::write(
                root.join("metrics.json"),
                serde_json::to_vec_pretty(&metrics)?,
            )?;
            if stage == "p53" {
                let lead = metrics["leadUsage"].as_array().ok_or("no lead usage")?;
                if !lead.iter().any(|s| s["phase"] == "planning")
                    || !lead.iter().any(|s| s["phase"] == "coordination")
                    || metrics["workerUsage"]
                        .as_array()
                        .is_none_or(|r| r.len() != 2)
                {
                    return Err("missing usage records".into());
                }
                if !lead
                    .iter()
                    .any(|s| s["reportReads"].as_u64().is_some_and(|n| n > 0))
                {
                    return Err("no report reread".into());
                }
            }
            let summary = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["event"] == "bot.summary" && v["data"]["workflowId"] == w.id.as_str())
                .unwrap();
            let result = summary["data"]["text"]
                .as_str()
                .ok_or("missing final answer")?;
            if !result.contains(marker) || answered.values().any(|label| !result.contains(label)) {
                return Err("missing bot summary evidence".into());
            }
            for (child, f) in &clients {
                loop {
                    core.reconcile_workflows().await?;
                    let v = core.workflow(child).await?;
                    fs::write(
                        root.join(format!("{child}.json")),
                        serde_json::to_vec_pretty(&v)?,
                    )?;
                    if v.status == Status::Completed {
                        let r = core.workflow_report(child, &v.plan.deliverable, 1).await?;
                        if v.accepted_inputs.len() != 1
                            || v.attempts[&v.plan.deliverable].len() != 1
                            || !r.contains(marker)
                            || !r.contains("macArm")
                        {
                            return Err("upstream not recovered".into());
                        }
                        fs::write(
                            root.join(format!("{child}.json")),
                            serde_json::to_vec_pretty(&v)?,
                        )?;
                        f.unchanged()?;
                        break;
                    }
                    if v.status != Status::Active {
                        return Err("downstream blocked".into());
                    }
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
            a.unchanged()?;
            println!(
                "{stage} PASS lead={primary} workers={:?} {:?}",
                w.plan
                    .nodes
                    .iter()
                    .map(|n| n.executor.provider_id.as_str())
                    .collect::<Vec<_>>(),
                start.elapsed()
            );
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

fn question_answer(q: &Value, label: &str) -> Result<agent_protocol::RespondToApproval, Error> {
    let props = q["form"]["schema"]["properties"]
        .as_object()
        .ok_or("no form fields")?;
    let mut values = serde_json::Map::new();
    for (k, p) in props {
        let item = if p["type"] == "array" { &p["items"] } else { p };
        let mut v = json!(label);
        for field in ["oneOf", "anyOf", "x-options", "enum"] {
            if let Some(opts) = item[field].as_array()
                && let Some(o) = opts.iter().find(|o| o.to_string().contains(label))
            {
                v = o.get("const").unwrap_or(o).clone();
                break;
            }
        }
        values.insert(k.clone(), if p["type"] == "array" { json!([v]) } else { v });
    }
    Ok(serde_json::from_value(
        json!({"taskId":q["taskId"],"turnId":q["turnId"],"approvalId":q["approvalId"],"requestedAtSequence":q["requestedAtSequence"],"optionId":"","answer":{"values":values}}),
    )?)
}

#[path = "github_live.rs"]
mod github_live;

pub(super) async fn native_check(core: &Arc<Core>, root: &Path, case: &str) -> Result<(), Error> {
    let project = case != "native-search";
    let interaction = matches!(case, "native-approve" | "native-decline" | "native-stop");
    let provider = std::env::var("DC_NATIVE_AGENT")?;
    if !matches!(
        provider.as_str(),
        "codex" | "antigravity" | "grok" | "kimi" | "minimax-code" | "zcode"
    ) {
        return Err("unsupported lead".into());
    }
    let id = installation::identity(core, &provider).await?;
    let driver = native::driver(&provider, &id).await?;
    let profile = BotProfile {
        executor: Some(driver.executor().clone()),
        learn: false,
        recall: false,
        full_access: case == "native-full",
        ..Default::default()
    };
    installation::register(core, driver).await?;
    let fixture = Fixture::create(core, root, "NativeLead").await?;
    bot(
        core,
        BotCall::Save {
            version: 0,
            profile,
        },
    )
    .await?;
    let command = format!("echo {}", fixture.marker);
    let mut answered = false;
    let text = if interaction {
        if provider != "codex" {
            return Err("approval probe expects codex".into());
        }
        format!(
            "Native project test, no delegation, no network. Run exactly `{command}` once via shell with sandbox_permissions=require_escalated and justification 'Allow this one test echo?'. This intentionally tests interactive permission. Do not run any other command. After approval use apply_patch to create receipt.txt with the echo output. If denied, do not retry or write anything, reply DECLINED."
        )
    } else if project {
        format!(
            "First call dogcodes_orchestrator list_agents once to check the available executors. Then use your native project tools directly. Create native-check.mjs containing comment {} and export function double(n) returning twice n. Add native-check.test.mjs with node:test assertions for 0 and -3. Run node --test native-check.test.mjs. No delegation, network or commit. Report test result briefly.",
            fixture.marker
        )
    } else {
        "Use your native Web Search tool now to find Rust 1.85.0 announcement on blog.rust-lang.org. Respond with just official URL and release date. No delegation, shell or project tools. If unable, say so.".into()
    };
    let request_id = CommandId::new();
    let start = Instant::now();
    bot(
        core,
        BotCall::Send {
            request_id: request_id.clone(),
            version: 1,
            project_id: project.then(|| fixture.id.clone()),
            workflow_id: None,
            text,
            attachments: vec![],
            supplement_to: None,
            independent: false,
        },
    )
    .await?;
    loop {
        let page = inbox(core).await?;
        let stream = &page["stream"];
        if !answered && let Some(approval) = stream["approvals"].as_array().and_then(|a| a.first())
        {
            println!("pending {}", approval);
            if !interaction
                || stream["requestId"] != request_id.as_str()
                || approval["toolName"] != "commandExecution"
            {
                return Err("unexpected approval".into());
            }
            let summary = approval["commandSummary"].as_str().unwrap_or_default();
            let actual =
                serde_json::from_str::<String>(summary).unwrap_or_else(|_| summary.to_owned());
            if actual != command
                && !["/bin/zsh", "/bin/bash"].iter().any(|shell| {
                    actual == format!("{shell} -lc '{command}'")
                        || actual == format!(r#"{shell} -lc "{command}""#)
                })
            {
                return Err("unexpected command".into());
            }
            let turn: agent_domain::TurnId = serde_json::from_value(approval["turnId"].clone())?;
            let respond = |option: &str| BotCall::RespondApproval {
                request_id: request_id.clone(),
                turn_id: turn.clone(),
                approval_id: approval["approvalId"].as_str().unwrap().into(),
                requested_at_sequence: approval["requestedAtSequence"].as_u64().unwrap(),
                option_id: option.into(),
                answer: None,
            };
            if case == "native-approve" {
                let tag = token("SIDE");
                let side = CommandId::new();
                bot(
                    core,
                    BotCall::Send {
                        request_id: side.clone(),
                        version: 1,
                        project_id: None,
                        workflow_id: None,
                        text: format!(
                            "This is an independent echo test. Respond exactly {tag} without tools."
                        ),
                        attachments: vec![],
                        supplement_to: None,
                        independent: true,
                    },
                )
                .await?;
                loop {
                    let page = inbox(core).await?;
                    let original = page["streams"]
                        .as_array()
                        .and_then(|v| v.iter().find(|r| r["requestId"] == request_id.as_str()))
                        .unwrap_or(&page["stream"]);
                    if original["approvals"][0] != *approval {
                        return Err("lost pending approval during parallel reply".into());
                    }
                    if let Some(reply) = page["items"].as_array().unwrap().iter().find(|r| {
                        r["event"] == "bot.reply" && r["data"]["requestId"] == side.as_str()
                    }) {
                        if !reply["data"]["response"]["text"]
                            .as_str()
                            .is_some_and(|s| s.contains(&tag))
                        {
                            return Err("parallel reply mismatch".into());
                        }
                        println!(
                            "PASS independent message completed while approval remained pending"
                        );
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
            if bot(core, respond("bogus")).await.is_ok() {
                return Err("invalid option accepted".into());
            }
            if case == "native-stop" {
                bot(
                    core,
                    BotCall::StopDirect {
                        request_id: request_id.clone(),
                        turn_id: turn.clone(),
                    },
                )
                .await?;
            } else {
                bot(
                    core,
                    respond(if case == "native-approve" {
                        "allow"
                    } else {
                        "decline"
                    }),
                )
                .await?;
            }
            if bot(core, respond("decline")).await.is_ok() {
                return Err("duplicate response".into());
            }
            println!("decision delivered {case}, stale and invalid options rejected");
            answered = true;
        }
        if let Some(row) = page["items"]
            .as_array()
            .ok_or("no inbox")?
            .iter()
            .find(|r| r["event"] == "bot.reply" && r["data"]["requestId"] == request_id.as_str())
        {
            let response = &row["data"]["response"];
            fs::write(
                root.join("result.json"),
                serde_json::to_vec_pretty(response)?,
            )?;
            let usage = &response["leadUsage"][0];
            let answer = response["text"].as_str().unwrap_or_default();
            println!(
                "{provider} {:?} project={} tools={} error={} reply={}",
                start.elapsed(),
                usage["projectSession"],
                usage["nativeTools"],
                response["error"],
                answer.chars().take(350).collect::<String>()
            );
            println!("mode={}", usage["permissionMode"]);
            if interaction {
                let path = fixture.dir.join("receipt.txt");
                if !answered
                    || !response["dispatch"].is_null()
                    || match case {
                        "native-stop" => response["stopped"] != true || path.exists(),
                        "native-decline" => !answer.contains("DECLINED") || path.exists(),
                        _ => {
                            answer.is_empty() || fs::read_to_string(path)?.trim() != fixture.marker
                        }
                    }
                {
                    return Err("approval evidence mismatch".into());
                }
                println!("PASS {case}");
                return Ok(());
            }
            if case == "native-full"
                && provider == "codex"
                && usage["permissionMode"] != "full-access"
            {
                return Err("missing full access".into());
            }
            if answer.is_empty()
                || !response["dispatch"].is_null()
                || usage["projectSession"] != project
            {
                return Err("no direct reply".into());
            }
            if project {
                if !response["planningTools"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!("list_agents")))
                {
                    return Err("planner MCP not verified".into());
                }
                if !fs::read_to_string(fixture.dir.join("native-check.mjs"))?
                    .contains(&fixture.marker)
                    || !fixture.dir.join("native-check.test.mjs").is_file()
                {
                    return Err("missing edits".into());
                }
            } else if !usage["nativeTools"]
                .as_array()
                .is_some_and(|a| a.contains(&json!("web_search")))
                || !answer.contains("blog.rust-lang.org/2025/02/20/")
            {
                return Err("search not verified".into());
            }
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
