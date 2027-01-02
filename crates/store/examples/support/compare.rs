//! Explicit paid Bot runs. No other providers are registered.
use super::*;
use agent_core::workflow::WorkflowCall;
use agent_protocol::ActorRef;
use std::process::Command;

pub(super) async fn run(core: &Arc<Core>, root: &Path, multi: bool) -> Result<(), Error> {
    let lead = super::super::register(core, "codex").await?;
    if multi {
        register_worker(core, "zcode").await?;
    }
    let a = Fixture::create(core, root, "P67").await?;
    let profile = BotProfile {
        executor: Some(lead),
        learn: false,
        recall: false,
        system_prompt: concat!(
            "Only this isolated project. No network, publication, devices or commits. ",
            "Use native defaults. Omit model and thinking fields for both agents. No delivery contract."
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
    let route = if multi {
        "用 submit_plan 派 Codex implement 开发自测，再由 ZCode review 只读检查改动并报告，inputs 引用实现。只要这两步，无需正式验收，省略 delivery。"
    } else {
        "只用 lead_implement 由 Codex 自己完成开发和自测，不派其他人。"
    };
    let task = "P67 项目只改 downloads.mjs，导出 catalog(assets)，调用 signedClientDownloads，返回 {total: 有效平台数}。重复平台按原规则处理，缺省 0。跑 node --test 和内联边界断言，简短报告。不提交。";
    let start = Instant::now();
    let reply = super::super::propose(
        core,
        Some(a.id.clone()),
        &format!("{route}{task}"),
        &root.join("reply.json"),
    )
    .await?;
    if !reply["dispatch"]["id"].is_string() {
        return Err(format!(
            "no dispatch after {:?}: {}",
            start.elapsed(),
            reply["error"]
        )
        .into());
    }
    let id = serde_json::from_value::<agent_domain::WorkflowId>(reply["dispatch"]["id"].clone())?;
    let mut version = None;
    loop {
        core.reconcile_workflows().await?;
        let w = core.workflow(&id).await?;
        if version != Some(w.version) {
            version = Some(w.version);
            fs::write(root.join("workflow.json"), serde_json::to_vec_pretty(&w)?)?;
            println!("{:?} {} {:?}", start.elapsed(), w.version, w.status);
        }
        if !matches!(w.status, Status::Active | Status::Completed) {
            return Err("blocked".into());
        }
        if w.status == Status::Completed {
            let page = inbox(core).await?;
            if page["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["event"] == "bot.summary" && e["data"]["workflowId"] == id.as_str())
            {
                let elapsed = start.elapsed().as_millis();
                let metrics = core
                    .workflow_call(
                        ActorRef::LocalUser,
                        WorkflowCall::Metrics { id: id.clone() },
                    )
                    .await?;
                fs::write(
                    root.join("result.json"),
                    serde_json::to_vec_pretty(&json!({"elapsedMs":elapsed,"metrics":metrics}))?,
                )?;
                for n in &w.plan.nodes {
                    let body = core
                        .workflow_report(&id, &n.id, w.current(&n.id).unwrap().number)
                        .await?;
                    fs::write(root.join(format!("{}.md", n.id)), body)?;
                }
                let oracle = r#"import assert from 'node:assert/strict'; import {catalog} from './downloads.mjs';
                const [a,b,c]=['macOS-AppleSilicon.dmg','macOS-Intel.dmg','Windows-x64-Setup.exe'].map(s=>({name:'x-'+s,browser_download_url:'same'}));
                for(const [x,total] of [[undefined,0],[[],0],[[null,{},a],1],[[b,c],2],[[a,b,c],3],[[a,a,b],1],[[{name:c.name}],0]]) assert.deepEqual(catalog(x),{total});"#;
                if !Command::new("node")
                    .current_dir(&a.dir)
                    .args(["--input-type=module", "-e", oracle])
                    .status()?
                    .success()
                    || !Command::new("node")
                        .current_dir(&a.dir)
                        .arg("--test")
                        .status()?
                        .success()
                    || super::super::git(&a.dir, &["status", "--porcelain"])? != "M downloads.mjs"
                    || super::super::git(&a.dir, &["rev-parse", "HEAD"])? != a.base
                    || w.plan.nodes.len() != 1 + usize::from(multi)
                    || !w.plan.nodes.iter().any(|n| {
                        n.executor.provider_id.as_str() == "codex" && n.access == Access::Write
                    })
                    || multi
                        && !w.plan.nodes.iter().any(|n| {
                            n.executor.provider_id.as_str() == "zcode" && !n.inputs.is_empty()
                        })
                {
                    return Err("comparison failed".into());
                }
                println!("PASS {elapsed} ms");
                if !multi && std::env::var("DC_P67_CONTINUE").as_deref() == Ok("1") {
                    let first = w.current("lead").ok_or("missing lead")?;
                    let follow_up = "继续刚才的 P67 实现步骤 lead。请调用 worker_follow_up，implement=true，复用原任务。只给 downloads.mjs 的 catalog 函数加一行注释，解释重复平台不会计入总数。运行 node --test，不提交。";
                    let reply = super::super::propose(
                        core,
                        Some(a.id.clone()),
                        follow_up,
                        &root.join("followup.json"),
                    )
                    .await?;
                    let next = serde_json::from_value::<agent_domain::WorkflowId>(
                        reply["dispatch"]["id"].clone(),
                    )?;
                    loop {
                        core.reconcile_workflows().await?;
                        let flow = core.workflow(&next).await?;
                        if flow.status == Status::Completed {
                            let last = flow
                                .current(&flow.plan.deliverable)
                                .ok_or("missing follow-up")?;
                            if last.task_id != first.task_id || last.binding == first.binding {
                                return Err("did not reuse original worker".into());
                            }
                            fs::write(
                                root.join("continued.json"),
                                serde_json::to_vec_pretty(&flow)?,
                            )?;
                            if !inbox(core).await?["items"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|e| {
                                    e["event"] == "bot.summary"
                                        && e["data"]["workflowId"] == next.as_str()
                                        && e["data"]["text"].is_string()
                                })
                            {
                                tokio::time::sleep(Duration::from_millis(300)).await;
                                continue;
                            }
                            println!("PASS same task, distinct turn");
                            break;
                        }
                        if flow.status != Status::Active {
                            return Err("follow-up blocked".into());
                        }
                        tokio::time::sleep(Duration::from_millis(300)).await;
                    }
                }
                return Ok(());
            }
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}
