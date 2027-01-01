//! P23 opt-in paid multi-repository test, with a separate process per checkpoint.
//! Only public `DogCodes` release modules are exported. No real remote or PR.
//! `cargo run --locked -p agent-store --example live_continuity -- --run`
#[path = "support/installation.rs"]
mod installation;
use agent_core::Core;
use agent_domain::{ExecutorRef, ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{
        Access, Check, Companion, Control, Criterion, DeliveryPolicy, Node, NodeKind, Phase, Plan,
        Requirement, Signal, Status, Supervision, Workflow,
    },
};
use agent_registry::{DiscoveryContext, ProviderManifest};
use agent_store::SqliteStore;
use driver_api::{AgentDriver, SessionResumeCapability};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};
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

const SOURCE: &str = "b7aa70498cbd08d7663461cbfb3c6c81fff39d48";
const MANIFEST: [&str; 2] = [
    "scripts/updater-manifest.mjs",
    "scripts/updater-manifest.test.mjs",
];
const WEBSITE: [&str; 2] = [
    "website/downloads.mjs",
    "scripts/website-downloads.test.mjs",
];

fn export(root: &Path, name: &str, files: [&str; 2]) -> Result<PathBuf, Error> {
    let dir = root.join(name);
    fs::create_dir(&dir)?;
    let archive = root.join(format!("{name}.tar"));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut args = vec![
        "archive",
        "--format=tar",
        "-o",
        archive.to_str().ok_or("bad path")?,
        SOURCE,
        files[0],
        files[1],
    ];
    if files == MANIFEST {
        args.extend([
            "apps/desktop/src-tauri/src/app_update/fixtures/package.bin.sig",
            "apps/desktop/src-tauri/src/app_update/fixtures/package-unversioned.bin.sig",
        ]);
    }
    git(&source, &args)?;
    if !Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .current_dir(&dir)
        .status()?
        .success()
    {
        return Err("unable to export public module".into());
    }
    fs::write(
        dir.join("package.json"),
        r#"{"private":true,"type":"module"}"#,
    )?;
    let preflight = Command::new("node")
        .arg("--test")
        .current_dir(&dir)
        .output()?;
    fs::write(root.join(format!("{name}.tap")), preflight.stdout)?;
    if !preflight.status.success() {
        return Err("exported public module failed its own tests".into());
    }
    git(&dir, &["init", "-q"])?;
    git(&dir, &["add", "."])?;
    git(
        &dir,
        &["commit", "-qm", &format!("Export {name} from {SOURCE}")],
    )?;
    Ok(dir)
}

async fn plan(
    core: &Arc<Core>,
    dir: &Path,
    codex: &ExecutorRef,
    claude: &ExecutorRef,
    parent: Option<WorkflowId>,
) -> Result<Plan, Error> {
    let project_id = ProjectId::new();
    let child = parent.is_some();
    let (files, goal, criterion) = if child {
        (
            MANIFEST,
            "Add an exported pure installerTargets(manifest) function for website compatibility. Use only existing manifest.platforms entries with a nonblank string url, ignore unknown platforms, return [] if absent. Preserve existing release behavior.",
            "installerTargets returns available keys in fixed order darwin-aarch64, darwin-x86_64, windows-x86_64 (respectively Apple Silicon, Mac Intel, Windows x64). Omit unavailable keys.",
        )
    } else {
        (
            WEBSITE,
            "Consume the approved companion contract in verifiedProjects. Add an exported pure linksForTargets(downloads, targets) taking the existing signedClientDownloads result and the ordered list of target keys returned by the companion. Return the nonblank matching installer URLs in input order, skipping unknown keys or missing links. Empty or missing inputs return [].",
            "linksForTargets maps the companion's three canonical keys to macArm, macIntel and windows in requested order and ignores unknown or unavailable entries.",
        )
    };
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            project_id: project_id.clone(),
            display_name: if child { "Manifest" } else { "Downloads" }.into(),
            path: dir.to_str().ok_or("invalid path")?.into(),
            additional_directories: vec![],
            target_id: None,
        },
    )))
    .await?;
    let implementation = format!(
        "Only edit {}. No shell writes, installs, network access, commits, or other files. Core executes the checks. Keep your report short. {}",
        files[0],
        if child {
            "Report the public contract."
        } else {
            "Start your report with the exact full companion head from verifiedProjects[0].head, then state the mapping you used."
        }
    );
    let tests = format!(
        "Only edit {}. Add a node:test DC01 covering the public behavior and boundary cases. Keep all existing tests. Use native Read and Edit only. No shell, network, installs or commits. Core runs the tests independently.",
        files[1]
    );
    let nodes = vec![
        node(
            "impl",
            codex,
            NodeKind::Implement,
            "default",
            &[],
            &implementation,
        ),
        node(
            "tests",
            claude,
            NodeKind::Test,
            "acceptEdits",
            &["impl"],
            &tests,
        ),
        node(
            "review",
            codex,
            NodeKind::Review,
            "read-only",
            &["impl", "tests"],
            "Independently verify the change, tests, interface and check evidence on this exact candidate. Respect the JSON review protocol. No writes, installs, network or commits.",
        ),
    ];
    Ok(Plan {
        attachments: vec![],
        schedule: None,
        bot_id: None,
        full_access: false,
        project_id,
        project_version: 1,
        target_id: None,
        revision: 1,
        parent_task_id: None,
        goal: goal.into(),
        deliverable: "review".into(),
        upstream: vec![],
        additional_deliverables: vec![],
        max_parallel: 1,
        max_attempts: 2,
        memories: vec![],
        nodes,
        delivery: Some(DeliveryPolicy {
            shadow: None,
            source_head: None,
            ui_runtime: None,
            base: git(dir, &["rev-parse", "HEAD"])?,
            max_reworks: 1,
            candidates: false,
            checks: vec![Check::Node, Check::Acceptance],
        }),
        supervision: Some(Box::new(Supervision {
            assessment: None,
            backup_executor: None,
            takeover_executors: vec![],
            executor: codex.clone(),
            model: None,
            thinking: None,
            criteria: vec![Criterion {
                label: criterion.into(),
                kind: Requirement::Contract,
            }],
            max_turns: 16,
            max_starts: 8,
            max_minutes: 40,
            stall_minutes: 5,
            recall: false,
            delay_minutes: 0,
            patrol_minutes: 0,
            patrol_count: 0,
            watch_pr: None,
            companions: vec![],
            parent,
        })),
    })
}

fn accepted(w: &Workflow) -> Result<&str, Error> {
    let d = w.delivery.as_ref().ok_or("missing delivery")?;
    let policy = w.plan.delivery.as_ref().ok_or("missing policy")?;
    let verified = |round, head: &str, check| {
        d.checks
            .iter()
            .any(|c| c.round == round && c.check == check && c.head == head && c.exit == Some(0))
    };
    if w.status != Status::Completed
        || !d.ready
        || w.desk
            .as_ref()
            .is_none_or(|s| s.approved.as_ref() != Some(&d.head))
        || !verified(0, &policy.base, Check::Node)
        || !verified(d.round, &d.head, Check::Node)
        || !verified(d.round, &d.head, Check::Acceptance)
        || d.revisions.len() != 2
        || w.attempts.len() != 3
        || w.attempts
            .values()
            .any(|v| v.len() != 1 || !matches!(v[0].phase, Phase::Succeeded { .. }))
    {
        return Err("missing acceptance or duplicate attempts/revisions".into());
    }
    Ok(&d.head)
}

fn imported(main: &Workflow, child: &Workflow) -> Result<(), Error> {
    let head = accepted(child)?;
    let desk = main.desk.as_ref().ok_or("missing parent desk")?;
    let [item] = desk.imports.as_slice() else {
        return Err("expected one imported contract".into());
    };
    if item.id != child.id
        || item.head != head
        || !item.summary.contains("darwin-aarch64")
        || item.summary.contains("diff --git")
    {
        return Err("linked project evidence mismatch".into());
    }
    Ok(())
}

async fn save(root: &Path, core: &Arc<Core>, name: &str, w: &Workflow) -> Result<(), Error> {
    fs::write(
        root.join(format!("{name}.json")),
        serde_json::to_vec_pretty(w)?,
    )?;
    for (node, history) in &w.attempts {
        for a in history {
            let path = root.join(format!("{name}-{node}-{}.txt", a.number));
            if !path.exists() && matches!(a.phase, Phase::Succeeded { .. }) {
                fs::write(path, core.workflow_report(&w.id, node, a.number).await?)?;
            }
        }
    }
    let desk = w.desk.as_ref().ok_or("missing supervisor")?;
    println!(
        "{name} v{} {:?} turns={} attempts={} imports={} issue={:?} attention={:?}",
        w.version,
        w.status,
        desk.turns,
        w.attempts.len(),
        desk.imports.len(),
        w.delivery.as_ref().and_then(|d| d.issue.as_deref()),
        desk.attention
    );
    Ok(())
}

fn load(root: &Path, name: &str) -> Result<Workflow, Error> {
    Ok(serde_json::from_slice(&fs::read(
        root.join(format!("{name}.json")),
    )?)?)
}

async fn run_until(
    root: &Path,
    core: &Arc<Core>,
    id: &WorkflowId,
    child_id: &WorkflowId,
    checkpoint: bool,
) -> Result<(Workflow, Workflow), Error> {
    let deadline = tokio::time::Instant::now() + Duration::from_mins(18);
    let mut versions = [0; 2];
    loop {
        core.reconcile_workflows().await?;
        let main = core.workflow(id).await?;
        let child = core.workflow(child_id).await?;
        let mut stop = tokio::time::Instant::now() > deadline;
        for (i, (name, w)) in [("primary", &main), ("manifest", &child)]
            .into_iter()
            .enumerate()
        {
            if versions[i] != w.version {
                versions[i] = w.version;
                save(root, core, name, w).await?;
            }
            stop |= w.desk.as_ref().is_some_and(|s| s.attention.is_some())
                || w.delivery.as_ref().is_some_and(|d| d.issue.is_some())
                || w.status == Status::Cancelled;
            for attempt in w.attempts.values().filter_map(|v| v.last()) {
                if matches!(attempt.phase, Phase::Running)
                    && !core
                        .pending_approvals(&attempt.task_id, 1)
                        .await?
                        .is_empty()
                {
                    eprintln!("Unexpected native approval; no approvals granted.");
                    stop = true;
                }
            }
        }
        if stop {
            if main.status == Status::Active {
                core.control_workflow(id, main.version, Control::Cancel)
                    .await?;
            }
            return Err("run blocked, cancelled or timed out".into());
        }
        if checkpoint
            && main
                .desk
                .as_ref()
                .is_some_and(|desk| !desk.imports.is_empty())
        {
            imported(&main, &child)?;
            if !main.attempts.is_empty()
                || main.delivery.is_some()
                || main
                    .desk
                    .as_ref()
                    .is_some_and(|desk| desk.pending.is_some())
            {
                return Err("not at a stable import boundary".into());
            }
            return Ok((main, child));
        }
        if !checkpoint && main.finished() {
            imported(&main, &child)?;
            accepted(&main)?;
            return Ok((main, child));
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
    }
}

fn verify_contract(root: &Path, main: &Workflow, child: &Workflow) -> Result<(), Error> {
    let mut urls = Vec::new();
    for (name, w, files) in [("downloads", main, WEBSITE), ("manifest", child, MANIFEST)] {
        let delivery = w.delivery.as_ref().ok_or("missing delivery")?;
        let base = &w.plan.delivery.as_ref().ok_or("missing base")?.base;
        let dir = root.join(name);
        let integration =
            Path::new(&delivery.directory).join(format!("integration-{}", delivery.head));
        let changed = git(&integration, &["diff", "--name-only", base, &delivery.head])?;
        if git(&dir, &["rev-parse", "HEAD"])? != *base
            || !git(&dir, &["status", "--porcelain"])?.is_empty()
            || git(&integration, &["rev-parse", "HEAD"])? != delivery.head
            || !git(
                &integration,
                &["status", "--porcelain", "--", files[0], files[1]],
            )?
            .is_empty()
            || changed.lines().count() != 2
            || !files.iter().all(|f| changed.lines().any(|c| c == *f))
        {
            return Err("source changed, integration dirty, or unexpected candidate scope".into());
        }
        urls.push(integration.join(files[0]));
    }
    // Consume the *actual* approved companion output in the other project.
    let contract = r"
import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
const {linksForTargets}=await import(pathToFileURL(process.argv[1]));
const {installerTargets}=await import(pathToFileURL(process.argv[2]));
const platforms={'windows-x86_64':{url:'win'},'darwin-aarch64':{url:'apple'},'darwin-x86_64':{url:'intel'},'linux-aarch64':{url:'unused'}};
const downloads={macArm:'one',macIntel:'two',windows:'three'};
assert.deepEqual(linksForTargets(downloads,installerTargets({platforms})),['one','two','three']);
platforms['darwin-x86_64'].url=' ';
assert.deepEqual(linksForTargets(downloads,installerTargets({platforms})),['one','three']);
console.log('PASS approved manifest targets -> downloads');
";
    let check = Command::new("node")
        .current_dir(root)
        .args(["--input-type=module", "--eval", contract])
        .args(urls)
        .output()?;
    if !check.status.success() {
        return Err("cross-project contract failed".into());
    }
    fs::write(root.join("contract.log"), check.stdout)?;
    Ok(())
}

async fn publish(root: &Path, core: &Arc<Core>, w: &Workflow, stage: &str) -> Result<(), Error> {
    let remote = root.join("origin.git");
    let origin = remote.to_str().ok_or("bad path")?;
    let head = accepted(w)?;
    let branch = format!("codex/dogcodes-{}", w.id);
    if git(
        &root.join("downloads"),
        &["remote", "get-url", "--push", "origin"],
    )? != origin
    {
        return Err("unexpected remote".into());
    }
    let send = || core.publish_candidate(&w.id, w.version, head, origin, false);
    if stage == "recover" {
        if remote.exists() || send().await.is_ok() || remote.exists() {
            return Err("expected an unavailable local remote".into());
        }
        println!("offline publication rejected, restarting with the same approved candidate");
        return Ok(());
    }
    if stage == "online" {
        git(root, &["init", "--bare", "-q", "origin.git"])?;
        git(&remote, &["config", "core.logAllRefUpdates", "true"])?;
        if core
            .publish_candidate(&w.id, w.version, &"0".repeat(40), origin, false)
            .await
            .is_ok()
            || !git(&remote, &["for-each-ref"])?.is_empty()
        {
            return Err("unapproved revision was published".into());
        }
    }
    if remote.canonicalize()? != remote
        || send().await? != branch
        || git(
            &remote,
            &["for-each-ref", "--format=%(refname) %(objectname)"],
        )? != format!("refs/heads/{branch} {head}")
        || git(
            &remote,
            &[
                "reflog",
                "show",
                "--format=%H",
                &format!("refs/heads/{branch}"),
            ],
        )? != head
        || core.bootstrap().await?.tasks.len() != 6
    {
        return Err("unexpected remote state or duplicate tasks".into());
    }
    println!("PASS {stage} local branch {branch} at {head}, one ref update");
    Ok(())
}

async fn process(root: &Path, stage: &str) -> Result<(), Error> {
    let db = root.join("runs.sqlite");
    if db.exists() == (stage == "start") {
        return Err("unexpected database state".into());
    }
    let core = Arc::new(
        Core::new(Arc::new(SqliteStore::open(&db)?))
            .with_history_query_program(std::env::current_exe()?)
            .with_conversation_drafts(root.join("drafts")),
    );
    println!("phase {stage} pid={}", std::process::id());
    fs::write(
        root.join(format!("{stage}.pid")),
        std::process::id().to_string(),
    )?;
    if stage == "monitor" {
        let cards = core
            .workflow_call(
                ActorRef::PairedDevice(agent_domain::DeviceId::new()),
                agent_core::workflow::WorkflowCall::Monitor { after: 0 },
            )
            .await?;
        let rows = cards["rows"].as_array().ok_or("missing cards")?;
        if rows.len() != 2
            || cards["more"] != false
            || rows.iter().any(|r| {
                r["status"] != "completed"
                    || r["steps"].as_array().is_none_or(|steps| {
                        steps.len() != 3 || steps.iter().any(|s| s["state"] != "completed")
                    })
            })
        {
            return Err("incomplete paired device results".into());
        }
        fs::write(
            root.join("monitor.json"),
            serde_json::to_vec_pretty(&cards)?,
        )?;
        println!("PASS paired monitor reports both deliveries");
        return Ok(());
    }
    if stage == "start" {
        let codex = register(&core, "codex").await?;
        let claude = register(&core, "claude-code").await?;
        let manifest = export(root, "manifest", MANIFEST)?;
        let downloads = export(root, "downloads", WEBSITE)?;
        let origin = root.join("origin.git");
        git(
            &downloads,
            &[
                "remote",
                "add",
                "origin",
                origin.to_str().ok_or("bad path")?,
            ],
        )?;
        let id = WorkflowId::new();
        let child_id = WorkflowId::new();
        let mut main = plan(&core, &downloads, &codex, &claude, None).await?;
        let child = plan(&core, &manifest, &codex, &claude, Some(id.clone())).await?;
        main.supervision
            .as_mut()
            .ok_or("no supervision")?
            .companions
            .push(Companion {
                id: child_id.clone(),
                plan: child,
            });
        println!("source {SOURCE} primary {id} companion {child_id}");
        core.start_workflow(&id, ActorRef::LocalUser, main).await?;
        let (w, c) = run_until(root, &core, &id, &child_id, true).await?;
        save(root, &core, "before-primary", &w).await?;
        save(root, &core, "before-manifest", &c).await?;
        println!(
            "checkpoint imported {} before primary launch",
            accepted(&c)?
        );
        return Ok(());
    }
    let before = load(root, "before-primary")?;
    let child = load(root, "before-manifest")?;
    if core.workflow(&child.id).await? != child || core.workflows(false).await?.len() != 2 {
        return Err("companion state did not survive restart".into());
    }
    if stage == "recover" {
        register(&core, "codex").await?;
        register(&core, "claude-code").await?;
        // Retry confirmation with the original ID to reproduce a lost acknowledgement.
        let replay = core
            .start_workflow(&before.id, ActorRef::LocalUser, before.plan.clone())
            .await?;
        if replay != before || core.bootstrap().await?.tasks.len() != 3 {
            return Err("confirmation replay changed the workflow or task count".into());
        }
        let (w, c) = run_until(root, &core, &before.id, &child.id, false).await?;
        let desk = w.desk.as_ref().ok_or("missing desk")?;
        if c != child
            || core.bootstrap().await?.tasks.len() != 6
            || desk
                .history
                .iter()
                .filter(|r| matches!(r.wake.signal, Signal::Triggered))
                .count()
                != 1
            || !core
                .workflow_report(&w.id, "impl", 1)
                .await?
                .contains(accepted(&child)?)
        {
            return Err("duplicate task, altered companion or missing imported reference".into());
        }
        verify_contract(root, &w, &c)?;
        println!(
            "PASS restored {} -> {} six unique tasks, tested cross-project contract",
            accepted(&c)?,
            accepted(&w)?
        );
    }
    let main = core.workflow(&before.id).await?;
    if main != load(root, "primary")? || core.workflow(&child.id).await? != child {
        return Err("checkpoint did not survive publication restart".into());
    }
    publish(root, &core, &main, stage).await
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    if agent_core::history_bridge::run_query_if_requested() {
        return Ok(());
    }
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.first().map(String::as_str) != Some("--run") {
        return Err("Pass --run to spend real model quota on isolated public modules".into());
    }
    if let [_, stage] = args.as_slice() {
        let dir = std::env::current_dir()?.canonicalize()?;
        if !matches!(
            stage.as_str(),
            "start" | "recover" | "online" | "replay" | "monitor"
        ) || dir.parent() != Some(std::env::temp_dir().canonicalize()?.as_path())
            || !dir
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("dc-continuity-"))
        {
            return Err("invalid private phase directory".into());
        }
        return process(&dir, stage).await;
    }
    if args.len() != 1 {
        return Err("unexpected arguments".into());
    }
    let root = tempfile::Builder::new()
        .prefix("dc-continuity-")
        .tempdir()?
        .keep()
        .canonicalize()?;
    println!("evidence {}", root.display());
    for phase in ["start", "recover", "online", "replay", "monitor"] {
        let status = Command::new(std::env::current_exe()?)
            .args(["--run", phase])
            .current_dir(&root)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()?;
        if !status.success() {
            return Err(format!("{phase} failed; see {}", root.display()).into());
        }
    }
    Ok(())
}
