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
async fn send(
    core: &Arc<Core>,
    project: &Fixture,
    text: String,
    supplement_to: Option<CommandId>,
    independent: bool,
) -> Result<CommandId, Error> {
    let request_id = CommandId::new();
    bot(
        core,
        BotCall::Send {
            request_id: request_id.clone(),
            version: 1,
            project_id: Some(project.id.clone()),
            workflow_id: None,
            text,
            attachments: vec![],
            supplement_to,
            independent,
        },
    )
    .await?;
    Ok(request_id)
}
fn token(prefix: &str) -> String {
    let id = CommandId::new();
    format!("{prefix}-{}", &id.as_str()[id.as_str().len() - 8..])
}

pub(super) async fn run(core: &Arc<Core>, lead: ExecutorRef, root: &Path) -> Result<(), Error> {
    let other = "grok";
    let id = installation::identity(core, other).await?;
    let driver = native::driver(other, &id).await?;
    installation::register(core, driver).await?;
    let a = Fixture::create(core, root, "DownloadService").await?;
    let b = Fixture::create(core, root, "DownloadClient").await?;
    let projects = [&a, &b];
    bot(core,BotCall::Save{version:0,profile:BotProfile{
        executor:Some(lead),learn:false,recall:false,full_access:false,
        system_prompt:"Use worker_start once per request with the explicitly named agent and selected project. Pass all required labels verbatim in the worker instruction. Read-only. No edits, network, devices, or additional work. When a report arrives, finish and summarize including the batch id and labels.".into(),
        ..Default::default()
    }}).await?;
    let start = Instant::now();
    let original=send(core,&a,"请派 Codex 一个只读 Worker 独立检查 DownloadService 的 downloads.mjs，说明 signedClientDownloads 如何处理重复的可下载文件。报告必须抄录首行 batch 编号和函数名，给一个具体输入与预期值，禁止改文件、联网。".into(),None,false).await?;
    loop {
        let page = inbox(core).await?;
        if page["stream"]["requestId"] == original.as_str() {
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
    let revised=send(core,&a,format!("补充：同一份报告还要说明缺少 browser_download_url 的同名项是否影响判断，逐字写上标记 {label}。其他要求不变。"),Some(original.clone()),false).await?;
    let side=send(core,&b,format!("请只派 {other} 一个只读 Worker 在 DownloadClient 读取 downloads.mjs，说明 chooseDownload 在 Intel Mac 缺少 Intel 包时回退到哪个包，再说明默认系统架构和两个包都缺失时的行为。报告必须抄录文件首行 batch 编号和函数名，给出三个具体输入输出，禁止改文件、联网。"),None,true).await?;
    println!(
        "{:?} revised={revised} tag={label} independent={side}",
        start.elapsed()
    );
    let mut versions = [0, 0];
    let mut overlap = false;
    let mut planning = false;
    let mut live_tag = None;
    let mut launched = [None, None];
    loop {
        let page = inbox(core).await?;
        let items = page["items"].as_array().ok_or("no inbox")?;
        if !planning
            && page["streams"].as_array().is_some_and(|s| {
                [&revised, &side]
                    .iter()
                    .all(|id| s.iter().any(|row| row["requestId"] == id.as_str()))
            })
        {
            planning = true;
            println!("{:?} overlapping planner streams", start.elapsed());
        }
        for row in items.iter().filter(|r| r["event"] == "bot.reply") {
            let req = &row["data"]["requestId"];
            if req == original.as_str() {
                return Err("superseded planner returned".into());
            }
            let i = if req == revised.as_str() {
                0
            } else if req == side.as_str() {
                1
            } else {
                continue;
            };
            if launched[i].is_some() {
                continue;
            }
            let response = &row["data"]["response"];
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
            if n.executor.provider_id.as_str() != ["codex", other][i]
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
                if !core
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
                        let update = BotCall::Instruct {
                            id: w.id.clone(),
                            version: w.version,
                            node_id: n.id.clone(),
                            request_id: CommandId::new(),
                            text: format!(
                                "执行中追加：保留原任务和原标记，报告末尾再逐字写上 {tag}，并补充空数组时 Windows 下载链接的返回值。"
                            ),
                        };
                        bot(core, update).await?;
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
        if returned == [true, true] {
            fs::write(root.join("inbox.json"), serde_json::to_vec_pretty(&page)?)?;
            let tag = live_tag.ok_or("never steered")?;
            for w in &runs {
                let i = usize::from(w.plan.project_id == b.id);
                let n = &w.plan.nodes[0];
                let report = core.workflow_report(&w.id, &n.id, 1).await?;
                fs::write(root.join(format!("report-{i}.md")), &report)?;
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
                println!("report {i} verified={ok} summary={summary}");
                if !ok {
                    return Err("evidence mismatch".into());
                }
                projects[i].unchanged()?;
            }
            if !overlap || !planning {
                return Err("missing concurrent execution evidence".into());
            }
            fs::write(
                root.join("result.json"),
                serde_json::to_vec_pretty(
                    &json!({"workflows":launched,"planningOverlap":planning,"workerOverlap":overlap,"supplement":label,"steering":tag,"elapsedMs":start.elapsed().as_millis()}),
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
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}
