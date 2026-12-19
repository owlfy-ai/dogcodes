//! Native Codex + Claude fixtures for public, isolated project tests.
#[path = "installation.rs"]
mod installation;
use agent_core::Core;
use agent_domain::ExecutorRef;
use agent_registry::{DiscoveryContext, ProviderManifest};
use driver_api::{AgentDriver, SessionResumeCapability};
use std::{path::Path, process::Command, sync::Arc};
type Error = Box<dyn std::error::Error>;
pub fn git(dir: &Path, args: &[&str]) -> Result<String, Error> {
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

pub async fn register(core: &Arc<Core>, name: &str) -> Result<ExecutorRef, Error> {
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
