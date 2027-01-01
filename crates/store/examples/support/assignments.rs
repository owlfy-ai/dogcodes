//! Real Bot dispatch. Only the two explicitly registered native providers are reachable.
use super::*;
use agent_core::workflow::WorkerChoice;
use agent_protocol::workflow::NodeKind;

pub(super) async fn run(core: &Arc<Core>, root: &Path, custom: bool) -> Result<(), Error> {
    let lead = register_worker(core, "grok").await?;
    let peer = register_worker(core, "kimi").await?;
    let a = Fixture::create(core, root, "DownloadService").await?;
    let mut profile = BotProfile {
        executor: Some(lead.clone()),
        learn: false,
        recall: false,
        system_prompt: "Read-only local analysis. No writes, external calls, credentials, devices or publication. Return the source batch ID in the summary.".into(),
        ..BotProfile::default()
    };
    if custom {
        for (kind, executor) in [(NodeKind::Research, peer), (NodeKind::Propose, lead)] {
            let cat = core.model_catalog(&executor).await?;
            let m = cat
                .models
                .iter()
                .filter(|m| m.unavailable_reason.is_none())
                .min_by_key(|m| Some(&m.id) != cat.default_model.as_ref())
                .ok_or("missing model")?;
            let thinking = m
                .thinking_options
                .iter()
                .min_by_key(|t| t.id != "medium")
                .map(|t| t.id.clone());
            profile.assignments.insert(
                kind.into(),
                WorkerChoice {
                    executor,
                    model: Some(m.id.clone()),
                    thinking,
                },
            );
        }
    }
    let expected = profile.assignments.clone();
    bot(
        core,
        BotCall::Save {
            version: 0,
            profile,
        },
    )
    .await?;
    let saved = bot(core, BotCall::Profile {}).await?;
    if custom && saved["profile"]["assignments"] != json!(expected) {
        return Err("profile mismatch".into());
    }
    let request = "在 DownloadService 用两个不同的 Agent 并行完成两项只读任务，分别独立交付，不要增加汇总节点。一个 research 调研 downloads.mjs 的 signedClientDownloads 如何处理重复资源，另一个 propose 给 macArm 的缺失资源提出一个测试建议。遵循 Bot 的派活设置，其余由你选执行者、具体模型和支持的推理强度。先读文件，把文件首行批次号和相关代码原文给两位执行者，要求各自据此简短回答，带批次号，主助手收齐两份报告即可答复，禁止运行命令、修改或联网。";
    #[cfg(feature = "live-probes")]
    let probe = std::env::var("DC_RECOVERY_PROBE").as_deref() == Ok("1");
    #[cfg(feature = "live-probes")]
    core.simulate_low_disk(probe);
    #[cfg(feature = "live-probes")]
    let mut held = 0;
    let reply = super::super::propose(core, None, request, &root.join("reply.json")).await?;
    let id: agent_domain::WorkflowId = serde_json::from_value(reply["dispatch"]["id"].clone())?;
    #[cfg(feature = "live-probes")]
    let resume = std::env::var("DC_RERUN_PROBE").as_deref() == Ok("1");
    #[cfg(feature = "live-probes")]
    let mut cancelled = None;
    let mut version = None;
    loop {
        core.reconcile_workflows().await?;
        let w = core.workflow(&id).await?;
        #[cfg(feature = "live-probes")]
        if probe {
            if w.recovery
                .as_ref()
                .is_some_and(|r| r.reason == "low_disk" && r.retry_at.is_some())
            {
                if !w.attempts.is_empty() {
                    return Err("dispatched during low disk".into());
                }
                held += 1;
                if held == 9 {
                    fs::write(root.join("deferred.json"), serde_json::to_vec_pretty(&w)?)?;
                    println!("Verified low disk guard across 9 polls. Releasing probe.");
                    core.simulate_low_disk(false);
                }
            } else if !w.attempts.is_empty() && held < 9 {
                return Err("missing recovery evidence".into());
            }
        }
        #[cfg(feature = "live-probes")]
        if resume
            && cancelled.is_none()
            && w.status == Status::Active
            && w.plan.nodes.iter().any(|n| {
                matches!(
                    w.current(&n.id).map(|a| &a.phase),
                    Some(agent_protocol::workflow::Phase::Succeeded { .. })
                )
            })
        {
            use agent_protocol::workflow::Control;
            let mut stopped = core
                .control_workflow(&id, w.version, Control::Cancel)
                .await?;
            for _ in 0..120 {
                if stopped.status == Status::Cancelled {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                core.reconcile_workflows().await?;
                stopped = core.workflow(&id).await?;
            }
            fs::write(
                root.join("cancelled.json"),
                serde_json::to_vec_pretty(&stopped)?,
            )?;
            core.reconcile_workflows().await?;
            if stopped.status != Status::Cancelled || core.workflow(&id).await? != stopped {
                return Err("expected stable cancellation".into());
            }
            core.control_workflow(&id, stopped.version, Control::Continue)
                .await?;
            println!("Continued original workflow {id}");
            cancelled = Some(stopped);
            continue;
        }
        let page = inbox(core).await?;
        fs::write(root.join("inbox.json"), serde_json::to_vec_pretty(&page)?)?;
        if version != Some(w.version) {
            version = Some(w.version);
            fs::write(root.join("workflow.json"), serde_json::to_vec_pretty(&w)?)?;
            println!(
                "{} {:?} {:?}",
                w.version,
                w.status,
                w.plan
                    .nodes
                    .iter()
                    .map(|n| (
                        n.kind,
                        &n.executor.provider_id,
                        &n.model,
                        &n.thinking,
                        n.pinned
                    ))
                    .collect::<Vec<_>>()
            );
        }
        if !matches!(w.status, Status::Active | Status::Completed) {
            return Err("worker blocked".into());
        }
        if w.status == Status::Completed
            && page["items"].as_array().unwrap().iter().any(|v| {
                v["event"] == "bot.summary"
                    && v["data"]["workflowId"] == id.as_str()
                    && v["data"]["text"]
                        .as_str()
                        .is_some_and(|t| t.contains(&a.marker))
            })
        {
            let nodes = &w.plan.nodes;
            if nodes.len() != 2 || nodes[0].executor.provider_id == nodes[1].executor.provider_id {
                return Err("expected distinct providers".into());
            }
            for n in nodes {
                let body = core
                    .workflow_report(&id, &n.id, w.current(&n.id).unwrap().number)
                    .await?;
                fs::write(root.join(format!("{}.md", n.id)), &body)?;
                if !body.contains(&a.marker)
                    || !n.inputs.is_empty()
                    || n.model.is_none()
                    || n.pinned != custom
                {
                    return Err("missing dispatch evidence".into());
                }
                if custom
                    && expected.get(&n.kind.into()).is_none_or(|c| {
                        c.executor != n.executor || c.model != n.model || c.thinking != n.thinking
                    })
                {
                    return Err("assignment mismatch".into());
                }
            }
            #[cfg(feature = "live-probes")]
            if resume {
                let stopped = cancelled.as_ref().ok_or("missed cancellation")?;
                if w.id != stopped.id
                    || w.plan != stopped.plan
                    || stopped.plan.nodes.iter().any(|n| {
                        matches!(
                            stopped.current(&n.id).map(|a| &a.phase),
                            Some(agent_protocol::workflow::Phase::Succeeded { .. })
                        ) && stopped.attempts.get(&n.id) != w.attempts.get(&n.id)
                    })
                {
                    return Err("repeated a completed step".into());
                }
                println!("PASS same workflow, same plan, completed reports preserved.");
            }
            a.unchanged()?;
            println!(
                "PASS dispatch custom={custom} two reports + summary {}",
                a.marker
            );
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}
