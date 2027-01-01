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
