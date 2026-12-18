//! Paid P21 joint test on a pinned public `DogCodes` website export.
//! Set `DOGCODES_TEST_CEF_PROFILES` to the installed browser-profiles directory.
//! `cargo run --locked -p agent-store --features live-probes --example live_explore_web -- --run`
#[path = "support/explore.rs"]
mod explore;
use agent_core::Core;
use agent_protocol::workflow::UiRuntime;
use agent_store::SqliteStore;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, process::Command, sync::Arc};
const PUBLIC_SITE: &str = "b7aa70498cbd08d7663461cbfb3c6c81fff39d48";
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() != Some("--run") {
        return Err("Pass --run to spend real Codex and Claude Code quota".into());
    }
    let profiles =
        std::env::var_os("DOGCODES_TEST_CEF_PROFILES").ok_or("Set DOGCODES_TEST_CEF_PROFILES")?;
    let temp = tempfile::Builder::new().prefix("dc21-web-").tempdir()?;
    let root = temp.path().canonicalize()?;
    let archive = root.join("website.tar");
    if !Command::new("git")
        .args(["archive", "--output"])
        .arg(&archive)
        .args([PUBLIC_SITE, "website"])
        .status()?
        .success()
        || !Command::new("tar")
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(&root)
            .status()?
            .success()
    {
        return Err("Missing pinned public website export".into());
    }
    let project = root.join("website");
    fs::create_dir(project.join("tests"))?;
    fs::write(
        project.join("tests/dogcodes-ui.json"),
        r#"[{"id":"DC01","steps":[]}]"#,
    )?;
    let shots = project.join(".dogcodes-evidence");
    fs::create_dir(&shots)?;
    let evidence = tempfile::Builder::new()
        .prefix("dc21-web-results-")
        .tempdir()?
        .keep();
    println!("Evidence {}", evidence.display());
    let core = Arc::new(
        Core::new(Arc::new(SqliteStore::open_in_memory()?))
            .with_browser_profiles(profiles.into())
            .with_conversation_drafts(root.join("drafts")),
    );
    let executor = explore::codex(&core).await?;
    for (language, expected) in [("日语", "PASS"), ("瑞典语", "FAIL")] {
        let goal = format!(
            "切换官网界面到{language}，验证首屏主标题已翻译为{language}。只以主标题作为成功依据，不能用语言选项代替。"
        );
        let result = core
            .probe_exploration(&project, UiRuntime::Static, &goal, executor.clone())
            .await;
        let dir = evidence.join(expected);
        fs::create_dir(&dir)?;
        let report = match result {
            Ok(steps) if expected == "PASS" => steps.join("\n"),
            Err(err)
                if expected == "FAIL"
                    && err.contains("exploration blocked")
                    && err.contains("click ") =>
            {
                err
            }
            actual => return Err(format!("Unexpected {expected} result: {actual:?}").into()),
        };
        if !report.contains("CEF") {
            return Err("Did not use installed CEF".into());
        }
        fs::rename(shots.join("DC01.png"), dir.join("DC01.png"))?;
        let bytes = fs::read(dir.join("DC01.png"))?;
        let trace = json!({"source":PUBLIC_SITE,"runtime":"CEF","goal":goal,"trace":report,"sha256":hex::encode(Sha256::digest(&bytes))});
        fs::write(dir.join("trace.json"), serde_json::to_vec_pretty(&trace)?)?;
        println!("{trace}");
        explore::review(&dir, &trace, expected).await?;
    }
    Ok(())
}
