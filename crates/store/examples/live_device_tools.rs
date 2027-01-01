//! Opt-in paid, real-model acceptance of all three device MCPs on a fresh Core.
#[path = "support/computer_agents.rs"]
mod computer_agents;
#[path = "support/device_probe.rs"]
mod device_probe;
#[path = "support/installation.rs"]
mod installation;
use agent_core::Core;
use agent_domain::{ProjectId, TaskId, WorkflowId};
use agent_protocol::{
    ActorRef,
    workflow::{Access, Device, Node, NodeKind, Phase, Plan, Status},
};
use agent_protocol::{CommandEnvelope, CoreCommand, CreateTask, RegisterProject, SubmitTurn};
use agent_store::SqliteStore;
use serde_json::json;
use std::{path::PathBuf, sync::Arc, time::Duration};

type Error = Box<dyn std::error::Error>;
fn main() -> Result<(), Error> {
    if std::env::var_os("DOGCODES_DEVICE_PROBE_CHILD").is_some()
        && agent_core::computer_use::run_proxy_if_requested()
        || device_probe::serve()?
        || agent_core::history_bridge::run_query_if_requested()
        || antigravity_driver::approval_bridge::run_hook_if_requested()
    {
        return Ok(());
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run())
}
async fn run() -> Result<(), Error> {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--discover") {
        return computer_agents::discover().await;
    }
    let provider = args.get(1).ok_or("provider required")?;
    let executable = PathBuf::from(args.get(2).ok_or("agent executable required")?);
    let driver = PathBuf::from(args.get(3).ok_or("cua-driver required")?).canonicalize()?;
    let exe = std::env::current_exe()?;
    let private = tempfile::tempdir_in(exe.parent().unwrap())?;
    let dir = private.path();
    let proxy = dir.join(exe.file_name().unwrap());
    std::fs::hard_link(&exe, &proxy)?;
    let workspace = tempfile::tempdir()?;
    let core = Arc::new(
        Core::new(Arc::new(SqliteStore::open_in_memory()?))
            .with_history_query_program(proxy.clone())
            .with_browser_program(proxy.clone())
            .with_computer_use(proxy, driver, dir.join("cua")),
    );
    let identity = installation::identity(&core, provider).await?;
    let native = computer_agents::connect(provider, &identity, executable).await?;
    installation::register(&core, native.clone()).await?;
    let project = ProjectId::new();
    let task = TaskId::new();
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            target_id: None,
            project_id: project.clone(),
            display_name: "Device MCP check".into(),
            path: workspace.path().to_string_lossy().into_owned(),
            additional_directories: vec![],
        },
    )))
    .await?;
    let model = args.get(4).cloned().or_else(|| {
        (provider == "deepseek-harness")
            .then(|| r#"["deepseek-account","deepseek-flash"]"#.to_string())
    });
    let workflow = std::env::var_os("DOGCODES_PROBE_WORKFLOW").is_some();
    let requested_model = model.clone();
    let check = async {
        if workflow {
            let permissions = native.permission_catalog(workspace.path().to_str()).await?;
            let permission_mode = permissions
                .device_analysis_mode()?
                .ok_or("no safe mode for verification")?;
            let id = WorkflowId::new();
            let plan = Plan {
                attachments: vec![],
                schedule: None,
                bot_id: None,
                full_access: false,
                project_id: project,
                project_version: 1,
                revision: 1,
                parent_task_id: None,
                target_id: None,
                supervision: None,
                delivery: None,
                goal: "Check the three local device connections".into(),
                deliverable: "probe".into(),
                upstream: vec![],
                additional_deliverables: vec![],
                max_parallel: 1,
                max_attempts: 1,
                memories: vec![],
                nodes: vec![Node {
                    pinned: false,
                    routing: None,
                    specialty: None,
                    thinking: None,
                    id: "probe".into(),
                    kind: NodeKind::Research,
                    devices: [Device::Browser, Device::Phone, Device::Computer].into(),
                    access: if permission_mode == "read-only" {
                        Access::ReadOnly
                    } else {
                        Access::Supervised
                    },
                    permission_mode,
                    executor: native.executor().clone(),
                    instruction: PROMPT.into(),
                    model,
                    after: vec![],
                    inputs: vec![],
                }],
            };
            core.start_workflow(&id, ActorRef::LocalUser, plan).await?;
            loop {
                core.reconcile_workflows().await?;
                let run = core.workflow(&id).await?;
                if run.status == Status::Completed {
                    return Ok(());
                }
                if run.status != Status::Active {
                    return Err("workflow stopped before delivering a report".into());
                }
                // A claim reserves a task ID before the task itself exists.
                if let Some(attempt) = run.current("probe")
                    && matches!(attempt.phase, Phase::Running)
                    && !core
                        .pending_approvals(&attempt.task_id, 1)
                        .await?
                        .is_empty()
                {
                    return Err("unexpected approval in device workflow".into());
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        }
        core.execute(CommandEnvelope::local(CoreCommand::CreateTask(
            CreateTask {
                task_id: task.clone(),
                project_id: project,
                title: "Device MCP check".into(),
                preferred_executor: native.executor().clone(),
            },
        )))
        .await?;

        turn(&core, &task, provider, model).await
    };
    let result = tokio::time::timeout(Duration::from_mins(3), check).await;
    let statuses = device_probe::TOOLS.map(|tool| device_probe::status(dir, tool));
    let reason = match &result {
        Err(_) => Some("timeout"),
        Ok(Err(_)) => Some("execution_failed"),
        Ok(Ok(())) if statuses != ["passed"; 3] => Some("missing_tool_success"),
        _ => None,
    };
    println!(
        "{}",
        json!({
            "provider":provider,"workflow":workflow,"model":requested_model,
            "browser":statuses[0],"computer":statuses[1],"phone":statuses[2],
            "completed":matches!(result,Ok(Ok(()))),"reason":reason
        })
    );
    if let Ok(snapshot) = core.bootstrap().await {
        for mapping in snapshot.session_maps {
            if let Some(handle) = native
                .current_session_handle(&mapping.native_session_id)
                .await
            {
                let _ = native.shutdown(handle).await;
            }
        }
    }
    result??;
    if statuses != ["passed"; 3] {
        return Err("missing successful tool calls".into());
    }
    Ok(())
}

const PROMPT: &str = "Run a read-only DogCodes MCP connectivity check. Use exactly three tools, once each, with empty arguments: dogcodes_browser browser_status, dogcodes_phone device_list, and the current dogcodes_cu server's list_apps. Actually call each even if another fails. Use tool discovery if needed. No shell, files, screenshots, other actions or subagents. The test gateway withholds private results. Reply only with the three success/failure flags.";

async fn turn(
    core: &Arc<Core>,
    task: &TaskId,
    provider: &str,
    model: Option<String>,
) -> Result<(), Error> {
    let mut cmd = CommandEnvelope::local(CoreCommand::SubmitTurn(SubmitTurn {
        review_fix: None,
        attachments: vec![],
        permission_mode: None,
        thinking: None,
        model,
        task_id: task.clone(),
        prompt: PROMPT.into(),
        executor_override: None,
    }));
    cmd.expected_stream_version = Some(core.bootstrap().await?.tasks[0].stream_version);
    core.execute(cmd).await?;
    let mut last = 0;
    let mut computer = String::new();
    loop {
        for event in core.sync_events(last, 1000).await? {
            last = event.sequence;
            match event.event_type.as_str() {
                "computer_use.namespace_bound" => {
                    computer = event.payload["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                }
                "turn.completed" => return Ok(()),
                "turn.failed" | "turn.interrupted" => {
                    return Err(format!("turn failed: {}", event.payload["failureKind"]).into());
                }
                _ => (),
            }
        }
        for approval in core.pending_approvals(task, 20).await? {
            let details = serde_json::from_str::<serde_json::Value>(&approval.command_summary)?;
            let allow = details["detailsTruncated"] == false
                && ["dogcodes_browser", computer.as_str(), "dogcodes_phone"]
                    .into_iter()
                    .zip(device_probe::TOOLS)
                    .any(|(server, tool)| {
                        agent_core::workflow::matches_device_tool(
                            provider,
                            server,
                            &[tool],
                            &approval.tool_name,
                            &details["input"].to_string(),
                        )
                    });
            let role = if allow { "approve_once" } else { "reject" };
            let choice = approval
                .options
                .iter()
                .find(|o| o.semantic_role == role)
                .ok_or("missing scoped approval")?;
            let mut response = CommandEnvelope::local(CoreCommand::RespondToApproval(
                agent_protocol::RespondToApproval {
                    task_id: task.clone(),
                    turn_id: approval.turn_id,
                    approval_id: approval.approval_id,
                    requested_at_sequence: approval.requested_at_sequence,
                    option_id: choice.option_id.clone(),
                    answer: None,
                },
            ));
            response.expected_stream_version =
                Some(core.bootstrap().await?.tasks[0].stream_version);
            core.execute(response).await?;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}
