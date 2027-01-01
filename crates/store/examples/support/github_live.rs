//! Paid test on an explicitly approved temporary base and draft. Never merge.
//! Set DC_CI_LIVE=1, DC_BASE and DC_BASE_SHA for the isolated DownloadService fixture.
//! Run `cargo run --locked -p agent-store --example live_p40 -- --run p57.4` with
//! DC_TEST_ISSUE, then use p57.5 with DC_TEST_PR, DC_PR_BRANCH and the failing DC_PR_SHA.
//! Inspect candidate.diff in the printed evidence directory before placing the exact
//! candidate hash in its approve file. Close test items and remove both branches after CI.
use super::super::git;
use super::{
    Arc, BotCall, BotProfile, Core, Duration, Error, Path, Status, Value, bot, fs, inbox, json,
    register_worker,
};
use agent_core::workflow::WorkflowCall;
use agent_protocol::ActorRef::LocalUser;
use std::env::var;
const REPO: &str = "owlfy-ai/dogcodes";
const URL: &str = "https://github.com/owlfy-ai/dogcodes.git";
async fn query(core: &Arc<Core>, req: Value) -> Result<Value, Error> {
    Ok(core
        .workflow_call(
            LocalUser,
            serde_json::from_value(json!({"type":"github","request":req}))?,
        )
        .await?)
}
pub(super) async fn run(core: &Arc<Core>, root: &Path, repair: bool) -> Result<(), Error> {
    let lead = register_worker(core, "grok").await?;
    register_worker(core, "kimi").await?;
    let base = var("DC_BASE")?;
    let baseline = var("DC_BASE_SHA")?;
    if !base.starts_with("codex/dogcodes-p57-base-") || baseline.len() != 40 {
        return Err("test base required".into());
    }
    let (branch, head, number) = if repair {
        let branch = var("DC_PR_BRANCH")?;
        if !branch.starts_with("codex/dogcodes-wfl_") {
            return Err("test branch required".into());
        }
        (
            branch,
            var("DC_PR_SHA")?,
            var("DC_TEST_PR")?.parse::<u32>()?,
        )
    } else {
        (
            base.clone(),
            baseline.clone(),
            var("DC_TEST_ISSUE")?.parse::<u32>()?,
        )
    };
    let dir = root.join("DownloadService");
    fs::create_dir(&dir)?;
    git(&dir, &["init", "-q"])?;
    git(&dir, &["remote", "add", "origin", URL])?;
    git(
        &dir,
        &[
            "fetch",
            "--no-tags",
            "origin",
            &format!("refs/heads/{branch}"),
        ],
    )?;
    if git(&dir, &["rev-parse", "FETCH_HEAD"])? != head {
        return Err("remote revision changed".into());
    }
    git(&dir, &["checkout", "--detach", &head])?;
    let project = agent_domain::ProjectId::new();
    core.execute(agent_protocol::CommandEnvelope::local(
        agent_protocol::CoreCommand::RegisterProject(agent_protocol::RegisterProject {
            project_id: project.clone(),
            display_name: "DownloadService".into(),
            path: dir.to_string_lossy().into_owned(),
            additional_directories: vec![],
            target_id: None,
        }),
    ))
    .await?;
    let scope = if repair {
        "For this CI repair, inspect downloads.mjs and .github/workflows/p57-validation.yml. Use autonomous delivery via create_plan, add_tasks and submit_plan. Kimi implement only in downloads.mjs. Grok Build add exactly one DC01 regression test in downloads.test.mjs covering the missing Mac packages behavior. Kimi performs independent review. One automatic criterion, the failed Mac package contract. Preserve existing tests and fallbacks. No workflow changes."
    } else {
        "Only isolated local development for the specified test note and regression test."
    };
    bot(core,BotCall::Save{version:0,profile:BotProfile{executor:Some(lead),learn:false,recall:false,full_access:false,system_prompt:format!("{scope} No network, git operations, installation, credentials, devices, publication or further delegation by workers. Use native file reads. Review only from system-provided diff, reports and checks. No other file changes."),..BotProfile::default()}}).await?;
    let target = json!({"projectId":project,"repository":REPO,"number":number});
    let call = |extra: Value| {
        let mut req = target.clone();
        req.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        query(core, req)
    };
    let item = call(json!({"action":"item"})).await?;
    fs::write(root.join("before.json"), serde_json::to_vec_pretty(&item)?)?;
    if item["state"] != "OPEN" {
        return Err("test item closed".into());
    }
    if repair {
        if item["isDraft"] != true
            || item["headRefName"] != branch
            || item["headRefOid"] != head
            || item["baseRefName"] != base
            || item["baseRefOid"] != baseline
            || item["observation"]["state"] != "feedback"
        {
            return Err("expected exact failing draft".into());
        }
        let watch = json!({"action":"watch","head":head,"enabled":true});
        let grant = call(watch.clone()).await?;
        fs::write(root.join("watch.json"), serde_json::to_vec_pretty(&grant)?)?;
        if grant["round"] != 1 || call(watch).await? != grant {
            return Err("watch failed or repeated".into());
        }
    } else {
        if !item["title"]
            .as_str()
            .is_some_and(|s| s.starts_with("[Test only]"))
            || !item["headRefOid"].is_null()
        {
            return Err("test issue required".into());
        }
        let req = json!({"action":"handoff","updatedAt":item["updatedAt"],"instruction":"在 DownloadService 完成测试 Issue。先读 downloads.mjs 与 downloads.test.mjs。使用自主交付，Kimi 实现，只新增 orchestrator-handoff-test.md，用一句英文说明 chooseDownload 在 Intel 缺包时回退 macArm。然后 Grok Build 只在 downloads.test.mjs 中补一个覆盖此回退的回归测试。最后 Kimi 只据系统附带的差异与测试结果独立审查，不用 Bash。自动验收仅一个回归条件即上述回退行为，测试名称需含 DC01。由系统执行 node --test。仅限上述两个文件，保持业务逻辑不变，不运行 git，不联网，不发布。"});
        let first = call(req.clone()).await?;
        if first["requestId"].is_null() || call(req).await?["requestId"] != first["requestId"] {
            return Err("handoff duplicated".into());
        }
    }
    tokio::spawn(Core::run_workflows(Arc::downgrade(core)));
    let mut last = 0;
    loop {
        let flows = core.workflows(false).await?;
        if flows.is_empty() {
            let page = inbox(core).await?;
            if page["pending"] == false
                && page["items"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|r| r["event"] == "bot.reply"))
            {
                fs::write(root.join("inbox.json"), serde_json::to_vec_pretty(&page)?)?;
                if core.workflows(false).await?.is_empty() {
                    return Err("no automatic delivery".into());
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        }
        if flows.len() != 1 {
            return Err("duplicate job".into());
        }
        let w = &flows[0];
        if w.version != last {
            last = w.version;
            fs::write(root.join("workflow.json"), serde_json::to_vec_pretty(w)?)?;
            println!("v{last} {:?} {:?}", w.status, w.attempts.keys());
        }
        if w.plan.delivery.is_none()
            || w.plan.full_access
            || w.plan.requires_devices()
            || w.plan.project_id != project
            || !["kimi", "grok"].iter().all(|p| {
                w.plan
                    .nodes
                    .iter()
                    .any(|n| n.executor.provider_id.as_str() == *p)
            })
        {
            return Err("delivery scope mismatch".into());
        }
        for n in &w.plan.nodes {
            if let Some(a) = w.current(&n.id)
                && a.binding.is_some()
                && let Some(q) = core.pending_approvals(&a.task_id, 1).await?.first()
            {
                return Err(format!("unexpected native approval {} {}", n.id, q.tool_name).into());
            }
        }
        if w.finished() || w.status == Status::NeedsAttention {
            let d = w
                .delivery
                .as_ref()
                .filter(|v| v.ready && !v.checks.is_empty() && w.status == Status::Completed)
                .ok_or("not verified")?;
            let diff = core
                .workflow_call(
                    LocalUser,
                    WorkflowCall::DeliveryDiff {
                        id: w.id.clone(),
                        head: d.head.clone(),
                    },
                )
                .await?;
            fs::write(
                root.join("candidate.diff"),
                diff.as_str().ok_or("diff missing")?,
            )?;
            let mut paths = d
                .revisions
                .iter()
                .flat_map(|r| r.files.iter().map(String::as_str))
                .collect::<Vec<_>>();
            paths.sort_unstable();
            paths.dedup();
            let mut allowed = [
                "downloads.test.mjs",
                if repair {
                    "downloads.mjs"
                } else {
                    "orchestrator-handoff-test.md"
                },
            ];
            allowed.sort_unstable();
            if paths != allowed
                || git(&dir, &["rev-parse", "HEAD"])? != head
                || !git(&dir, &["status", "--porcelain"])?.is_empty()
            {
                return Err("unexpected changes".into());
            }
            println!("Ready for local approval {}", d.head);
            while fs::read_to_string(root.join("approve"))
                .unwrap_or_default()
                .trim()
                != d.head
            {
                tokio::time::sleep(Duration::from_secs(1)).await
            }
            if repair {
                call(json!({"action":"update_pr","head":head,"branch":branch,"id":w.id,"version":w.version,"candidate":d.head})).await?;
                let stop = call(json!({"action":"watch","head":head,"enabled":false})).await?;
                if stop["active"] != false || stop["round"] != 1 {
                    return Err("watch not stopped".into());
                }
            } else {
                core.workflow_call(
                    LocalUser,
                    WorkflowCall::PublishCandidate {
                        id: w.id.clone(),
                        version: w.version,
                        head: d.head.clone(),
                        origin: URL.into(),
                        open_pr: true,
                        base_branch: Some(base.clone()),
                    },
                )
                .await?;
            }
            let done = core.workflow(&w.id).await?;
            fs::write(
                root.join("published.json"),
                serde_json::to_vec_pretty(&done)?,
            )?;
            println!("Published {:?}", done.desk.and_then(|v| v.publication));
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(450)).await;
    }
}
