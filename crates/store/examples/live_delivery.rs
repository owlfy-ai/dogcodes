//! Real-driver acceptance in a disposable, self-contained project. With no
//! arguments only probe CLI versions. --plan and --run use billed model turns.
//! Never answer a permission request on behalf of the user.
#[path = "support/installation.rs"]
mod installation;
use agent_core::{Core, workflow::WorkflowCall};
use agent_domain::{CommandId, ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{Access, Control, NodeKind, Plan, Status},
};
use agent_registry::{DiscoveryContext, ProviderManifest};
use agent_store::SqliteStore;
use driver_api::{AgentDriver, SessionResumeCapability};
use serde_json::{Value, json};
use std::{process::Command, sync::Arc, time::Duration};
type Error = Box<dyn std::error::Error>;

fn main() -> Result<(), Error> {
    if antigravity_driver::approval_bridge::run_hook_if_requested() {
        return Ok(());
    }
    tokio::runtime::Runtime::new()?.block_on(run())
}

async fn register(core: &Arc<Core>, name: &str, probe_only: bool) -> Result<(), Error> {
    let manifest = agent_registry::BUILTIN_MANIFESTS
        .iter()
        .filter_map(|m| ProviderManifest::parse_toml(m).ok())
        .find(|m| m.id.as_str() == name)
        .ok_or("manifest missing")?;
    let reports =
        agent_registry::discover_and_probe(&manifest, &DiscoveryContext::from_current_process())
            .await?;
    let report = reports
        .into_iter()
        .find(|p| {
            p.version.is_some() && matches!(p.status, agent_registry::InstallationStatus::Installed)
        })
        .ok_or_else(|| format!("{name} not installed"))?;
    let version = report.version.ok_or("version unavailable")?.to_string();
    println!("{name} {version}");
    if probe_only {
        return Ok(());
    }
    let id = installation::identity(core, name).await?;
    let path = report.executable;
    let driver: Arc<dyn AgentDriver> = match name {
        "codex" => Arc::new(codex_driver::CodexDriver::new(&path, id, version)?),
        "claude-code" => Arc::new(claude_driver::ClaudeDriver::new(
            name,
            &id,
            path,
            Some(version),
            SessionResumeCapability::Supported,
        )?),
        "antigravity" => Arc::new(
            antigravity_driver::AntigravityDriver::connect_ready(
                name,
                &id,
                path.into(),
                Some(version),
            )
            .await?,
        ),
        "kimi" => Arc::new(
            acp_driver::AcpDriver::connect_ready(
                name,
                &id,
                acp_driver::AcpLaunch {
                    executable: path.into(),
                    args: manifest.discovery.launch_args,
                },
                Some(version),
            )
            .await?,
        ),
        _ => return Err("unexpected provider".into()),
    };
    installation::register(core, driver).await
}

async fn run() -> Result<(), Error> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if !matches!(mode.as_str(), "" | "--plan" | "--run") {
        return Err("use --plan or --run".into());
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("shop");
    std::fs::create_dir(&dir)?;
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"rewards","type":"module","private":true}"#,
    )?;
    std::fs::write(
        dir.join("README.md"),
        "Offline exercise. No dependencies. Only edit api.js, ui.js and points.test.js. No network, no commits. Use Node built-in test and assert. Backend exports points(n) returning floor(n/10) for finite non-negative amounts, 0 otherwise. UI exports label(points) returning the number followed by 积分.",
    )?;
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
        vec!["commit", "-qm", "fixture"],
    ] {
        if !Command::new("git")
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
            .current_dir(&dir)
            .status()?
            .success()
        {
            return Err("git failure".into());
        }
    }
    let store = Arc::new(SqliteStore::open_in_memory()?);
    let core =
        Arc::new(Core::new(store.clone()).with_conversation_drafts(tmp.path().join("drafts")));
    for provider in ["claude-code", "antigravity", "codex", "kimi"] {
        tokio::time::timeout(
            Duration::from_mins(1),
            register(&core, provider, mode.is_empty()),
        )
        .await??;
    }
    if mode.is_empty() {
        return Ok(());
    }
    let project_id = ProjectId::new();
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            project_id: project_id.clone(),
            display_name: "钵钵虾".into(),
            path: dir.to_string_lossy().into_owned(),
            additional_directories: vec![],
            target_id: None,
        },
    )))
    .await?;
    let bot = |request: Value| {
        core.workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Bot {
                request: serde_json::from_value(request).expect("harness request"),
            },
        )
    };
    bot(json!({"action":"send","requestId":CommandId::new(),"version":0,
        "text":"帮我在钵钵虾中实现会员积分系统，Claude 负责后端，Gemini 负责前端，GPT 负责测试，Kimi 负责审查。你自行协调他们，发现问题就安排返工，直到功能开发完成、测试通过，再通知我验收。按 README.md 约定并行开发 api.js 和 ui.js，测试写入 points.test.js。请启用自主协调，为每条验收条件生成可执行测试，ui.js 是格式化函数，无浏览器页面。仅使用 Node 内置模块，无需联网、安装依赖或提交。"})).await?;
    let response = tokio::time::timeout(Duration::from_mins(3), async {
        loop {
            let page = bot(json!({"action":"inbox"})).await?;
            if page["pending"] == false {
                return Ok::<_, Error>(page["items"][0]["data"]["response"].clone());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await??;
    let plan: Plan = serde_json::from_value(response["dispatch"]["plan"].clone())
        .map_err(|_| format!("no dispatch: {}", response["error"]))?;
    let id: WorkflowId = serde_json::from_value(response["dispatch"]["id"].clone())?;
    for node in &plan.nodes {
        println!(
            "{} {} {:?} <- {:?}",
            node.id, node.executor.provider_id, node.kind, node.inputs
        );
    }
    if plan.project_id != project_id
        || plan.supervision.as_ref().is_none_or(|s| {
            s.criteria.is_empty()
                || s.delay_minutes != 0
                || s.watch_pr.is_some()
                || !s.companions.is_empty()
                || s.max_turns > 24
                || s.max_starts > 32
        })
        || !plan
            .delivery
            .as_ref()
            .is_some_and(|p| !p.candidates && p.max_reworks > 0 && p.max_reworks <= 2)
        || plan.nodes.len() != 4
        || ![
            ("claude-code", NodeKind::Implement),
            ("antigravity", NodeKind::Implement),
            ("codex", NodeKind::Test),
            ("kimi", NodeKind::Review),
        ]
        .iter()
        .all(|(provider, kind)| {
            plan.nodes.iter().any(|n| {
                n.executor.provider_id.as_str() == *provider
                    && n.kind == *kind
                    && (*kind != NodeKind::Implement || n.inputs.is_empty())
            })
        })
        || plan
            .nodes
            .iter()
            .any(|n| n.access == Access::Write && n.kind == NodeKind::Review)
    {
        return Err("assignments or budget outside fixture scope".into());
    }
    if mode == "--plan" {
        return Ok(());
    }
    core.start_workflow(&id, ActorRef::LocalUser, plan).await?;
    let limit = tokio::time::Instant::now() + Duration::from_mins(20);
    let mut last = 0;
    loop {
        core.reconcile_workflows().await?;
        let w = core.workflow(&id).await?;
        if last != w.version {
            println!(
                "v{} {:?} active={} round={} issue={:?}",
                w.version,
                w.status,
                w.occupied(),
                w.delivery.as_ref().map_or(0, |d| d.round),
                w.delivery.as_ref().and_then(|d| d.issue.as_deref())
            );
            last = w.version;
        }
        if w.status == Status::Completed {
            let d = w.delivery.ok_or("missing delivery")?;
            assert!(
                d.ready
                    && w.desk
                        .as_ref()
                        .is_some_and(|desk| desk.approved.as_ref() == Some(&d.head))
                    && d.checks
                        .iter()
                        .any(|v| v.check == agent_protocol::workflow::Check::Acceptance
                            && v.head == d.head
                            && v.exit == Some(0))
            );
            assert!(!dir.join("api.js").exists());
            for file in ["api.js", "ui.js", "points.test.js"] {
                assert!(
                    std::path::Path::new(&d.directory)
                        .join(format!("integration-{}", d.head))
                        .join(file)
                        .is_file()
                );
            }
            return Ok(());
        }
        if w.finished() {
            return Err("stopped before acceptance".into());
        }
        let mut attention = (w.status == Status::NeedsAttention
            && (w.desk.as_ref().is_none_or(|d| d.attention.is_some())
                || w.delivery.as_ref().is_some_and(|d| d.issue.is_some())
                || w.attempts.values().filter_map(|h| h.last()).any(|a| {
                    matches!(a.phase, agent_protocol::workflow::Phase::Unknown { .. })
                        || matches!(a.phase, agent_protocol::workflow::Phase::Failed { .. })
                            && a.number >= w.plan.max_attempts
                })))
            || tokio::time::Instant::now() > limit;
        for a in w
            .attempts
            .values()
            .filter_map(|h| h.last())
            .filter(|a| a.binding.is_some() && a.phase.active())
        {
            if !core.pending_approvals(&a.task_id, 1).await?.is_empty() {
                attention = true;
                eprintln!("native approval required");
            }
        }
        if attention && w.status != Status::Cancelling {
            core.control_workflow(&id, w.version, Control::Cancel)
                .await?;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
