//! Opt-in paid P21 probe on macOS. Use a trusted, built Electron export
//! (set `DOGCODES_TEST_CUA_DRIVER`) or a clean, committed mobile snapshot.
//! `cargo run --locked -p agent-store --features live-probes --example live_explore_devices -- --run electron|android|ios SNAPSHOT "GOAL"`
//! Codex picks actions via the production explorer. An independent, tool-free
//! Claude Code session receives only this run's trace and final screenshot.
#[path = "support/explore.rs"]
mod explore;
use agent_core::Core;
use agent_protocol::workflow::UiRuntime;
use agent_store::SqliteStore;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, process::Command, sync::Arc};
type Error = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some("--run".as_ref()) {
        return Err("Pass --run to spend real Codex and Claude Code quota".into());
    }
    let runtime = match args.next().and_then(|s| s.into_string().ok()).as_deref() {
        Some("electron") => UiRuntime::Electron,
        Some("android") => UiRuntime::Android,
        Some("ios") => UiRuntime::Ios,
        _ => return Err("Expected electron, android or ios".into()),
    };
    let snapshot = fs::canonicalize(args.next().ok_or("Missing trusted snapshot")?)?;
    let goal = args
        .next()
        .and_then(|s| s.into_string().ok())
        .filter(|s| !s.trim().is_empty() && args.next().is_none())
        .ok_or("Expected one natural-language acceptance goal")?;
    let temp = tempfile::Builder::new().prefix("dc21-").tempdir()?;
    let root = temp.path().canonicalize()?;
    let project = root.join("checkout");
    let core = Core::new(Arc::new(SqliteStore::open_in_memory()?))
        .with_conversation_drafts(root.join("drafts"));
    let core = if runtime == UiRuntime::Electron {
        let driver = std::env::var_os("DOGCODES_TEST_CUA_DRIVER").ok_or("Missing CUA driver")?;
        let status = Command::new("rsync")
            .args(["-a", "--exclude=/.git", "--exclude=/.dogcodes-evidence"])
            .arg(snapshot.join(""))
            .arg(&project)
            .status()?;
        if !status.success() {
            return Err("Cannot isolate desktop snapshot".into());
        }
        core.with_computer_use(std::env::current_exe()?, driver.into(), root.join("cua"))
    } else {
        // Core's local Phone Use driver builds the Git index in a fresh simulator.
        let status = Command::new("git")
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "clone",
                "--quiet",
                "--no-hardlinks",
                "--",
            ])
            .arg(snapshot)
            .arg(&project)
            .status()?;
        if !status.success() {
            return Err("Cannot isolate mobile snapshot".into());
        }
        core
    };
    fs::create_dir(project.join(".dogcodes-evidence"))?;
    let evidence = tempfile::Builder::new()
        .prefix("dc21-results-")
        .tempdir()?
        .keep();
    println!("Evidence {}", evidence.display());
    let core = Arc::new(core);
    let executor = explore::codex(&core).await?;
    let result = core
        .probe_exploration(&project, runtime, &goal, executor)
        .await;
    let screenshot = project.join(".dogcodes-evidence/DC01.png");
    if screenshot.is_file() && screenshot.canonicalize()? == screenshot {
        fs::copy(&screenshot, evidence.join("DC01.png"))?;
    }
    let rows = result.inspect_err(|err| {
        let _ = fs::write(evidence.join("error.txt"), err);
    })?;
    let png = fs::read(evidence.join("DC01.png"))?;
    let prefix = match runtime {
        UiRuntime::Electron => "DC01 Computer Use · Electron · ",
        UiRuntime::Android => "DC01 Android · ",
        UiRuntime::Ios => "DC01 iOS · ",
        _ => return Err("Unexpected runtime".into()),
    };
    if !png.starts_with(b"\x89PNG\r\n\x1a\n")
        || rows.len() != 1
        || !rows[0].starts_with(prefix)
        || !rows[0].contains(" → expect ")
    {
        return Err(format!("Missing or inconsistent exploration evidence: {rows:?}").into());
    }
    let trace = json!({"runtime":runtime,"goal":goal,"steps":rows,"sha256":hex::encode(Sha256::digest(&png))});
    fs::write(
        evidence.join("trace.json"),
        serde_json::to_vec_pretty(&trace)?,
    )?;
    println!("{trace}");
    explore::review(&evidence, &trace, "PASS").await
}
