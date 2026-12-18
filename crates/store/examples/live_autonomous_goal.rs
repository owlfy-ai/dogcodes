//! P20 opt-in paid test using a Git export of the public `DogCodes` website download module.
//! Requires Node 22+ and signed-in Codex and Claude Code installations.
//! Only the two exported files can receive individual native edit approvals.
//! `cargo run --locked -p agent-store --example live_autonomous_goal -- --run`
#[path = "support/installation.rs"]
mod installation;
use agent_core::{
    Core,
    workflow::{BotCall, BotProfile, WorkflowCall},
};
use agent_domain::{CommandId, ExecutorRef, ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{Check, Control, NodeKind, Phase, Plan, Status},
};
use agent_registry::{DiscoveryContext, ProviderManifest};
use agent_store::SqliteStore;
use driver_api::{AgentDriver, SessionResumeCapability};
use serde_json::Value;
use std::{path::Path, process::Command, sync::Arc, time::Duration};
type Error = Box<dyn std::error::Error>;

fn git(dir: &Path, args: &[&str]) -> Result<String, Error> {
    let output = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@localhost",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!("git {} failed", args[0]).into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

async fn register(core: &Arc<Core>, name: &str) -> Result<ExecutorRef, Error> {
    let manifest = agent_registry::BUILTIN_MANIFESTS
        .iter()
        .filter_map(|s| ProviderManifest::parse_toml(s).ok())
        .find(|m| m.id.as_str() == name)
        .ok_or("installation missing")?;
    let report =
        agent_registry::discover_and_probe(&manifest, &DiscoveryContext::from_current_process())
            .await?
            .into_iter()
            .find(|p| {
                p.version.is_some()
                    && matches!(
                        p.status,
                        agent_registry::InstallationStatus::Installed
                            | agent_registry::InstallationStatus::Ready
                    )
            })
            .ok_or("agent unavailable")?;
    let version = report.version.ok_or("version missing")?.to_string();
    let id = installation::identity(core, name).await?;
    println!("agent {name} {version}");
    let driver: Arc<dyn AgentDriver> = match name {
        "codex" => Arc::new(codex_driver::CodexDriver::new(
            &report.executable,
            id,
            version,
        )?),
        "claude-code" => Arc::new(claude_driver::ClaudeDriver::new(
            name,
            &id,
            report.executable,
            Some(version),
            SessionResumeCapability::Supported,
        )?),
        _ => return Err("unknown driver".into()),
    };
    let executor = driver.executor().clone();
    installation::register(core, driver).await?;
    Ok(executor)
}

async fn bot(core: &Arc<Core>, request: BotCall) -> Result<Value, Error> {
    Ok(core
        .workflow_call(ActorRef::LocalUser, WorkflowCall::Bot { request })
        .await?)
}
fn is_scoped_edit(
    approval: &agent_protocol::PendingApproval,
    provider: &str,
    kind: NodeKind,
    tracked: &[&str; 2],
) -> bool {
    // Simulate the user's one-file consent. No shell, move, new files,
    // session grants, ambiguous summaries or broad write approvals.
    let summary: Value = serde_json::from_str(&approval.command_summary).unwrap_or_default();
    let input = summary.get("input").unwrap_or(&summary);
    let allowed_path = match kind {
        NodeKind::Implement => Some(tracked[0]),
        NodeKind::Test => Some(tracked[1]),
        _ => None,
    };
    allowed_path.is_some_and(|path| match (provider, approval.tool_name.as_str()) {
        ("claude-code", "Edit") => {
            input["file_path"] == path
                && input["new_string"].is_string()
                && input["old_string"].is_string()
        }
        ("codex", "fileChange") => {
            input["scope"] == "reported_files"
                && input["detailsSource"] == "matching_item_started"
                && input["grantRoot"].is_null()
                && input["files"].as_array().is_some_and(|files| {
                    files.len() == 1
                        && files[0]["path"]["path"] == path
                        && files[0]["path"]["relativeTo"] == "current_working_directory"
                        && files[0]["kind"]["type"] == "update"
                        && files[0]["kind"]["movePath"].is_null()
                        && files[0]["diff"].is_string()
                })
        }
        _ => false,
    })
}

#[tokio::main]
async fn main() -> Result<(), Error> {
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
    let tracked = [
        "website/downloads.mjs",
        "scripts/website-downloads.test.mjs",
    ];
    let snapshot = || tracked.map(|p| std::fs::read(repo.join(p)).ok());
    let original = snapshot();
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
    println!("source {source}:website/downloads.mjs base {base}");
    let core = Core::new(Arc::new(SqliteStore::open_in_memory()?))
        .with_conversation_drafts(root.join("drafts"));
    let core = Arc::new(core);
    let codex = register(&core, "codex").await?;
    register(&core, "claude-code").await?;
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
    let goal = "请为 DogCodes 官网下载模块新增并导出纯函数 countAvailableDownloads，统计已有平台中具备非空下载链接的平台数，缺少数据时返回零，自主完成开发和验收。";
    std::fs::write(evidence.join("goal.txt"), goal)?;
    let instructions = concat!(
        "Inspect the selected project with inspect_project before autonomous dispatch. ",
        "Require independent testing by a different provider from implementation. ",
        "Use default models. This isolated offline module needs only native file reads ",
        "and edits within each worktree; require edits only in the existing relevant ",
        "files through the native file editing tool. No shell execution, network, ",
        "installs, commits or external writes. Core runs the Node tests. Keep responses concise."
    );
    bot(
        &core,
        BotCall::Save {
            version: 0,
            profile: BotProfile {
                executor: Some(codex),
                system_prompt: instructions.into(),
                ..BotProfile::default()
            },
        },
    )
    .await?;
    bot(
        &core,
        BotCall::Send {
            request_id: CommandId::new(),
            version: 1,
            project_id: Some(project_id.clone()),
            workflow_id: None,
            text: goal.into(),
        },
    )
    .await?;
    let reply = tokio::time::timeout(Duration::from_mins(6), async {
        loop {
            let inbox = bot(
                &core,
                BotCall::Inbox {
                    before: None,
                    after: None,
                },
            )
            .await?;
            if inbox["pending"] == false {
                break Ok::<_, Error>(inbox["items"][0]["data"]["response"].clone());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    })
    .await??;
    std::fs::write(
        evidence.join("reply.json"),
        serde_json::to_vec_pretty(&reply)?,
    )?;
    println!("tool trace {} error {}", reply["tools"], reply["error"]);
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
            "{} {:?} {} {}",
            n.id, n.kind, n.executor.provider_id, n.permission_mode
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
                for approval in core.pending_approvals(&attempt.task_id, 1).await? {
                    let allowed = is_scoped_edit(
                        &approval,
                        step.executor.provider_id.as_str(),
                        step.kind,
                        &tracked,
                    );
                    let option = approval
                        .options
                        .iter()
                        .find(|o| o.semantic_role == "approve_once");
                    println!("native approval {} allowed={allowed}", approval.tool_name);
                    let Some(option) = option.filter(|_| allowed) else {
                        stop = true;
                        break;
                    };
                    let mut command = CommandEnvelope::local(CoreCommand::RespondToApproval(
                        agent_protocol::RespondToApproval {
                            task_id: attempt.task_id.clone(),
                            turn_id: approval.turn_id,
                            approval_id: approval.approval_id,
                            requested_at_sequence: approval.requested_at_sequence,
                            option_id: option.option_id.clone(),
                            answer: None,
                        },
                    ));
                    command.expected_stream_version = core
                        .bootstrap()
                        .await?
                        .tasks
                        .iter()
                        .find(|task| task.task_id == attempt.task_id)
                        .map(|task| task.stream_version);
                    core.execute(command).await?;
                }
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
