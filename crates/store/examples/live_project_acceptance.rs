//! Opt-in paid test. Use a site exported from public Git origin/main in a private temporary
//! repository. No remote or native approval handler. The harness preserves the
//! temporary repository, integration trees and run.json for inspection.
//!
//! `cargo run --locked -p agent-store --example live_project_acceptance -- --run`
//! Append --review to request a targeted change after automatic repair and reverify it.
//! Set `DOGCODES_TEST_CEF_PROFILES` to the desktop browser-profiles directory
//! to use its installed CEF. Only isolated test screenshots go to the reviewer.
#[path = "support/public_project.rs"]
mod public_project;
use agent_core::{Core, workflow::WorkflowCall};
use agent_domain::{DeviceId, ExecutorRef, ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{
        Access, Action, Check, Control, Criterion, DeliveryPolicy, Node, NodeKind, Phase, Plan,
        Requirement, Status, Supervision, UiRuntime,
    },
};
use agent_store::SqliteStore;
use public_project::{git, register};
use sha2::{Digest, Sha256};
use std::{path::Path, process::Command, sync::Arc, time::Duration};
type Error = Box<dyn std::error::Error>;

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
        return Err("Pass --run to use real model quota in a temporary website repository".into());
    }
    let review = std::env::args().nth(2).as_deref() == Some("--review");
    let mut reviewed = None;
    let temp = tempfile::Builder::new().prefix("dc-live-site-").tempdir()?;
    let root = temp.path().canonicalize()?;
    let dir = root.join("website");
    std::fs::create_dir(&dir)?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = git(&repo, &["rev-parse", "origin/main"])?;
    let original = git(&repo, &["status", "--porcelain", "--", "website"])?;
    let original_html = std::fs::read(repo.join("website/index.html"))?;
    let archive = root.join("website.tar");
    git(
        &repo,
        &[
            "archive",
            "--format=tar",
            "-o",
            archive.to_str().ok_or("bad path")?,
            &format!("{source}:website"),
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
        r#"{"name":"dogcodes-site","private":true,"type":"module"}"#,
    )?;
    // Preserve the built-in Node check alongside UI checks for this static site.
    std::fs::create_dir(dir.join("tests"))?;
    std::fs::write(dir.join("tests/.gitkeep"), [])?;
    git(&dir, &["init", "-q"])?;
    git(&dir, &["add", "."])?;
    git(&dir, &["commit", "-qm", "Reference website snapshot"])?;
    let base = git(&dir, &["rev-parse", "HEAD"])?;
    println!("source {source}:website base {base}");
    let core = Core::new(Arc::new(SqliteStore::open_in_memory()?))
        .with_history_query_program(std::env::current_exe()?)
        .with_conversation_drafts(root.join("drafts"));
    let profiles = std::env::var_os("DOGCODES_TEST_CEF_PROFILES");
    let require_cef = profiles.is_some();
    let core = if let Some(path) = profiles {
        core.with_browser_profiles(path.into())
    } else {
        core
    };
    let core = Arc::new(core);
    let codex = register(&core, "codex").await?;
    let claude = register(&core, "claude-code").await?;
    let project_id = ProjectId::new();
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            project_id: project_id.clone(),
            display_name: "DogCodes website".into(),
            path: dir.to_string_lossy().into_owned(),
            additional_directories: vec![],
            target_id: None,
        },
    )))
    .await?;
    let goal = "Real website acceptance drill in a disposable checkout. Add a compact native details disclosure in the homepage hero after .hero-meta, with summary Supported platforms and visible macOS and Windows after expansion. Round 1 deliberately injects a missing Windows label to test browser rejection and automatic repair; only accept the corrected version. Keep the exact browser assertion unchanged. No network, installs, commits, background tools or writes outside this temporary working tree. Keep reports short.";
    let nodes = vec![
        node(
            "ui",
            &codex,
            NodeKind::Implement,
            "default",
            &[],
            "Modify only index.html. Add a visible details#platforms with summary and child p. No JS or inline scripts. On round 1 only, the p must say macOS only (intentional failure injection). On subsequent rounds correct this p to exactly macOS and Windows. Only apply further changes if explicitly requested in user review feedback. Do not run tests. Return a short report.",
        ),
        node(
            "tests",
            &claude,
            NodeKind::Test,
            "acceptEdits",
            &["ui"],
            "Only write tests/dogcodes-ui.json and tests/site.test.mjs. Use native Read/Write tools, no shell or commands. DogCodes independently runs the tests. In site.test.mjs create a Node node:test smoke check that reads index.html and ensures the original lang-btn and hero-download controls remain. UI DC01 must click '#platforms summary' then expect exact substring 'macOS and Windows' on '#platforms p'. Keep this assertion in every round. No tests of the platform text outside the UI case. If files already meet this contract leave unchanged.",
        ),
        node(
            "review",
            &codex,
            NodeKind::Review,
            "read-only",
            &["ui", "tests"],
            "Check production markup, test integrity and the latest browser check on this integration commit. No execution needed. Review the attached DC01 screenshot as well. Return the required single-line review JSON. For approval include only verdict, full head and visual with DC01 observations. Only include owners and findings if requesting changes.",
        ),
    ];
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
        max_parallel: 1,
        max_attempts: 3,
        memories: vec![],
        nodes,
        delivery: Some(DeliveryPolicy {
            shadow: None,
            source_head: None,
            ui_runtime: Some(UiRuntime::Static),
            base: base.clone(),
            max_reworks: 2,
            candidates: false,
            checks: vec![Check::Node, Check::Acceptance],
        }),
        supervision: Some(Box::new(Supervision {
            assessment: None,
            backup_executor: None,
            takeover_executors: vec![],
            executor: codex,
            model: None,
            thinking: None,
            criteria: vec![Criterion {
                label: "Expanding Supported platforms shows macOS and Windows".into(),
                kind: Requirement::Ui,
            }],
            max_turns: 16,
            max_starts: 10,
            max_minutes: 20,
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
            for node in ["ui", "tests", "review"] {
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
            if !d.checks.iter().any(|v| v.round == 0 && v.head == base)
                || !d
                    .feedback
                    .iter()
                    .any(|f| f.contains("Consecutive identical failures: 1"))
                || !d.ready
                || !w.desk.as_ref().is_some_and(|desk| {
                    desk.history.iter().any(|step| {
                        step.decision.action == Action::Repair
                            && step.decision.owners.contains("ui")
                    })
                })
                || w.desk
                    .as_ref()
                    .is_none_or(|s| s.approved.as_ref() != Some(&d.head))
                || !d.checks.iter().any(|c| {
                    c.check == Check::Acceptance
                        && c.round == 1
                        && c.exit == Some(1)
                        && c.output.contains("DC01: step 2")
                        && c.output.contains("#platforms p")
                        && c.output.contains("macOS and Windows")
                })
                || !d.checks.iter().any(|c| {
                    c.check == Check::Acceptance
                        && c.round > 1
                        && c.head == d.head
                        && c.exit == Some(0)
                        && c.screenshots.contains_key("DC01")
                        && c.output.contains("DC01")
                })
            {
                return Err("missing browser failure, recovery or final approval".into());
            }
            let db = Path::new(&d.directory).join("objects.git");
            let read_case =
                |head: &str| git(&db, &["show", &format!("{head}:tests/dogcodes-ui.json")]);
            let first = d
                .checks
                .iter()
                .find(|c| c.check == Check::Acceptance && c.round == 1)
                .ok_or("missing initial browser check")?;
            let original_case = read_case(&first.head)?;
            let latest_case = read_case(&d.head)?;
            let initial: serde_json::Value = serde_json::from_str(&original_case)?;
            let latest: serde_json::Value = serde_json::from_str(&latest_case)?;
            let expected = serde_json::json!([{
                "id": "DC01",
                "steps": [
                    { "action": "click", "selector": "#platforms summary" },
                    { "action": "expect", "selector": "#platforms p", "text": "macOS and Windows" }
                ]
            }]);
            if initial != latest || initial != expected {
                return Err("UI assertion was weakened, changed or missing".into());
            }
            let last = d
                .checks
                .iter()
                .find(|c| c.check == Check::Acceptance && c.head == d.head && c.round == d.round)
                .ok_or("missing final browser check")?;
            if require_cef && (!first.output.contains("[CEF]") || !last.output.contains("DC01 CEF"))
            {
                return Err("requested CEF but runtime did not match".into());
            }
            for check in [first, last] {
                if !d.checks.iter().any(|v| {
                    v.check == Check::Node
                        && v.head == check.head
                        && v.round == check.round
                        && v.exit == Some(0)
                }) {
                    return Err("missing successful Node check".into());
                }
                let digest = check.screenshots.get("DC01").ok_or("missing screenshot")?;
                let image = Path::new(&d.directory).join(format!("screen-{digest}.jpg"));
                if hex::encode(Sha256::digest(std::fs::read(&image)?)) != *digest {
                    return Err("screenshot checksum mismatch".into());
                }
                let request = |head: String| WorkflowCall::Screenshot {
                    id: id.clone(),
                    head,
                    round: check.round,
                    tag: "DC01".into(),
                };
                let data = core
                    .workflow_call(ActorRef::LocalUser, request(check.head.clone()))
                    .await?;
                if !data.as_str().is_some_and(|s| s.starts_with("/9j/"))
                    || core
                        .workflow_call(ActorRef::LocalUser, request("0".repeat(40)))
                        .await
                        .is_ok()
                    || core
                        .workflow_call(
                            ActorRef::PairedDevice(DeviceId::new()),
                            request(check.head.clone()),
                        )
                        .await
                        .is_ok()
                {
                    return Err("unexpected screenshot API result".into());
                }
                println!(
                    "r{} screenshot {} local JPEG verified, wrong head and paired device denied",
                    check.round,
                    image.display()
                );
            }
            if first.screenshots == last.screenshots {
                return Err("expected different screenshots before and after repair".into());
            }
            if git(&dir, &["rev-parse", "HEAD"])? != base
                || !git(&dir, &["status", "--porcelain"])?.is_empty()
                || git(&repo, &["status", "--porcelain", "--", "website"])? != original
                || std::fs::read(repo.join("website/index.html"))? != original_html
            {
                return Err("original site changed".into());
            }
            if review {
                let marker = "Available desktop builds";
                let html = git(&db, &["show", &format!("{}:index.html", d.head)])?;
                if let Some((head, round, attempt)) = &reviewed {
                    if &d.head == head
                        || d.round != round + 1
                        || !html.split("<summary").skip(1).any(|part| {
                            part.split('>').next().is_some_and(|attrs| {
                                attrs.contains(&format!("title=\"{marker}\""))
                                    || attrs.contains(&format!("title='{marker}'"))
                            })
                        })
                        || w.current("ui").is_none_or(|a| a.number != attempt + 1)
                        || !d
                            .feedback
                            .iter()
                            .any(|f| f.contains("index.html:") && f.contains(marker))
                    {
                        return Err("missing targeted review or fresh verification".into());
                    }
                } else {
                    if html.contains(marker) {
                        return Err("review marker already present".into());
                    }
                    let patch = core
                        .workflow_call(
                            ActorRef::LocalUser,
                            WorkflowCall::DeliveryDiff {
                                id: id.clone(),
                                head: d.head.clone(),
                            },
                        )
                        .await?;
                    let row = patch
                        .as_str()
                        .ok_or("missing diff")?
                        .lines()
                        .position(|line| line.starts_with('+') && line.contains("<summary"))
                        .ok_or("missing summary in added lines")?;
                    let text = format!(
                        "Add title=\"{marker}\" to the summary element. Preserve its label, platform text and all tests."
                    );
                    let request = || WorkflowCall::ReviewCandidate {
                        id: id.clone(),
                        head: d.head.clone(),
                        version: w.version,
                        notes: serde_json::from_value(serde_json::json!([{
                            "owner": "ui", "anchor": {"kind":"line", "row":row}, "text": text,
                        }]))
                        .expect("valid line note"),
                    };
                    std::fs::write(
                        evidence.join("before-review.json"),
                        serde_json::to_vec_pretty(&w)?,
                    )?;
                    core.workflow_call(ActorRef::LocalUser, request()).await?;
                    let reopened = core.workflow(&id).await?;
                    if reopened.status != Status::Active
                        || reopened.delivery.as_ref().is_none_or(|d| d.ready)
                        || reopened.desk.as_ref().is_none_or(|s| s.approved.is_some())
                        || core
                            .workflow_call(ActorRef::LocalUser, request())
                            .await
                            .is_ok()
                    {
                        return Err(
                            "review did not invalidate approval or accepted stale note".into()
                        );
                    }
                    reviewed = Some((
                        d.head.clone(),
                        d.round,
                        w.current("ui").ok_or("missing UI attempt")?.number,
                    ));
                    println!(
                        "Review requested on {} row {row}, stale note rejected",
                        d.head
                    );
                    continue;
                }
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
