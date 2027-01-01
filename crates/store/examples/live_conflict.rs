//! P22. Real, concurrent Claude/Codex disagreement on one line of the public
//! `DogCodes` website. No remote. Keep disposable run.json and private Git refs.
//! `cargo run --locked -p agent-store --features live-probes --example live_conflict -- --run`
//! With `--coordinator` the primary Claude coordinator hands over to Codex
//! until reset. The test role has no substitute and must wait for Claude.
//! With `--agy` require a real Gemini worker rejection and hand over to Codex.
//! With `--agy-claude` run the same case with an available Claude coordinator.
//! Append `--quota` to exercise an already exhausted default Claude account.
//! The quota variant requires a real native rejection and preserves the first commit.
#[path = "support/installation.rs"]
mod installation;
use agent_core::Core;
use agent_domain::{ExecutorRef, ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{
        Access, Check, Control, Criterion, DeliveryPolicy, Node, NodeKind, Phase, Plan,
        Requirement, Status, Supervision,
    },
};
use agent_registry::{DiscoveryContext, ProviderManifest};
use agent_store::SqliteStore;
use driver_api::{AgentDriver, QuotaProvider, SessionResumeCapability};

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

async fn register(core: &Arc<Core>, name: &str, quota: bool) -> Result<ExecutorRef, Error> {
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
        "claude-code" => {
            let claude = claude_driver::ClaudeDriver::new(
                name,
                &id,
                report.executable,
                Some(version),
                SessionResumeCapability::Supported,
            )?;
            if quota {
                let usage = claude.read_quota(None).await?;
                let window = usage
                    .windows
                    .iter()
                    .find(|v| v.scope.is_none() && v.used_percent == Some(100.0))
                    .ok_or("No exhausted account window. Refusing to burn quota.")?;
                println!(
                    "Claude {} exhausted, reset {:?}",
                    window.id, window.resets_at_unix
                );
            }
            Arc::new(claude)
        }
        "antigravity" => Arc::new(antigravity_driver::AntigravityDriver::new(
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
fn node(
    id: &str,
    executor: &ExecutorRef,
    kind: NodeKind,
    mode: &str,
    inputs: &[&str],
    instruction: &str,
) -> Node {
    Node {
        pinned: false,
        routing: None,
        specialty: None,
        thinking: None,
        id: id.into(),
        kind,
        executor: executor.clone(),
        access: if kind == NodeKind::Review {
            Access::ReadOnly
        } else {
            Access::Write
        },
        devices: std::collections::BTreeSet::new(),
        model: None,
        permission_mode: mode.into(),
        inputs: inputs.iter().map(|s| (*s).into()).collect(),
        after: vec![],
        instruction: instruction.into(),
    }
}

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
    let scenario = std::env::args().nth(2);
    let coordinator = scenario.as_deref() == Some("--coordinator");
    let claude_lead = scenario.as_deref() == Some("--agy-claude");
    let agy = claude_lead || scenario.as_deref() == Some("--agy");
    let quota = coordinator || agy || scenario.as_deref() == Some("--quota");
    let temp = tempfile::Builder::new().prefix("dc-conflict-").tempdir()?;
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
        .with_history_query_program(std::env::current_exe()?)
        .with_conversation_drafts(root.join("drafts"));
    let core = Arc::new(core);
    let codex = register(&core, "codex", quota).await?;
    let limited = register(
        &core,
        if agy { "antigravity" } else { "claude-code" },
        quota,
    )
    .await?;
    let lead = if claude_lead {
        register(&core, "claude-code", false).await?
    } else if coordinator {
        limited.clone()
    } else {
        codex.clone()
    };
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

    let goal = if quota {
        "Extend chooseDownload to support windows and win32 in separate steps, preserving existing behavior. If an executor runs out of quota, switch the failed task to another authorized executor with the same role, retaining completed work. Never commit, install or use network."
    } else {
        "In an offline collaboration test, preserve existing downloads and extend chooseDownload to accept Windows aliases windows and win32. The two implementation tasks intentionally edit the same condition in parallel. On conflict retry only the unmerged contribution using the integrated head. Never commit, install, use network or modify anything outside this task."
    };
    let mut nodes = vec![
        node(
            "alias",
            &limited,
            NodeKind::Implement,
            "acceptEdits",
            &[],
            "Only use Read and Edit, no shell commands. Edit only website/downloads.mjs. Extend the existing if (os === 'win') on the very same line by adding || os === 'windows'. Do not add win32, that belongs to a separate task. No tests or other edits.",
        ),
        node(
            "platform",
            &codex,
            NodeKind::Implement,
            "default",
            &[],
            "Edit only website/downloads.mjs. Extend the existing if (os === 'win') condition on the same line by adding || os === 'win32'. Do not add windows yourself. Preserve it when already present. Do not run commands beyond reading and applying this patch.",
        ),
        node(
            "tests",
            &limited,
            NodeKind::Test,
            "acceptEdits",
            &["alias", "platform"],
            "Use only Read and Edit tools, no shell commands. Append to scripts/website-downloads.test.mjs one node:test named 'DC01 Windows aliases' with independent assertions that chooseDownload maps win, win32 and windows to the same expected Windows installer URL and that an unsupported OS returns null. No other edits. The system runs tests.",
        ),
        node(
            "review",
            &codex,
            NodeKind::Review,
            "read-only",
            &["alias", "platform", "tests"],
            "Inspect actual integrated code and tests for both aliases and existing behavior. End with the required review JSON.",
        ),
    ];
    if quota {
        nodes[0].executor = codex.clone();
        nodes[0].permission_mode = "default".into();
        nodes[0].instruction="Edit only website/downloads.mjs. Add the windows alias alongside win in chooseDownload. Leave win32 to the next step. No other changes.".into();
        nodes[1].executor = limited.clone();
        nodes[1].permission_mode = "acceptEdits".into();
        nodes[1].inputs = vec!["alias".into()];
        nodes[2].executor = codex.clone();
        nodes[2].permission_mode = "default".into();
        nodes[2].instruction = nodes[2]
            .instruction
            .replace("Use only Read and Edit tools, no shell commands. ", "");
    }
    if coordinator {
        nodes[2].executor = limited.clone();
        nodes[2].permission_mode = "acceptEdits".into();
        nodes[2]
            .instruction
            .insert_str(0, "Use only Read and Edit tools, no shell commands. ");
    }
    if agy {
        nodes[1].model = Some("gemini-4-neon".into());
        nodes[1].permission_mode = "desktop-approvals".into();
    }
    let plan = Plan {
        attachments: vec![],
        schedule: None,
        bot_id: None,
        full_access: false,
        project_id,
        project_version: 1,
        revision: 1,
        parent_task_id: None,
        target_id: None,
        goal: goal.into(),
        deliverable: "review".into(),
        upstream: vec![],
        additional_deliverables: vec![],
        max_parallel: 2,
        max_attempts: 3,
        memories: vec![],
        nodes,
        delivery: Some(DeliveryPolicy {
            shadow: None,
            source_head: None,
            ui_runtime: None,
            base: base.clone(),
            max_reworks: 2,
            candidates: false,
            checks: vec![Check::Node, Check::Acceptance],
        }),
        supervision: Some(Box::new(Supervision {
            assessment: None,
        backup_executor:None,
            takeover_executors:coordinator.then(||codex.clone()).into_iter().collect(),
            executor: lead,
            model: None,
            thinking: None,
            criteria: vec![Criterion {
                label: "chooseDownload accepts win, win32 and windows for Windows while preserving unsupported OS handling".into(),
                kind: Requirement::Behavior,
            }],
            max_turns: 16,
            max_starts: 10,
            max_minutes: if coordinator {40} else {20},
            stall_minutes: 4,
            recall: false,
            delay_minutes: 0,
            patrol_minutes: 0,
            patrol_count: 0,
            watch_pr: None,
            companions: vec![],
            parent: None,
        })),
    };
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan).await?;
    let evidence = temp.keep();
    println!("workflow {id} evidence {}", evidence.display());
    let mut parallel = false;
    let mut version = 0;
    let limit =
        tokio::time::Instant::now() + Duration::from_mins(if coordinator { 38 } else { 18 });
    loop {
        core.reconcile_workflows().await?;
        let w = core.workflow(&id).await?;
        parallel |= w.occupied() == 2;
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
            if coordinator {
                println!(
                    "blocks={} coordinator={:?} test={:?}",
                    desk.quota_blocks.len(),
                    desk.pending
                        .as_ref()
                        .and_then(|p| p.coordinator.as_ref())
                        .map(|x| x.provider_id.as_str()),
                    w.current("tests").map(|a| &a.phase)
                );
            }
            std::fs::write(evidence.join("run.json"), serde_json::to_vec_pretty(&w)?)?;
            for node in ["alias", "platform", "tests", "review"] {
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

            if (!quota && !parallel)
                || !d.ready
                || d.round != if quota { 1 } else { 2 }
                || w.attempts["alias"].len() != 1
                || w.attempts["platform"].len() != 2
                || w.attempts["tests"].len() != if coordinator { 2 } else { 1 }
                || w.attempts["review"].len() != 1
                || w.desk
                    .as_ref()
                    .is_none_or(|desk| desk.approved.as_ref() != Some(&d.head))
                || !d
                    .checks
                    .iter()
                    .any(|v| v.round == 0 && v.head == base && v.exit == Some(0))
                || ![Check::Node, Check::Acceptance].into_iter().all(|check| {
                    d.checks
                        .iter()
                        .any(|v| v.head == d.head && v.check == check && v.exit == Some(0))
                })
            {
                return Err("Expected one retry, clean baseline and final checks".into());
            }
            if coordinator {
                let desk = w.desk.as_ref().ok_or("missing desk")?;
                let held = &w.attempts["tests"][0];
                let resumed = &w.attempts["tests"][1];
                let Phase::Failed {
                    retry_at: Some(at),
                    ref reason,
                } = held.phase
                else {
                    return Err("worker never waited".into());
                };
                let switched = desk
                    .history
                    .iter()
                    .position(|r| r.wake.coordinator.as_ref() == Some(&codex))
                    .ok_or("no backup")?;
                if reason != "quota_exhausted"
                    || held.executor != resumed.executor
                    || held.inputs != resumed.inputs
                    || held.base != resumed.base
                    || !desk.quota_blocks.iter().any(|q| q.executor == limited)
                    || !desk
                        .history
                        .iter()
                        .skip(switched + 1)
                        .any(|r| r.wake.coordinator.as_ref() == Some(&limited) && r.at >= at)
                {
                    return Err("missing failback or wait continuity".into());
                }
                println!("PASS primary -> backup -> primary with timed worker retry");
            }
            let db = Path::new(&d.directory).join("objects.git");
            let first = &w.attempts["alias"][0];
            let failed = &w.attempts["platform"][0];
            let retried = &w.attempts["platform"][1];
            let reference = |a: &agent_protocol::workflow::Attempt| {
                git(
                    &db,
                    &[
                        "rev-parse",
                        "--verify",
                        &format!("refs/dogcodes/tasks/{}", a.task_id),
                    ],
                )
            };
            let retained = reference(first)?;
            if quota {
                if !matches!(&failed.phase,Phase::Failed{reason,..} if reason=="quota_exhausted")
                    || failed.executor.as_ref() != Some(&limited)
                    || retried.executor != first.executor
                    || retried.task_id == failed.task_id
                    || failed.base.as_ref() != Some(&retained)
                    || retried.base != failed.base
                    || retried.inputs != failed.inputs
                    || retried.inputs.len() != 1
                    || !matches!(retried.phase, Phase::Succeeded { .. })
                {
                    return Err("quota failover or input continuity not verified".into());
                }
                println!(
                    "quota failover {} -> Codex retained={retained} head={}",
                    limited.provider_id.as_str(),
                    d.head
                );
            } else {
                let rejected = reference(failed)?;
                let repair = reference(retried)?;
                let diff = |before: &str, after: &str| {
                    git(&db, &["diff", before, after, "--", tracked[0]])
                };
                let first_diff = diff(&base, &retained)?;
                let second_diff = diff(&base, &rejected)?;
                if first.base.as_ref() != Some(&base)
                    || failed.base.as_ref() != Some(&base)
                    || retried.base.as_ref() != Some(&retained)
                    || !first_diff.contains("'windows'")
                    || first_diff.contains("'win32'")
                    || !second_diff.contains("'win32'")
                    || second_diff.contains("'windows'")
                    || !d
                        .feedback
                        .iter()
                        .any(|entry| entry.contains("Merge conflict") && entry.contains(&rejected))
                    || !d
                        .revisions
                        .iter()
                        .any(|r| r.source == repair && r.before == retained)
                {
                    return Err("Conflict origins or repaired base not verified".into());
                }
                std::fs::write(evidence.join("alias.patch"), first_diff)?;
                std::fs::write(evidence.join("conflict.patch"), second_diff)?;
                std::fs::write(evidence.join("repair.patch"), diff(&retained, &repair)?)?;
                println!(
                    "parallel conflict retained={retained} rejected={rejected} repair={repair} head={}",
                    d.head
                );
            }
            let checkout = Path::new(&d.directory).join(format!("integration-{}", d.head));
            let assertions = r"
                import { chooseDownload } from './website/downloads.mjs';
                import assert from 'node:assert/strict';
                for (const os of ['windows','win32','win']) assert.equal(chooseDownload({windows:'installer'}, {os}), 'installer');
                assert.equal(chooseDownload({windows:'installer'},{os:'linux'}),null);
            ";
            let check = Command::new("node")
                .args(["--input-type=module", "-e", assertions])
                .current_dir(&checkout)
                .status()?;
            if !check.success()
                || !std::fs::read(checkout.join(tracked[1]))?
                    .starts_with(&std::fs::read(dir.join(tracked[1]))?)
                || git(&dir, &["rev-parse", "HEAD"])? != base
                || !git(&dir, &["status", "--porcelain"])?.is_empty()
                || !git(&dir, &["remote"])?.is_empty()
                || snapshot() != original
            {
                return Err("Original or integrated behavior changed unexpectedly".into());
            }
            println!("PASS");
            return Ok(());
        }
        if w.finished() {
            return Err("ended without acceptance".into());
        }
        let mut stop = tokio::time::Instant::now() > limit
            || w.desk.as_ref().is_some_and(|s| s.attention.is_some())
            || w.delivery.as_ref().is_some_and(|d| d.issue.is_some());
        for attempt in w.attempts.values().filter_map(|v| v.last()) {
            if matches!(attempt.phase, Phase::Running)
                && !core
                    .pending_approvals(&attempt.task_id, 1)
                    .await?
                    .is_empty()
            {
                eprintln!("native approval required");
                stop = true;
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
