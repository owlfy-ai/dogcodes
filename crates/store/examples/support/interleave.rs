//! Paid live desktop Bot check. No shared database, provider fallback or manual plan injection.
use super::{
    Arc, BotCall, BotProfile, Core, Duration, Error, Fixture, Path, Phase, Status, bot, fs,
};
use agent_domain::{CommandId, ExecutorRef, RunState};
use agent_protocol::workflow::{Access, MailStatus};
use serde_json::{Value, json};
use std::time::Instant;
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
    if !matches!(other, "grok" | "kimi" | "zcode" | "minimax-code") {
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
        system_prompt:"Read only. No writes, network or devices. Respect named workers. Include the batch identifier from source in your answer.".into(),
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
        _ => return Err("stage unavailable".into()),
    };
    let reply = super::propose(
        core,
        Some(a.id.clone()),
        &prompt,
        &root.join("dispatch.json"),
    )
    .await?;
    if reply["autoStart"] != true || reply["orchestrator"] != primary {
        return Err(format!("no automatic dispatch {reply}").into());
    }
    let id = serde_json::from_value(reply["dispatch"]["id"].clone())?;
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
                if !body.contains(&a.marker)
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
            if !result.contains(&a.marker) || answered.values().any(|label| !result.contains(label))
            {
                return Err("missing bot summary evidence".into());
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
