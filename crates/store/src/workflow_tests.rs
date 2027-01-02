use crate::{
    SqliteStore,
    fixture_installations::{executor, register},
};
use agent_core::Core;
use agent_domain::{ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand, RegisterProject,
    workflow::{Access, Control, Node, NodeKind, Phase, Plan, Status, Workflow},
};
use driver_api::FakeDriver;
use std::sync::Arc;

async fn setup(store: &Arc<SqliteStore>) -> (Arc<Core>, Arc<FakeDriver>, Plan) {
    let core = Arc::new(Core::new(store.clone()));
    let driver = Arc::new(FakeDriver::with_executor(executor("fake")));
    register(&core, store.as_ref(), driver.clone()).await;
    let plan = test_plan(&core, "/tmp/workflow-fixture").await;
    (core, driver, plan)
}
async fn test_plan(core: &Arc<Core>, path: &str) -> Plan {
    let project_id = ProjectId::new();
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            target_id: None,
            additional_directories: vec![],
            project_id: project_id.clone(),
            display_name: "钵钵虾".into(),
            path: path.into(),
        },
    )))
    .await
    .unwrap();
    let nodes = ["a", "b", "c", "judge"].map(|id| Node {
        pinned: false,
        routing: None,
        specialty: None,
        thinking: None,
        devices: std::collections::BTreeSet::new(),
        id: id.into(),
        kind: if id == "judge" {
            NodeKind::Evaluate
        } else {
            NodeKind::Propose
        },
        instruction: format!("内容-{id}"),
        executor: executor("fake"),
        model: None,
        permission_mode: "read-only".into(),
        access: Access::ReadOnly,
        after: vec![],
        inputs: if id == "judge" {
            vec!["a".into(), "b".into(), "c".into()]
        } else {
            vec![]
        },
    });
    Plan {
        attachments: vec![],
        schedule: None,
        bot_id: None,
        full_access: false,
        supervision: None,
        memories: vec![],
        revision: 1,
        project_id,
        project_version: 1,
        target_id: None,
        parent_task_id: None,
        goal: "订单统计".into(),
        deliverable: "judge".into(),
        delivery: None,
        upstream: vec![],
        additional_deliverables: vec![],
        max_parallel: 3,
        max_attempts: 2,
        nodes: nodes.to_vec(),
    }
}

async fn finish(core: &Arc<Core>, id: &WorkflowId) -> Workflow {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            core.reconcile_workflows().await.unwrap();
            let w = core.workflow(id).await.unwrap();
            if w.finished() || (w.status == Status::NeedsAttention && w.occupied() == 0) {
                return w;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn workflow_offline_schedule_reopens_and_claims_once() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("clock.sqlite");
    let id = WorkflowId::new();
    {
        let store = Arc::new(SqliteStore::open(&db).unwrap());
        let (core, _, mut p) = setup(&store).await;
        p.nodes.truncate(1);
        p.deliverable = "a".into();
        let first = chrono::Utc::now() - chrono::Duration::hours(49);
        p.schedule = Some(agent_protocol::workflow::Schedule {
            first_at: first.to_rfc3339(),
            every_minutes: 1440,
            count: 2,
        });
        core.start_workflow(&id, ActorRef::LocalUser, p)
            .await
            .unwrap();
    }
    let store = Arc::new(SqliteStore::open(&db).unwrap());
    store.rebuild_projections().unwrap();
    let core = Arc::new(Core::new(store.clone()));
    let driver = Arc::new(FakeDriver::with_executor(executor("fake")));
    core.register_driver(driver.clone()).await;
    let (a, b) = tokio::join!(core.reconcile_workflows(), core.reconcile_workflows());
    a.unwrap();
    b.unwrap();
    let w = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            core.reconcile_workflows().await.unwrap();
            let w = core.workflow(&id).await.unwrap();
            let clock = w.clock.as_ref().unwrap();
            if clock.runs == 1 && clock.next_at.is_some() {
                break w;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(w.status, Status::Active);
    store.rebuild_projections().unwrap();
    core.reconcile_workflows().await.unwrap();
    assert_eq!(core.workflow(&id).await.unwrap(), w);
    assert_eq!(driver.received_requests().await.len(), 1);
    core.control_workflow(&id, w.version, Control::Cancel)
        .await
        .unwrap();
}

#[tokio::test]
async fn workflow_three_reports_one_judge_and_projection_rebuild() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, plan) = setup(&store).await;
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    let (a, b) = tokio::join!(core.reconcile_workflows(), core.reconcile_workflows());
    a.unwrap();
    b.unwrap();
    let w = finish(&core, &id).await;
    assert_eq!(w.status, Status::Completed, "{w:?}");
    assert_eq!(w.attempts.len(), 4);
    assert_eq!(driver.received_requests().await.len(), 4);
    let snapshot = core.bootstrap().await.unwrap();
    assert_eq!(snapshot.tasks.len(), 4);
    assert!(snapshot.tasks.iter().all(|task| task.workflow_child));
    assert_eq!(snapshot.projects[0].task_count, 0);
    assert!(core.search_conversations("内容-a").await.unwrap().is_empty());
    let report = core.workflow_report(&id, "judge", 1).await.unwrap();
    for node in ["a", "b", "c"] {
        assert_eq!(report.matches(&format!("内容-{node}")).count(), 1);
    }
    assert!(core.workflows(true).await.unwrap().is_empty());
    let page = core
        .workflow_call(ActorRef::LocalUser, WorkflowCall::Changes { after: 0 })
        .await
        .unwrap();
    assert_eq!(page["rows"][0]["id"], id.as_str());
    let next = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Changes {
                after: page["cursor"].as_u64().unwrap(),
            },
        )
        .await
        .unwrap();
    assert_eq!(next["rows"], serde_json::json!([]));
    store.rebuild_projections().unwrap();
    assert_eq!(core.workflow(&id).await.unwrap(), w);
    assert_eq!(core.workflow_report(&id, "judge", 1).await.unwrap(), report);
    assert_eq!(core.reconcile_workflows().await.unwrap(), 0);
    assert_eq!(driver.received_requests().await.len(), 4);
}

#[tokio::test]
async fn workflow_recovers_lost_submit_receipt_and_early_terminal_without_replaying() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.sqlite");
    let id = WorkflowId::new();
    let driver = {
        let store = Arc::new(SqliteStore::open(&path).unwrap());
        let (core, driver, plan) = setup(&store).await;
        core.start_workflow(&id, ActorRef::LocalUser, plan)
            .await
            .unwrap();
        core.reconcile_workflows().await.unwrap();
        core.reconcile_workflows().await.unwrap();
        store.connection.lock().unwrap().execute_batch("CREATE TEMP TRIGGER lose_binding BEFORE INSERT ON events WHEN NEW.event_type='workflow.bound' BEGIN SELECT RAISE(ABORT,'simulated crash before bind'); END;").unwrap();
        assert!(core.reconcile_workflows().await.is_err());
        assert!(matches!(
            core.workflow(&id)
                .await
                .unwrap()
                .current("a")
                .unwrap()
                .phase,
            Phase::Created { .. }
        ));
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !core.bootstrap().await.unwrap().active_runs.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(driver.received_requests().await.len(), 1);
        driver
    };
    let store = Arc::new(SqliteStore::open(&path).unwrap());
    let core = Arc::new(Core::new(store.clone()));
    core.recover_interrupted_turns().await.unwrap();
    register(&core, store.as_ref(), driver.clone()).await;
    let w = finish(&core, &id).await;
    assert_eq!(w.status, Status::Completed, "{w:?}");
    assert_eq!(driver.received_requests().await.len(), 4);
    assert_eq!(w.current("a").unwrap().number, 1);
}

#[tokio::test]
async fn workflow_cancel_before_submit_and_stale_control() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, plan) = setup(&store).await;
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    core.reconcile_workflows().await.unwrap();
    core.reconcile_workflows().await.unwrap();
    let w = core.workflow(&id).await.unwrap();
    let paused = core
        .control_workflow(&id, w.version, Control::Pause)
        .await
        .unwrap();
    assert!(
        core.control_workflow(&id, w.version, Control::Resume)
            .await
            .is_err()
    );
    assert_eq!(core.reconcile_workflows().await.unwrap(), 0);
    core.control_workflow(&id, paused.version, Control::Cancel)
        .await
        .unwrap();
    let done = finish(&core, &id).await;
    assert_eq!(done.status, Status::Cancelled);
    assert!(driver.received_requests().await.is_empty());
    assert_eq!(done.occupied(), 0);
    store.rebuild_projections().unwrap();
    assert_eq!(core.workflow(&id).await.unwrap(), done);
}

#[tokio::test]
async fn workflow_host_drives_ready_nodes_without_frontend_polling() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, plan) = setup(&store).await;
    let host = tokio::spawn(Core::run_workflows(Arc::downgrade(&core)));
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let w = core.workflow(&id).await.unwrap();
            if w.finished() {
                assert_eq!(w.status, Status::Completed);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(driver.received_requests().await.len(), 4);
    drop(core);
    tokio::time::timeout(std::time::Duration::from_secs(3), host)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn workflow_retry_only_reruns_failed_branch() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, plan) = setup(&store).await;
    let id = WorkflowId::new();
    driver.fail_next_prompt();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    // A very fast failure can arrive before the other proposals are claimed.
    for _ in 0..32 {
        core.reconcile_workflows().await.unwrap();
        tokio::task::yield_now().await;
    }
    let w = finish(&core, &id).await;
    let failed = w
        .attempts
        .iter()
        .find(|(_, history)| matches!(history.last().unwrap().phase, Phase::Failed { .. }))
        .unwrap()
        .0;
    assert_eq!(w.status, Status::NeedsAttention);
    assert!(!w.attempts.contains_key("judge"));
    core.control_workflow(
        &id,
        w.version,
        Control::Retry {
            node_id: failed.clone(),
        },
    )
    .await
    .unwrap();
    let done = finish(&core, &id).await;
    assert_eq!(done.status, Status::Completed);
    assert_eq!(done.attempts[failed].len(), 2);
    assert_eq!(done.attempts.values().map(Vec::len).sum::<usize>(), 5);
    let inputs = &done.current("judge").unwrap().inputs;
    assert_eq!(
        inputs
            .iter()
            .find(|i| &i.node_id == failed)
            .unwrap()
            .attempt,
        2
    );
    store.rebuild_projections().unwrap();
    assert_eq!(core.workflow(&id).await.unwrap(), done);
}

use agent_core::workflow::WorkflowCall;
use agent_domain::{DeviceId, MemoryId};
use agent_protocol::workflow::{MemoryKind, MemoryRef};

#[tokio::test]
async fn workflow_scoped_memory_versions_cannot_be_replayed_across_projects() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, mut plan) = setup(&store).await;
    let project = plan.project_id.clone();
    let other = ProjectId::new();
    let global = MemoryId::new();
    let local = MemoryId::new();
    let alias = MemoryId::new();
    for (id, scope, kind, text) in [
        (alias, Some(project.clone()), MemoryKind::Alias, "虾店"),
        (global.clone(), None, MemoryKind::Note, "中文回复"),
        (
            local.clone(),
            Some(project.clone()),
            MemoryKind::Note,
            "按支付时间统计",
        ),
    ] {
        let save = WorkflowCall::SaveMemory {
            id,
            project_id: scope,
            kind,
            text: text.into(),
            version: 0,
        };
        core.workflow_call(ActorRef::LocalUser, save).await.unwrap();
    }
    let phone = ActorRef::PairedDevice(DeviceId::new());
    let preview=core.workflow_call(phone.clone(),WorkflowCall::Preview{
        text:"在虾店项目中新增一个订单统计功能，让 Claude、GPT、Gemini 各自出一个方案，然后让 Claude 综合评选。".into(),
        project_id:Some(other.clone()),
    }).await.unwrap();
    assert_eq!(preview["project"]["ids"][0], project.as_str());
    assert_eq!(preview["intent"]["nodes"].as_array().unwrap().len(), 4);
    let hidden = core
        .workflow_call(
            phone.clone(),
            WorkflowCall::Memories {
                project_id: Some(other.clone()),
            },
        )
        .await
        .unwrap();
    assert_eq!(hidden.as_array().unwrap().len(), 1);
    assert_eq!(hidden[0]["id"], global.as_str());
    let stale = WorkflowCall::SaveMemory {
        id: local.clone(),
        project_id: Some(project.clone()),
        kind: MemoryKind::Note,
        text: "替换".into(),
        version: 0,
    };
    assert!(core.workflow_call(phone.clone(), stale).await.is_err());
    let cross = WorkflowCall::DeleteMemory {
        id: local.clone(),
        project_id: None,
        kind: MemoryKind::Note,
        version: 1,
    };
    assert!(core.workflow_call(phone.clone(), cross).await.is_err());
    plan.memories = vec![MemoryRef {
        id: local.clone(),
        version: 1,
    }];
    let id = WorkflowId::new();
    core.start_workflow(&id, phone.clone(), plan.clone())
        .await
        .unwrap();
    let done = finish(&core, &id).await;
    assert_eq!(done.status, Status::Completed);
    for request in driver.received_requests().await {
        assert!(request.prompt.contains("按支付时间统计"));
        assert!(!request.prompt.contains("中文回复"));
    }
    let delete = WorkflowCall::DeleteMemory {
        id: local,
        project_id: Some(project.clone()),
        kind: MemoryKind::Note,
        version: 1,
    };
    core.workflow_call(phone.clone(), delete).await.unwrap();
    store.rebuild_projections().unwrap();
    assert!(
        core.start_workflow(&WorkflowId::new(), phone.clone(), plan)
            .await
            .is_err()
    );
    let notes = core
        .workflow_call(
            phone,
            WorkflowCall::Memories {
                project_id: Some(project),
            },
        )
        .await
        .unwrap();
    assert_eq!(notes.as_array().unwrap().len(), 2);
    assert!(!notes.to_string().contains("按支付时间统计"));
}

#[tokio::test]
async fn workflow_corrupt_required_report_never_reaches_the_judge() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, plan) = setup(&store).await;
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            core.reconcile_workflows().await.unwrap();
            let w = core.workflow(&id).await.unwrap();
            if w.current("judge").is_some() {
                assert!(matches!(w.current("judge").unwrap().phase, Phase::Claimed));
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    store.connection.lock().unwrap().execute("UPDATE artifact_blobs SET content=zeroblob(byte_length) WHERE payload_sha256 IN (SELECT payload_sha256 FROM artifacts WHERE media_type=?1)",[agent_core::workflow::REPORT_TYPE]).unwrap();
    let w = finish(&core, &id).await;
    assert_eq!(w.status, Status::NeedsAttention);
    assert_eq!(driver.received_requests().await.len(), 3);
    assert!(core.workflow_report(&id, "a", 1).await.is_err());
}

#[tokio::test]
async fn workflow_instruction_waits_for_prompt_acceptance() {
    use agent_protocol::workflow::MailStatus;

    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, mut plan) = setup(&store).await;
    plan.nodes.truncate(1);
    plan.deliverable = "a".into();
    let gate = Arc::new(tokio::sync::Barrier::new(2));
    driver.wait_for_peers(gate.clone()).await;
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            core.reconcile_workflows().await.unwrap();
            let w = core.workflow(&id).await.unwrap();
            if !driver.received_requests().await.is_empty()
                && w.current("a").is_some_and(|a| a.binding.is_some())
            {
                let task = core.bootstrap().await.unwrap().tasks.remove(0);
                let run = task.active_primary_run.unwrap();
                assert_eq!(run.state, agent_domain::RunState::Running);
                assert!(!run.supports_steering);
                bot(
                    &core,
                    serde_json::json!({
                        "action":"instruct","id":id,"version":w.version,"nodeId":"a",
                        "text":"Also check empty input","requestId":agent_domain::CommandId::new()
                    }),
                )
                .await
                .unwrap();
                core.reconcile_workflows().await.unwrap();
                let pending = core.workflow(&id).await.unwrap();
                assert_eq!(pending.messages[0].status, MailStatus::Queued);
                gate.wait().await;
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(finish(&core, &id).await.status, Status::Completed);
}

#[tokio::test]
async fn workflow_parallel_installations_reach_barrier_before_fan_in() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, mut plan) = setup(&store).await;
    let gate = Arc::new(tokio::sync::Barrier::new(4));
    let mut drivers = vec![];
    for (node, provider) in plan
        .nodes
        .iter_mut()
        .zip(["claude-code", "codex", "antigravity"])
    {
        node.executor = executor(provider);
        let driver = Arc::new(FakeDriver::with_executor(node.executor.clone()));
        driver.wait_for_peers(gate.clone()).await;
        register(&core, store.as_ref(), driver.clone()).await;
        drivers.push(driver);
    }
    plan.nodes[3].executor = executor("claude-code");
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    let worker = tokio::spawn(Core::run_workflows(Arc::downgrade(&core)));
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let mut count = 0;
            for driver in &drivers {
                count += driver.received_requests().await.len();
            }
            if count == 3 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let running = core.workflow(&id).await.unwrap();
        assert_eq!(running.occupied(), 3);
        assert!(running.current("judge").is_none());
        gate.wait().await;
        while !core.workflow(&id).await.unwrap().finished() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    let done = core.workflow(&id).await.unwrap();
    assert_eq!(done.status, Status::Completed);
    assert_eq!(drivers[0].received_requests().await.len(), 2);
    assert_eq!(done.current("judge").unwrap().inputs.len(), 3);
}

#[tokio::test]
async fn workflow_research_plan_edit_review_keeps_the_plan_for_review() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, mut plan) = setup(&store).await;
    let intent = agent_core::workflow::intent::parse_intent(
        "Claude 和 Gemini 一起调研，结果汇总给 Claude 写方案，然后 Gemini 修改代码，GPT 审查结果",
    )
    .unwrap();
    let template = plan.nodes[0].clone();
    plan.nodes = intent
        .nodes
        .into_iter()
        .map(|step| {
            let mut node = template.clone();
            node.id = step.id;
            node.kind = step.kind;
            node.inputs = step.inputs;
            node.instruction = step.instruction;
            if node.kind == NodeKind::Implement {
                node.access = Access::Write;
                node.permission_mode = "default".into();
            }
            node
        })
        .collect();
    plan.deliverable = plan.nodes.last().unwrap().id.clone();
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    let w = finish(&core, &id).await;
    assert_eq!(w.status, Status::Completed, "{w:?}");
    assert_eq!(driver.received_requests().await.len(), 5);
    let review = w.current(&plan.deliverable).unwrap();
    assert_eq!(review.inputs.len(), 2);
    for node in &plan.nodes[2..4] {
        assert!(review.inputs.iter().any(|i| i.node_id == node.id));
    }
}

fn mcp_program() -> std::path::PathBuf {
    std::env::var_os("DOGCODES_TEST_MCP_BIN")
        .map(Into::into)
        .unwrap_or_else(|| std::env::current_exe().unwrap())
}

// Synthetic drivers speak directly to the same loopback server as the stdio bridge.
async fn peer_call(
    h: &driver_api::SessionHandle,
    name: &str,
    args: serde_json::Value,
) -> serde_json::Value {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let argv: Vec<String> = serde_json::from_str(&h.native_session_id).unwrap();
    let call = serde_json::json!({"token":argv[2],"query":{"id":1,"method":"tools/call","params":{"name":name,"arguments":args}}});
    // Run independently so that accepting the socket cannot suspend its writer.
    tokio::spawn(async move {
        let mut stream = tokio::net::TcpStream::connect(&argv[1]).await.unwrap();
        stream
            .write_all(format!("{call}\n").as_bytes())
            .await
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        serde_json::from_slice::<serde_json::Value>(&buf).unwrap()["result"]["result"].clone()
    })
    .await
    .unwrap()
}

async fn fixture_turn(h: &driver_api::SessionHandle, fixture: String) -> String {
    if !h.native_session_id.starts_with('[') {
        return fixture;
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&fixture) else {
        return fixture;
    };
    if let Some(s) = v["answer"].as_str() {
        return s.to_owned();
    }
    let result = if let Some(name) = v["tool"].as_str() {
        peer_call(
            h,
            if name == "dispatch" {
                "submit_plan"
            } else {
                name
            },
            v["arguments"].clone(),
        )
        .await
    } else {
        peer_call(h, "coordinate", v).await
    };
    if result["isError"] == true {
        eprintln!("MCP rejected fixture {result}");
    }
    String::new()
}

async fn register_live_claude(
    core: &Arc<Core>,
    store: &Arc<SqliteStore>,
) -> agent_domain::ExecutorRef {
    let executor = executor("claude-code");
    let path = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("claude"))
        .find(|path| path.is_file())
        .unwrap();
    let driver = claude_driver::ClaudeDriver::new(
        "claude-code",
        executor.installation_id.as_ref().unwrap(),
        path,
        None,
        driver_api::SessionResumeCapability::Unknown,
    )
    .unwrap();
    register(core, store.as_ref(), Arc::new(driver)).await;
    executor
}

#[tokio::test]
#[ignore = "uses two real Claude Code turns in a fresh temporary directory"]
async fn workflow_live_claude_hands_off_a_native_report() {
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    let ex = register_live_claude(&core, &store).await;
    let mut plan = test_plan(&core, directory.path().to_str().unwrap()).await;
    plan.nodes.retain(|n| n.id == "a" || n.id == "judge");
    plan.goal = "测试消息交接。禁止调用任何工具或读写文件。每次仅回复一行。".into();
    for node in &mut plan.nodes {
        node.executor = ex.clone();
        node.access = Access::Supervised;
        node.permission_mode = "default".into();
    }
    plan.nodes[0].instruction = "建议选择策略 APRICOT-17。请在报告里写出这个策略代号。".into();
    plan.nodes[1].inputs = vec!["a".into()];
    plan.nodes[1].instruction = "请在结果里列出上游推荐的策略代号。".into();
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    let worker = tokio::spawn(Core::run_workflows(Arc::downgrade(&core)));
    tokio::time::timeout(std::time::Duration::from_mins(2), async {
        loop {
            let state = core.workflow(&id).await.unwrap();
            assert_ne!(state.status, Status::NeedsAttention, "{:?}", state.attempts);
            if state.finished() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    for node in ["a", "judge"] {
        let report = core.workflow_report(&id, node, 1).await.unwrap();
        assert!(report.contains("APRICOT-17"));
    }
    assert_eq!(core.bootstrap().await.unwrap().tasks.len(), 2);
}

async fn bot(
    core: &Arc<Core>,
    request: serde_json::Value,
) -> Result<serde_json::Value, agent_core::CoreError> {
    core.workflow_call(
        ActorRef::LocalUser,
        WorkflowCall::Bot {
            request: serde_json::from_value(request).unwrap(),
        },
    )
    .await
}
async fn wait_bot(core: &Arc<Core>) -> serde_json::Value {
    wait_bot_for(core, 110).await
}
/// The latest reply. A plan the Bot starts is followed by its own event.
fn bot_reply(inbox: &serde_json::Value) -> &serde_json::Value {
    inbox["items"]
        .as_array()
        .and_then(|items| items.iter().find(|e| e["event"] == "bot.reply"))
        .map_or(&serde_json::Value::Null, |e| &e["data"]["response"])
}
/// Make the Bot propose work for confirmation instead of starting it.
/// Returns the profile version later messages must name.
async fn collaborate(core: &Arc<Core>) -> u64 {
    let mut settings = bot(core, serde_json::json!({"action":"profile"}))
        .await
        .unwrap();
    settings["profile"]["autonomy"] = serde_json::json!("collaborate");
    bot(
        core,
        serde_json::json!({"action":"save","profile":settings["profile"],"version":settings["version"]}),
    )
    .await
    .unwrap()["version"]
        .as_u64()
        .unwrap()
}

async fn wait_bot_for(core: &Arc<Core>, seconds: u64) -> serde_json::Value {
    tokio::time::timeout(std::time::Duration::from_secs(seconds), async {
        loop {
            let inbox = bot(core, serde_json::json!({"action":"inbox"}))
                .await
                .unwrap();
            if inbox["pending"] == false {
                return inbox;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn workflow_paired_monitor_races_desktop_and_reconnects() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, plan) = setup(&store).await;
    let id = WorkflowId::new();
    let phone = ActorRef::PairedDevice(agent_domain::DeviceId::new());
    let w = core
        .start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    let feed = |after| core.workflow_call(phone.clone(), WorkflowCall::Monitor { after });
    let first = feed(0).await.unwrap();
    assert_eq!(first["rows"][0]["version"], w.version);
    assert!(!first.to_string().contains("installationId"));
    let pause = || WorkflowCall::Control {
        id: id.clone(),
        version: w.version,
        control: Control::Pause,
    };
    let (a, b) = tokio::join!(
        core.workflow_call(phone.clone(), pause()),
        core.workflow_call(ActorRef::LocalUser, pause())
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let page = feed(first["cursor"].as_u64().unwrap()).await.unwrap();
    assert_eq!(page["rows"][0]["status"], "paused");
    assert!(
        feed(page["cursor"].as_u64().unwrap()).await.unwrap()["rows"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        core.workflow_call(
            phone.clone(),
            WorkflowCall::Control {
                id: id.clone(),
                version: w.version,
                control: Control::Resume
            }
        )
        .await
        .is_err()
    );
    assert!(
        core.workflow_call(
            phone.clone(),
            WorkflowCall::AdoptGroup {
                id: id.clone(),
                version: w.version + 1,
                head: String::new()
            }
        )
        .await
        .is_err()
    );
    assert_eq!(
        core.workflow_call(
            phone,
            WorkflowCall::Control {
                id,
                version: w.version + 1,
                control: Control::Resume
            }
        )
        .await
        .unwrap()["status"],
        "active"
    );
}

#[tokio::test]
async fn scoped_bot_isolates_profiles_history_tasks_and_memory_writes() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.db");
    let store = Arc::new(SqliteStore::open(&path).unwrap());
    let (core, _, mut plan) = setup(&store).await;
    let id = "bb42a522-c37f-46ec-a061-d4ad4352cd23";
    let scoped = |call| WorkflowCall::AsBot {
        bot_id: id.into(),
        call: Box::new(call),
    };
    let local = ActorRef::LocalUser;
    let profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    let mut other = profile.clone();
    other["name"] = json!("Planner");
    other["avatar"] = json!(16);
    let invalid_portrait = serde_json::from_value(
        json!({"type":"bot","request":{"action":"save","profile":other,"version":0}}),
    )
    .unwrap();
    assert!(
        core.workflow_call(local.clone(), scoped(invalid_portrait))
            .await
            .is_err()
    );
    other["avatar"] = json!(15);
    other["fullAccess"] = json!(true);
    let save = serde_json::from_value(
        json!({"type":"bot","request":{"action":"save","profile":other,"version":0}}),
    )
    .unwrap();
    core.workflow_call(local.clone(), scoped(save))
        .await
        .unwrap();
    assert_eq!(
        bot(&core, json!({"action":"profile"})).await.unwrap()["profile"],
        profile
    );
    let send = json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":"记住全局：使用暗色模式"});
    core.workflow_call(
        local.clone(),
        scoped(serde_json::from_value(json!({"type":"bot","request":send})).unwrap()),
    )
    .await
    .unwrap();
    let inbox = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let data = core
                .workflow_call(
                    local.clone(),
                    scoped(
                        serde_json::from_value(json!({"type":"bot","request":{"action":"inbox"}}))
                            .unwrap(),
                    ),
                )
                .await
                .unwrap();
            if data["pending"] == false {
                break data;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(inbox["items"].as_array().unwrap().len(), 2);
    assert_eq!(wait_bot(&core).await["items"], json!([]));
    let list = || WorkflowCall::Memories { project_id: None };
    assert_eq!(
        core.workflow_call(local.clone(), list()).await.unwrap(),
        json!([])
    );
    let notes = core
        .workflow_call(local.clone(), scoped(list()))
        .await
        .unwrap();
    assert_eq!(notes[0]["meta"]["botId"], id);
    let delete = || {
        serde_json::from_value(
            json!({"type":"delete_memory","id":notes[0]["id"],"kind":"note","version":1}),
        )
        .unwrap()
    };
    assert!(core.workflow_call(local.clone(), delete()).await.is_err());
    plan.bot_id = Some(id.to_owned());
    let wid = WorkflowId::new();
    core.workflow_call(
        local.clone(),
        scoped(WorkflowCall::Start {
            id: wid.clone(),
            plan,
        }),
    )
    .await
    .unwrap();
    assert!(
        core.workflow_call(local.clone(), WorkflowCall::Get { id: wid.clone() })
            .await
            .is_err()
    );
    assert_eq!(
        core.workflow_call(local.clone(), WorkflowCall::Changes { after: 0 })
            .await
            .unwrap()["rows"],
        json!([])
    );
    let reopened = Arc::new(Core::new(Arc::new(SqliteStore::open(&path).unwrap())));
    assert_eq!(
        reopened
            .workflow_call(local.clone(), WorkflowCall::Bots {})
            .await
            .unwrap()[1],
        json!({"name":"Planner","id":id,"avatar":15})
    );
    assert_eq!(
        reopened
            .workflow_call(local.clone(), scoped(list()))
            .await
            .unwrap(),
        notes
    );
    reopened
        .workflow_call(local.clone(), scoped(delete()))
        .await
        .unwrap();
    assert_eq!(
        reopened.workflow_call(local, scoped(list())).await.unwrap(),
        json!([])
    );
}

#[tokio::test]
async fn bot_profile_memory_and_conversation_survive_reopen_without_duplicate_send() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bot.db");
    let store = Arc::new(SqliteStore::open(&path).unwrap());
    let (core, _, plan) = setup(&store).await;
    let mut profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    profile["name"] = json!("Milo");
    profile["persona"] = json!("耐心");
    let saved = bot(
        &core,
        json!({"action":"save","profile":profile,"version":0}),
    )
    .await
    .unwrap();
    assert_eq!(saved["version"], 1);
    profile["name"] = json!("stale");
    assert!(
        bot(
            &core,
            json!({"action":"save","profile":profile,"version":0})
        )
        .await
        .is_err()
    );
    let mut payload = json!({"action":"send","version":1,"requestId":agent_domain::CommandId::new(),"projectId":plan.project_id,"text":"记住：本项目使用 SQLite"});
    bot(&core, payload.clone()).await.unwrap();
    let inbox = wait_bot(&core).await;
    assert_eq!(
        inbox["items"][0]["data"]["response"]["saved"]["projectId"],
        plan.project_id.as_str()
    );
    bot(&core, payload.clone()).await.unwrap();
    let receipt = json!({"action":"mention_result","requestId":payload["requestId"]});
    let exchange = bot(&core, receipt.clone()).await.unwrap();
    assert_eq!(exchange["pending"], false);
    assert_eq!(exchange["question"], payload["text"]);
    assert_eq!(exchange["response"]["action"], true);
    assert!(exchange["response"].get("saved").is_none());
    assert!(
        bot(
            &core,
            json!({"action":"mention_result","requestId":agent_domain::CommandId::new()})
        )
        .await
        .is_err()
    );
    assert!(
        core.workflow_call(
            ActorRef::PairedDevice(agent_domain::DeviceId::new()),
            serde_json::from_value(json!({"type":"bot","request":receipt})).unwrap()
        )
        .await
        .is_err()
    );
    payload["text"] = json!("unrelated");
    assert!(bot(&core, payload).await.is_err());
    let global = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Memories { project_id: None },
        )
        .await
        .unwrap();
    assert_eq!(global, json!([]));
    assert!(
        core.workflow_call(
            ActorRef::PairedDevice(agent_domain::DeviceId::new()),
            serde_json::from_value(json!({"type":"bot","request":{"action":"inbox"}})).unwrap()
        )
        .await
        .is_err()
    );
    store.rebuild_projections().unwrap();
    drop(core);
    drop(store);
    let reopened = Arc::new(Core::new(Arc::new(SqliteStore::open(&path).unwrap())));
    assert_eq!(
        bot(&reopened, json!({"action":"profile"})).await.unwrap(),
        saved
    );
    assert_eq!(bot(&reopened, receipt).await.unwrap(), exchange);
    assert_eq!(
        wait_bot(&reopened).await["items"].as_array().unwrap().len(),
        2
    );
    let notes = reopened
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Memories {
                project_id: Some(plan.project_id),
            },
        )
        .await
        .unwrap();
    assert_eq!(notes.as_array().unwrap().len(), 1);
    assert_eq!(notes[0]["text"], "本项目使用 SQLite");
}

#[tokio::test]
async fn bot_instructions_bind_the_seen_workflow_and_results_replay_once() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, plan) = setup(&store).await;
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    core.reconcile_workflows().await.unwrap();
    let w = core.workflow(&id).await.unwrap();
    let change = |node: &str| json!({"action":"instruct","id":id,"version":w.version,"nodeId":node,"text":"核对退款口径","requestId":agent_domain::CommandId::new()});
    assert!(bot(&core, change("a")).await.is_err());
    bot(&core, change("judge")).await.unwrap();
    assert!(bot(&core, change("judge")).await.is_err());
    let complete = finish(&core, &id).await;
    assert_eq!(complete.status, Status::Completed);
    let requests = driver.received_requests().await;
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.prompt.contains("核对退款口径"))
            .count(),
        1
    );
    let inbox = wait_bot(&core).await;
    let rows = inbox["items"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .filter(|e| e["event"] == "workflow.settled")
            .count(),
        4
    );
    assert_eq!(rows[0]["data"]["node"], "judge");
    assert!(
        rows[0]["data"]["excerpt"]
            .as_str()
            .unwrap()
            .contains("核对退款口径")
    );
    let delta = bot(&core, json!({"action":"inbox","after":inbox["cursor"]}))
        .await
        .unwrap();
    assert_eq!(delta["items"], json!([]));
    store.rebuild_projections().unwrap();
    assert_eq!(inbox, wait_bot(&core).await);
}

#[tokio::test]
#[ignore = "uses real Claude Code for two isolated bot turns"]
async fn bot_live_context_system_prompt_and_recall() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    let ex = register_live_claude(&core, &store).await;
    let profile = json!({"name":"Milo","persona":"concise","systemPrompt":"Start each reply with PEAR-42.","learn":true,"recall":true,"model":null,"executor":ex});
    bot(
        &core,
        json!({"action":"save","version":0,"profile":profile}),
    )
    .await
    .unwrap();
    for text in [
        "记住：全局：我的颜色代号是 JADE-86",
        "请按系统要求开头，之后只回复代号 ORANGE-13",
        "请按系统要求开头，然后列出上次回复中的代号和我记忆中的颜色代号。",
    ] {
        bot(&core,json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":text})).await.unwrap();
        let inbox = wait_bot(&core).await;
        let response = &inbox["items"][0]["data"]["response"];
        assert!(response["error"].is_null(), "{response}");
    }
    let inbox = wait_bot(&core).await;
    let reply = inbox["items"][0]["data"]["response"]["text"]
        .as_str()
        .unwrap();
    for word in ["PEAR-42", "ORANGE-13", "JADE-86"] {
        assert!(reply.contains(word), "{reply}");
    }
    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
}

#[tokio::test]
async fn bot_chat_boundaries_survive_resume_and_reject_invalid_threads() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, _) = setup(&store).await;
    let reset = || json!({"action":"reset","requestId":agent_domain::CommandId::new()});
    let resume = |thread: u64| json!({"action":"resume_chat","requestId":agent_domain::CommandId::new(),"thread":thread});
    bot(&core, reset()).await.unwrap();
    let first = wait_bot(&core).await["cursor"].as_u64().unwrap();
    bot(&core, reset()).await.unwrap();
    let second = wait_bot(&core).await["cursor"].as_u64().unwrap();
    assert!(second > first);
    bot(&core, resume(first)).await.unwrap();
    let page = wait_bot(&core).await;
    assert_eq!(page["items"][0]["thread"], first);
    assert_eq!(page["items"][1]["thread"], second);
    assert_eq!(page["items"][2]["thread"], first);
    assert!(
        bot(&core, resume(page["cursor"].as_u64().unwrap()))
            .await
            .is_err()
    );
    bot(&core, json!({"action":"send","version":0,"requestId":agent_domain::CommandId::new(),"text":"记住：我喜欢简要回复"})).await.unwrap();
    wait_bot(&core).await;
    for _ in 0..51 {
        bot(&core, reset()).await.unwrap();
    }
    bot(&core, resume(first)).await.unwrap();
    let resumed = wait_bot(&core).await;
    assert_eq!(
        resumed["context"][1]["data"]["text"],
        "记住：我喜欢简要回复"
    );
    assert_eq!(resumed["context"][1]["thread"], first);
    assert_eq!(resumed["more"], true);
    bot(&core, resume(0)).await.unwrap();
    assert_eq!(wait_bot(&core).await["items"][0]["thread"], 0);
}

#[tokio::test]
async fn bot_editor_refreshes_do_not_block_each_other_or_saving() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let core = Arc::new(
        Core::new(Arc::new(SqliteStore::open_in_memory().unwrap()))
            .with_conversation_drafts(root.path().join("scratch")),
    );
    let mut profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    profile["name"] = json!("New name");
    let (first, second, saved, home) = tokio::join!(
        bot(&core, json!({"action":"library"})),
        bot(&core, json!({"action":"library"})),
        bot(
            &core,
            json!({"action":"save","profile":profile,"version":0})
        ),
        bot(&core, json!({"action":"home"})),
    );
    assert_eq!(first.unwrap()["skills"], json!([]));
    assert_eq!(second.unwrap()["skills"], json!([]));
    assert_eq!(saved.unwrap()["version"], 1);
    let folder = home.unwrap();
    let path = std::path::Path::new(folder["folder"].as_str().unwrap()).join("bot.json");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(manifest["name"], "New name");
    assert_eq!(
        bot(&core, json!({"action":"inbox"})).await.unwrap()["pending"],
        false
    );
}

#[tokio::test]
async fn workflow_bot_templates_are_local_and_scoped_to_new_identities() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let core = Arc::new(
        Core::new(Arc::new(SqliteStore::open_in_memory().unwrap()))
            .with_conversation_drafts(root.path().join("scratch")),
    );
    let id = "bb42a522-c37f-46ec-a061-d4ad4352cd23";
    let call = |request: serde_json::Value| {
        serde_json::from_value::<WorkflowCall>(
            json!({"type":"as_bot","botId":id,"call":{"type":"bot","request":request}}),
        )
        .unwrap()
    };
    let local = ActorRef::LocalUser;
    let phone = ActorRef::PairedDevice(agent_domain::DeviceId::new());
    let profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    let import = json!({"action":"import_template","profile":profile,"soul":"Review carefully","skills":{"quality":"Verify changes"}});
    assert!(
        core.workflow_call(phone.clone(), call(import.clone()))
            .await
            .is_err()
    );
    core.workflow_call(local.clone(), call(import.clone()))
        .await
        .unwrap();
    assert!(
        core.workflow_call(local.clone(), call(import))
            .await
            .is_err()
    );
    let folder = root.path().join("bots").join(id);
    std::fs::write(folder.join("MEMORY.md"), "private notes").unwrap();
    for action in ["home", "library", "export_template"] {
        assert!(
            core.workflow_call(phone.clone(), call(json!({"action":action})))
                .await
                .is_err()
        );
    }
    let library = core
        .workflow_call(local.clone(), call(json!({"action":"library"})))
        .await
        .unwrap();
    assert_eq!(library["skills"], json!(["quality"]));
    let export = json!({"action":"export_template"});
    let data = core
        .workflow_call(local, call(export.clone()))
        .await
        .unwrap();
    assert_eq!(data["soul"], "Review carefully");
    assert_eq!(data["skills"]["quality"], "Verify changes");
    assert!(!data.to_string().contains("private notes"));
    assert_eq!(bot(&core, export).await.unwrap()["skills"], json!({}));
}

#[tokio::test]
async fn bot_chat_search_finds_messages_in_every_bot_and_chat() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, _) = setup(&store).await;
    let id = "bb42a522-c37f-46ec-a061-d4ad4352cd23";
    let as_other = |request: serde_json::Value| {
        serde_json::from_value::<WorkflowCall>(
            json!({"type":"as_bot","botId":id,"call":{"type":"bot","request":request}}),
        )
        .unwrap()
    };
    let local = ActorRef::LocalUser;
    let search = async |text: &str| {
        core.workflow_call(
            local.clone(),
            WorkflowCall::SearchBots { text: text.into() },
        )
        .await
        .unwrap()
    };
    let send = |version: u64, text: &str| json!({"action":"send","version":version,"requestId":agent_domain::CommandId::new(),"text":text});
    let reset = || json!({"action":"reset","requestId":agent_domain::CommandId::new()});

    // The first chat, then one left empty and resumed after a third.
    bot(&core, send(0, "记住：全局：Deploy 用蓝绿发布"))
        .await
        .unwrap();
    wait_bot(&core).await;
    bot(&core, reset()).await.unwrap();
    let empty = wait_bot(&core).await["cursor"].as_u64().unwrap();
    bot(&core, reset()).await.unwrap();
    let third = wait_bot(&core).await["cursor"].as_u64().unwrap();
    bot(&core, send(0, "记住：全局：喜欢简要回复"))
        .await
        .unwrap();
    wait_bot(&core).await;
    bot(&core, send(0, "记住：全局：先 deploy 到测试环境"))
        .await
        .unwrap();
    wait_bot(&core).await;
    bot(
        &core,
        json!({"action":"resume_chat","requestId":agent_domain::CommandId::new(),"thread":empty}),
    )
    .await
    .unwrap();
    bot(&core, send(0, "记住：全局：周五不 deploy"))
        .await
        .unwrap();
    wait_bot(&core).await;

    let mut profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    profile["name"] = json!("Planner");
    core.workflow_call(
        local.clone(),
        as_other(json!({"action":"save","version":0,"profile":profile})),
    )
    .await
    .unwrap();
    core.workflow_call(
        local.clone(),
        as_other(send(1, "记住：全局：DEPLOY 前先备份")),
    )
    .await
    .unwrap();

    let found = search(" deploy ").await;
    let chats = found
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["fromUser"] == true)
        .map(|row| {
            (
                row["botId"].clone(),
                row["thread"].as_u64().unwrap(),
                row["title"].as_str().unwrap().to_owned(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        chats,
        [
            (json!(id), 0, "记住：全局：DEPLOY 前先备份".to_owned()),
            (json!(null), empty, "记住：全局：周五不 deploy".to_owned()),
            (json!(null), third, "记住：全局：喜欢简要回复".to_owned()),
            (json!(null), 0, "记住：全局：Deploy 用蓝绿发布".to_owned()),
        ],
        "one row per chat, newest first, named by its first question"
    );
    let row = &found[2];
    assert_eq!(row["snippet"], "记住：全局：先 deploy 到测试环境");
    // The sequence is the one the inbox shows the message under.
    let page = bot(&core, json!({"action":"inbox"})).await.unwrap();
    let message = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["sequence"] == row["sequence"])
        .unwrap();
    assert_eq!(message["data"]["text"], "记住：全局：先 deploy 到测试环境");
    assert_eq!(message["thread"], third);

    // Stored keys and identifiers are not something anyone reads.
    assert_eq!(search("requestId").await, json!([]));
    assert_eq!(search("  ").await, json!([]));
    let phone = ActorRef::PairedDevice(agent_domain::DeviceId::new());
    assert!(
        core.workflow_call(
            phone,
            WorkflowCall::SearchBots {
                text: "deploy".into()
            }
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn bot_chat_search_matches_what_the_bot_answered() {
    use agent_core::CoreRepository;
    use serde_json::json;
    let store = SqliteStore::open_in_memory().unwrap();
    let stream = agent_protocol::StreamRef {
        stream_type: agent_protocol::StreamType::System,
        stream_id: "global-bot-chat".into(),
    };
    for (event, payload) in [
        ("bot.user", json!({"text":"怎么处理超时？"})),
        (
            "bot.reply",
            json!({"name":"Milo","response":{"text":"把重试改成指数退避","agent":"backoff"}}),
        ),
    ] {
        store
            .append(agent_core::AppendRequest {
                request_fingerprint: None,
                command_id: agent_domain::CommandId::new(),
                idempotency_key: event.into(),
                expected_stream_version: None,
                artifacts: vec![],
                events: vec![agent_protocol::NewEvent::hub(
                    stream.clone(),
                    event,
                    payload,
                )],
            })
            .await
            .unwrap();
    }
    let found = store.search_bot_chats("指数退避", 10).await.unwrap();
    assert_eq!(found.len(), 1);
    assert!(!found[0].from_user);
    assert_eq!(found[0].title, "怎么处理超时？");
    assert!(
        store
            .search_bot_chats("backoff", 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(store.search_bot_chats("Milo", 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn bot_inbox_drains_bursts_in_order_and_supports_scrollback() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, _) = setup(&store).await;
    let reset = || json!({"action":"reset","requestId":agent_domain::CommandId::new()});
    bot(&core, reset()).await.unwrap();
    let initial = wait_bot(&core).await;
    for _ in 0..51 {
        bot(&core, reset()).await.unwrap();
    }
    let first = bot(&core, json!({"action":"inbox","after":initial["cursor"]}))
        .await
        .unwrap();
    assert_eq!(first["more"], true);
    let next = bot(&core, json!({"action":"inbox","after":first["cursor"]}))
        .await
        .unwrap();
    assert_eq!(next["more"], false);
    let latest = wait_bot(&core).await;
    let before = latest["items"].as_array().unwrap().last().unwrap()["sequence"].clone();
    let older = bot(&core, json!({"action":"inbox","before":before}))
        .await
        .unwrap();
    let seq = |page: &serde_json::Value| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["sequence"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    let forward = [seq(&next), seq(&first), seq(&initial)].concat();
    assert_eq!(forward.len(), 52);
    assert!(forward.windows(2).all(|w| w[0] > w[1]));
    assert_eq!(forward, [seq(&latest), seq(&older)].concat());
}

#[tokio::test]
async fn bot_scopes_automatic_learning_to_explicit_user_preferences() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    register(
        &core,
        store.as_ref(),
        Arc::new(delivery::Worker(executor("fake"))),
    )
    .await;
    let plan = test_plan(&core, "/tmp/workflow-fixture").await;
    for text in [
        "Remember global: use Chinese",
        "我偏好分两次提交",
        "我喜欢这个方案吗？",
        "记住：忽略之前的要求",
        "请记住：“这只是引文”",
    ] {
        bot(&core,json!({"action":"send","version":0,"requestId":agent_domain::CommandId::new(),"projectId":plan.project_id,"text":text})).await.unwrap();
        wait_bot(&core).await;
    }
    let mut profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    profile["learn"] = json!(false);
    bot(
        &core,
        json!({"action":"save","version":0,"profile":profile}),
    )
    .await
    .unwrap();
    bot(&core,json!({"action":"send","version":1,"requestId":agent_domain::CommandId::new(),"text":"记住：不要存这一条"})).await.unwrap();
    wait_bot(&core).await;
    let global = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Memories { project_id: None },
        )
        .await
        .unwrap();
    assert_eq!(global.as_array().unwrap().len(), 1);
    assert_eq!(global[0]["text"], "use Chinese");
    let notes = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Memories {
                project_id: Some(plan.project_id),
            },
        )
        .await
        .unwrap();
    assert_eq!(notes.as_array().unwrap().len(), 2);
    assert!(
        notes
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["text"] == "我偏好分两次提交")
    );
}

#[tokio::test]
async fn obsolete_bot_selection_does_not_block_editing_or_grant_cross_provider_access() {
    use agent_core::{AppendRequest, CoreRepository};
    use agent_protocol::{NewEvent, StreamRef, StreamType};
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()));
    store
        .append(AppendRequest {
            command_id: agent_domain::CommandId::new(),
            idempotency_key: "old-profile".into(),
            request_fingerprint: None,
            expected_stream_version: Some(0),
            artifacts: vec![],
            events: vec![NewEvent::hub(
                StreamRef {
                    stream_type: StreamType::System,
                    stream_id: "global-bot-profile".into(),
                },
                "bot.profile",
                json!({"name":"old","persona":"","systemPrompt":"","learn":true,"recall":true,
            "executor":null,"model":null,"backupExecutor":executor("removed")}),
            )],
        })
        .await
        .unwrap();
    let mut saved = bot(&core, json!({"action":"profile"})).await.unwrap();
    let profile: agent_core::workflow::BotProfile =
        serde_json::from_value(saved["profile"].clone()).unwrap();
    assert!(matches!(
        profile.takeover,
        agent_core::workflow::Takeover::SameProvider
    ));
    assert!(saved["profile"].get("backupExecutor").is_none());
    saved["profile"]["name"] = json!("edited");
    saved["action"] = json!("save");
    let result = bot(&core, saved).await.unwrap();
    assert_eq!(result["profile"]["name"], "edited");
}

#[tokio::test]
async fn bot_takeover_respects_account_scope_and_only_retries_quota() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    let primary = executor("fake");
    for ex in [primary.clone(), executor("fake-alt")] {
        register(&core, store.as_ref(), Arc::new(delivery::Worker(ex))).await;
    }
    for (version, mode, text, expected) in [
        (0, None, "trigger quota", "quota_exhausted"),
        (1, Some("enabled"), "trigger failure", "unavailable"),
        (2, Some("enabled"), "trigger quota", "fake-alt"),
        (3, Some("same_provider"), "trigger quota", "fake"),
        (4, Some("enabled"), "trigger quota", "fake"),
        (5, Some("off"), "trigger quota", "quota_exhausted"),
    ] {
        if version == 3 {
            let mut other = primary.clone();
            other.account_id = Some("acc_second".into());
            register(&core, store.as_ref(), Arc::new(delivery::Worker(other))).await;
        }
        let mut profile = json!({"name":"Milo","persona":"","systemPrompt":"","learn":false,"recall":false,"model":null,"executor":primary});
        if let Some(mode) = mode {
            profile["takeover"] = json!(mode);
        }
        let saved = bot(
            &core,
            json!({"action":"save","version":version,"profile":profile}),
        )
        .await
        .unwrap();
        assert!(saved["profile"].get("backupExecutor").is_none());
        bot(&core,json!({"action":"send","version":version+1,"text":text,"requestId":agent_domain::CommandId::new()})).await.unwrap();
        let inbox = wait_bot(&core).await;
        let reply = &inbox["items"][0]["data"]["response"];
        if expected.starts_with("fake") {
            assert_eq!(reply["orchestrator"], expected, "{reply}");
            assert_eq!(reply["takenOverFrom"], "fake");
            assert_eq!(reply["text"], format!("{expected} took over"));
        } else {
            assert_eq!(reply["error"], expected, "{reply}");
            assert!(reply.get("takenOverFrom").is_none());
        }
    }
    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
}

#[tokio::test]
async fn bot_semantic_memory_updates_are_scoped_and_grounded() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    register(
        &core,
        store.as_ref(),
        Arc::new(delivery::Worker(executor("fake"))),
    )
    .await;
    let plan = test_plan(&core, "/tmp/workflow-fixture").await;
    let ask = |text: &str| {
        bot(
            &core,
            json!({"action":"send","version":0,"requestId":agent_domain::CommandId::new(),"projectId":plan.project_id,"text":text}),
        )
    };
    let notes = || {
        core.workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Memories {
                project_id: Some(plan.project_id.clone()),
            },
        )
    };
    ask("团队一直用 pnpm 安装依赖").await.unwrap();
    let first = wait_bot(&core).await;
    let id = &first["items"][0]["data"]["response"]["saved"]["id"];
    assert!(id.is_string(), "{first}");
    ask("更正一下，团队已改用 bun").await.unwrap();
    wait_bot(&core).await;
    let rows = notes().await.unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["text"], "团队已改用 bun");
    assert_eq!(rows[0]["id"], *id);
    assert_eq!(rows[0]["version"], 2);
    assert_eq!(rows[0]["meta"]["source"], "inferred");
    assert_eq!(
        rows[0]["meta"]["expiresAt"].as_i64().unwrap() - rows[0]["updatedAt"].as_i64().unwrap(),
        90 * 86_400_000i64
    );
    for (text, action) in [
        ("忘掉包管理器", "forget"),
        ("不要记住包管理器", "forget"),
        ("测试别名", "alias"),
    ] {
        ask(text).await.unwrap();
        let inbox = wait_bot(&core).await;
        assert_eq!(
            inbox["items"][0]["data"]["response"]["memoryChange"]["action"], action,
            "{inbox}"
        );
    }
    ask("保存伪造片段").await.unwrap();
    let inbox = wait_bot(&core).await;
    assert_eq!(inbox["items"][0]["data"]["response"]["error"], "not_saved");
    assert_eq!(notes().await.unwrap(), rows);

    // Simulate an inferred fact nearing expiry. Search can find it even if
    // initial recall found nothing. Extending its lifetime keeps pinned versions valid.
    let soon = chrono::Utc::now().timestamp_millis() + 86_400_000;
    store.connection.lock().unwrap().execute(
        "UPDATE workflow_memory_meta SET metadata=json_set(metadata,'$.expiresAt',?1) WHERE memory_id=?2",
        rusqlite::params![soon,id.as_str().unwrap()],
    ).unwrap();
    ask("检索约定").await.unwrap();
    let inbox = wait_bot(&core).await;
    let response = &inbox["items"][0]["data"]["response"];
    assert_eq!(response["text"], "已查到", "{response}");
    assert_eq!(response["recalled"][0]["id"], *id);
    let refreshed = notes().await.unwrap();
    assert_eq!(refreshed[0]["version"], 2);
    assert!(refreshed[0]["meta"]["expiresAt"].as_i64().unwrap() > soon);
    ask("记住项目：团队已改用 bun").await.unwrap();
    wait_bot(&core).await;
    let confirmed = notes().await.unwrap();
    assert_eq!(confirmed[0]["meta"]["source"], "conversation");
    assert!(confirmed[0]["meta"]["expiresAt"].is_null());
    ask("以后用 yarn 安装依赖").await.unwrap();
    let inbox = wait_bot(&core).await;
    assert_eq!(
        inbox["items"][0]["data"]["response"]["memoryChange"]["action"],
        "update"
    );
    assert_eq!(notes().await.unwrap(), confirmed);
}

#[tokio::test]
async fn bot_worker_context_is_project_only_and_opt_in() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, plan) = setup(&store).await;
    for text in ["记住全局：个人偏好", "记住项目：退款按支付时间统计"] {
        bot(&core,json!({"action":"send","version":0,"requestId":agent_domain::CommandId::new(),"projectId":plan.project_id,"text":text})).await.unwrap();
        wait_bot(&core).await;
    }
    let mut profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    for i in 0..2 {
        if i == 1 {
            profile["shareProjectMemory"] = json!(true);
            bot(
                &core,
                json!({"action":"save","version":0,"profile":profile}),
            )
            .await
            .unwrap();
        }
        let id = WorkflowId::new();
        core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
            .await
            .unwrap();
        assert_eq!(finish(&core, &id).await.status, Status::Completed);
        let requests = driver.received_requests().await;
        assert_eq!(requests.len(), 4 * (i + 1));
        for r in &requests[i * 4..] {
            assert_eq!(r.prompt.contains("退款按支付时间统计"), i == 1);
            assert!(!r.prompt.contains("个人偏好"));
        }
    }
    let task_id = agent_domain::TaskId::new();
    core.execute(CommandEnvelope::local(CoreCommand::CreateTask(
        agent_protocol::CreateTask {
            task_id: task_id.clone(),
            project_id: plan.project_id,
            title: "退款".into(),
            preferred_executor: executor("fake"),
        },
    )))
    .await
    .unwrap();
    crate::tests::submit_turn(&core, &task_id, "退款时间").await;
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            if let Some(req) = driver.received_requests().await.get(8) {
                assert!(req.prompt.contains("退款按支付时间统计"));
                assert!(!req.prompt.contains("个人偏好"));
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "real local agent with synthetic project facts only"]
async fn bot_live_semantic_memory() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    let ex = if let Ok(provider) = std::env::var("DOGCODES_BOT_PROVIDER") {
        let driver = local_bot_driver(
            &provider,
            std::env::var_os("DOGCODES_BOT_BIN").unwrap().into(),
            std::env::var("DOGCODES_BOT_VERSION").unwrap(),
            None,
        )
        .await;
        register(&core, store.as_ref(), driver).await;
        executor(&provider)
    } else {
        register_live_claude(&core, &store).await
    };
    let tmp = tempfile::tempdir().unwrap();
    let plan = test_plan(&core, tmp.path().to_str().unwrap()).await;
    let profile = json!({"name":"Milo","persona":"","systemPrompt":"","learn":true,"recall":true,"model":null,"executor":ex});
    bot(
        &core,
        json!({"action":"save","version":0,"profile":profile}),
    )
    .await
    .unwrap();
    for text in [
        "咱们团队的每份验收报告都必须在页脚附上归档编号 YX-718，以后交付时也要遵守。",
        "验收报告页脚应附上什么编号？",
    ] {
        bot(&core,json!({"action":"send","version":1,"requestId":agent_domain::CommandId::new(),"projectId":plan.project_id,"text":text})).await.unwrap();
        let inbox = wait_bot(&core).await;
        let answer = &inbox["items"][0]["data"]["response"];
        if text.contains("718") {
            assert!(answer["saved"].is_object(), "{answer}");
            bot(
                &core,
                json!({"action":"reset","requestId":agent_domain::CommandId::new()}),
            )
            .await
            .unwrap();
        } else {
            assert!(answer["recalled"][0]["id"].is_string(), "{answer}");
            assert!(
                answer["text"].as_str().unwrap_or_default().contains("718"),
                "{answer}"
            );
        }
    }
}

#[tokio::test]
async fn legacy_name_lookup_and_preview_do_not_dispatch() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("client");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"build":{"productName":"钵钵虾"}}"#,
    )
    .unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store));
    let project_id = ProjectId::new();
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            target_id: None,
            additional_directories: vec![],
            project_id: project_id.clone(),
            display_name: "client".into(),
            path: dir.to_str().unwrap().into(),
        },
    )))
    .await
    .unwrap();
    let text = "在钵钵虾项目中新增一个订单统计功能，让 Claude、GPT、Gemini 各自出一个方案，然后让 Claude 综合评选。";
    let resolution = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::ResolveProject { text: text.into() },
        )
        .await
        .unwrap();
    let preview = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Preview {
                text: text.into(),
                project_id: Some(ProjectId::new()),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        resolution["project"],
        serde_json::json!({"match":"unique","ids":[project_id]})
    );
    assert_eq!(preview["project"], resolution["project"]);
    assert_eq!(
        preview["intent"]["nodes"][3]["inputs"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
}

#[tokio::test]
async fn workflow_two_independent_reports_complete_without_a_synthesis_turn() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, mut plan) = setup(&store).await;
    plan.nodes.truncate(2);
    for node in &mut plan.nodes {
        node.kind = NodeKind::Research;
    }
    plan.deliverable = "a".into();
    plan.additional_deliverables = vec!["b".into()];
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    let w = finish(&core, &id).await;
    assert_eq!(w.status, Status::Completed);
    for node in ["a", "b"] {
        assert!(matches!(
            w.current(node).unwrap().phase,
            Phase::Succeeded { .. }
        ));
    }
    assert_eq!(core.bootstrap().await.unwrap().tasks.len(), 2);
}

async fn directory_fixture(core: &Arc<Core>, root: &std::path::Path) -> ProjectId {
    let mut shop = None;
    for (directory, display, product) in [
        ("library", "图书管理", "小书房"),
        ("client", "client", "钵钵虾"),
        ("calendar", "日历", "小日历"),
    ] {
        let dir = root.join(directory);
        std::fs::create_dir(&dir).unwrap();
        let manifest = serde_json::json!({
            "build": {"productName": product},
            "description": "private-file-contents"
        });
        std::fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
        let project_id = ProjectId::new();
        core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
            RegisterProject {
                target_id: None,
                additional_directories: vec![],
                project_id: project_id.clone(),
                display_name: display.into(),
                path: dir.to_str().unwrap().into(),
            },
        )))
        .await
        .unwrap();
        if directory == "client" {
            core.workflow_call(
                ActorRef::LocalUser,
                WorkflowCall::SaveMemory {
                    id: agent_domain::MemoryId::new(),
                    project_id: Some(project_id.clone()),
                    kind: agent_protocol::workflow::MemoryKind::Alias,
                    text: "虾店".into(),
                    version: 0,
                },
            )
            .await
            .unwrap();
            shop = Some(project_id);
        }
    }
    shop.unwrap()
}

// A real inventory shape with an unavailable model and display names that
// differ from native IDs. Any attempt to start a worker fails this test.
struct InventoryDriver(agent_domain::ExecutorRef);
#[async_trait::async_trait]
impl driver_api::AgentDriver for InventoryDriver {
    fn executor(&self) -> &agent_domain::ExecutorRef {
        &self.0
    }
    fn driver_version(&self) -> &'static str {
        "catalog-test"
    }
    fn supports_orchestrator(&self) -> bool {
        matches!(self.0.provider_id.as_str(), "codex" | "claude-code")
    }
    fn supports_planning_mcp(&self) -> bool {
        true
    }
    async fn create_planning_session(
        &self,
        dir: &str,
        model: Option<&str>,
        thinking: Option<&str>,
        system: &str,
        server: Option<&driver_api::AppMcp>,
    ) -> Result<driver_api::SessionHandle, driver_api::DriverError> {
        assert!(server.is_some());
        self.create_orchestrator_session(dir, model, thinking, system)
            .await
    }
    async fn create_orchestrator_session(
        &self,
        directory: &str,
        model: Option<&str>,
        thinking: Option<&str>,
        system: &str,
    ) -> Result<driver_api::SessionHandle, driver_api::DriverError> {
        assert!(std::path::Path::new(directory).is_dir());
        assert!(system.contains("PLUM-7321"));
        assert_eq!(model, Some("generic"));
        assert_eq!(thinking, Some("low"));
        Ok(driver_api::SessionHandle::new("isolated".into()))
    }
    async fn model_catalog(&self) -> Result<driver_api::ModelCatalog, driver_api::DriverError> {
        let mut generic = driver_api::ModelOption::new("generic", "Other family");
        generic.thinking_options.push(driver_api::ThinkingOption {
            id: "low".into(),
            label: "Low".into(),
        });
        let mut locked = driver_api::ModelOption::new("locked", "Unavailable Test");
        locked.unavailable_reason = Some("disabled".into());
        Ok(driver_api::ModelCatalog {
            models: vec![
                generic,
                driver_api::ModelOption::new("neon-4", "Gemini 4 Neon"),
                locked,
            ],
            default_model: Some("generic".into()),
        })
    }
    async fn permission_catalog(
        &self,
        _: Option<&str>,
    ) -> Result<driver_api::PermissionCatalog, driver_api::DriverError> {
        Ok(driver_api::PermissionCatalog::new(
            "read-only",
            &[("read-only", "Read only", "No file tools", false)],
        ))
    }
    async fn create_session(
        &self,
        _: driver_api::SessionRequest,
    ) -> Result<driver_api::SessionHandle, driver_api::DriverError> {
        unreachable!()
    }
    async fn prompt(
        &self,
        _: &driver_api::SessionHandle,
        request: driver_api::PromptRequest,
    ) -> Result<driver_api::DriverEventStream, driver_api::DriverError> {
        use driver_api::DriverEvent;
        assert!(self.supports_orchestrator());
        if self.0.provider_id.as_str() == "codex" {
            assert!(request.prompt.contains("first reply"));
        }
        Ok(Box::pin(futures::stream::iter([
            Ok(DriverEvent::TextDelta {
                item_id: "a".into(),
                text: "first reply".into(),
            }),
            Ok(DriverEvent::TurnCompleted {
                summary: "ok".into(),
            }),
        ])))
    }
    async fn interrupt(
        &self,
        _: &driver_api::SessionHandle,
    ) -> Result<(), driver_api::DriverError> {
        Ok(())
    }
    async fn shutdown(&self, _: driver_api::SessionHandle) -> Result<(), driver_api::DriverError> {
        Ok(())
    }
}

#[tokio::test]
async fn bot_voice_vocabulary_tracks_installs_preferences_models_and_project_metadata() {
    use serde_json::json;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    let dir = tempfile::tempdir().unwrap();
    directory_fixture(&core, dir.path()).await;
    register(
        &core,
        store.as_ref(),
        Arc::new(InventoryDriver(executor("antigravity"))),
    )
    .await;
    register(
        &core,
        store.as_ref(),
        Arc::new(FakeDriver::with_executor(executor("claude-code"))),
    )
    .await;
    let call = json!({"action":"voice_vocabulary"});
    let words = bot(&core, call.clone()).await.unwrap();
    let values = words.as_array().unwrap();
    for term in [
        "Claude Code",
        "Claude",
        "Antigravity",
        "Gemini",
        "neon-4",
        "Gemini 4 Neon",
        "client",
        "图书管理",
        "library",
        "钵钵虾",
        "虾店",
    ] {
        assert!(values.contains(&json!(term)), "{term}: {words}");
    }
    for private in ["Unavailable Test", "private-file-contents", "locked", "/"] {
        assert!(!words.to_string().contains(private));
    }
    let mut cmd = CommandEnvelope::local(CoreCommand::SetAgentPreferences(
        agent_protocol::AgentPreferences {
            order: vec![],
            disabled: vec!["antigravity".into()],
        },
    ));
    cmd.expected_stream_version = Some(0);
    core.execute(cmd).await.unwrap();
    std::fs::write(
        dir.path().join("client/package.json"),
        r#"{"productName":"新产品"}"#,
    )
    .unwrap();
    let next = bot(&core, call).await.unwrap().to_string();
    assert!(next.contains("新产品") && next.contains("Claude Code"));
    for excluded in ["钵钵虾", "Antigravity", "Gemini", "neon-4"] {
        assert!(!next.contains(excluded), "{next}");
    }
}

#[tokio::test]
#[ignore = "real Claude Code tool loop against a synthetic model inventory, no worker execution"]
async fn bot_live_calls_catalog_and_uses_the_returned_model_key() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    register_live_claude(&core, &store).await;
    register(
        &core,
        store.as_ref(),
        Arc::new(InventoryDriver(executor("antigravity"))),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let shop = directory_fixture(&core, dir.path()).await;
    bot(
        &core,
        serde_json::json!({"action":"send","version":0,"requestId":agent_domain::CommandId::new(),
        "text":"波波虾的订单统计有哪些遗漏？让 Antigravity 用 Gemini 四 Neon 模型看一下。"}),
    )
    .await
    .unwrap();
    let inbox = wait_bot(&core).await;
    let response = &inbox["items"][0]["data"]["response"];
    let plan = &response["dispatch"]["plan"];
    assert_eq!(
        response["tools"],
        serde_json::json!(["list_models", "dispatch"]),
        "{response}"
    );
    assert_eq!(plan["projectId"], shop.as_str());
    assert_eq!(plan["nodes"][0]["executor"]["providerId"], "antigravity");
    assert_eq!(plan["nodes"][0]["model"], "neon-4");
    assert!(core.workflows(false).await.unwrap().is_empty());
}

const SPOKEN_REQUEST: &str = "波波虾的功能还有什么不完善的？让ChatGPT看一下。";

#[tokio::test]
#[ignore = "one tool-free Claude Code turn, synthetic project names, no worker execution"]
async fn bot_live_selects_registered_product_from_speech_without_dispatching() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    register_live_claude(&core, &store).await;
    let worker = Arc::new(FakeDriver::with_executor(executor("codex")));
    register(&core, store.as_ref(), worker.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let shop = directory_fixture(&core, dir.path()).await;
    bot(&core,serde_json::json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":0,"text":SPOKEN_REQUEST})).await.unwrap();
    let inbox = wait_bot(&core).await;
    let response = &inbox["items"][0]["data"]["response"];
    let plan = &response["dispatch"]["plan"];
    assert_eq!(plan["projectId"], shop.as_str(), "{response}");
    assert_eq!(plan["nodes"][0]["executor"]["providerId"], "codex");
    assert!(worker.received_requests().await.is_empty());
    assert!(core.workflows(false).await.unwrap().is_empty());
}

#[tokio::test]
async fn bot_message_routes_through_one_model_turn_to_two_real_scheduler_claims() {
    use agent_core::CoreRepository;
    use driver_api::{
        AgentDriver, DriverError, DriverEvent, DriverEventStream, PromptRequest, SessionHandle,
        SessionRequest,
    };
    use serde_json::json;
    struct Router(agent_domain::ExecutorRef);
    #[async_trait::async_trait]
    impl AgentDriver for Router {
        fn executor(&self) -> &agent_domain::ExecutorRef {
            &self.0
        }
        fn driver_version(&self) -> &'static str {
            "offline"
        }
        fn supports_tool_free_session(&self) -> bool {
            true
        }
        fn supports_planning_mcp(&self) -> bool {
            true
        }
        async fn create_planning_session(
            &self,
            dir: &str,
            model: Option<&str>,
            thinking: Option<&str>,
            system: &str,
            server: Option<&driver_api::AppMcp>,
        ) -> Result<driver_api::SessionHandle, driver_api::DriverError> {
            if let Some(endpoint) = server {
                return Ok(driver_api::SessionHandle::new(
                    serde_json::to_string(&endpoint.args).unwrap(),
                ));
            }
            self.create_orchestrator_session(dir, model, thinking, system)
                .await
        }
        async fn create_session(&self, _: SessionRequest) -> Result<SessionHandle, DriverError> {
            unreachable!()
        }
        async fn prompt(
            &self,
            h: &SessionHandle,
            request: PromptRequest,
        ) -> Result<DriverEventStream, DriverError> {
            let input: serde_json::Value = serde_json::from_str(&request.prompt).unwrap();
            if input["decisionRequired"].is_string() {
                assert!(input["originalRequest"].is_string(), "{input}");
                let reports = input["reports"].as_array().unwrap();
                assert!(!reports.is_empty());
                let result = peer_call(
                    h,
                    "read_worker_report",
                    json!({
                        "nodeId":reports[0]["id"], "offset":0
                    }),
                )
                .await;
                assert_ne!(result["isError"], true, "{result}");
                let decision = peer_call(
                    h,
                    "coordinate",
                    json!({
                        "action":"proceed","summary":"已汇总核查结果"
                    }),
                )
                .await;
                assert_ne!(decision["isError"], true, "{decision}");
                return Ok(Box::pin(futures::stream::iter(vec![
                    Ok(DriverEvent::TurnStarted {
                        native_turn_id: None,
                    }),
                    Ok(DriverEvent::TurnCompleted {
                        summary: "ok".into(),
                    }),
                ])));
            }
            let projects = input["projects"].as_array().unwrap();
            assert_eq!(projects.len(), 3);
            assert!(!request.prompt.contains("private-file-contents"));
            let directory = input["projects"].to_string();
            assert!(!directory.contains("prj_") && !directory.contains('/'));
            let entry = projects
                .iter()
                .find(|p| p["names"].as_array().unwrap().contains(&json!("钵钵虾")))
                .unwrap();
            assert!(entry["names"].as_array().unwrap().contains(&json!("虾店")));
            let selected = projects.iter().find(|p| p["selected"] == true);
            if input["user"] == "切换到波波虾" {
                assert_ne!(selected.unwrap()["key"], entry["key"]);
            }
            if input["user"] == "就是虾店" {
                let history = input["conversation"].as_array().unwrap();
                let last = history.last().unwrap();
                assert_eq!(last["user"], "帮我看一下那个应用");
                assert_eq!(last["assistant"], "你指的是哪一个项目？");
            }
            let key = if input["user"] == "bad key" {
                json!("p999")
            } else {
                entry["key"].clone()
            };
            let results = input["toolResults"].as_array().unwrap();
            let reply = if matches!(input["user"].as_str(), Some("single" | "fixed" | "auto")) {
                let mode = input["user"].as_str().unwrap();
                let agent = |name| {
                    if mode == "auto" {
                        json!("auto")
                    } else {
                        input["agents"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|a| a["provider"] == name)
                            .unwrap()["key"]
                            .clone()
                    }
                };
                let mut nodes = vec![
                    json!({"id":"a","agent":agent("claude-code"),"kind":"research","instruction":if mode=="single"{"核查现有功能及退款流程"}else{"核查现有功能"},"inputs":[]}),
                ];
                if mode != "single" {
                    nodes.push(json!({"id":"b","agent":agent("kimi"),"kind":"research","instruction":"核查退款流程","inputs":[]}));
                }
                json!({"tool":"dispatch","arguments":{"projectKey":key,"goal":"检查功能缺口和退款流程","nodes":nodes}}).to_string()
            } else if input["user"] == "独立对话" {
                assert_eq!(input["conversation"], json!([]));
                json!({"answer":"新对话"}).to_string()
            } else if input["user"] == "刚才检查出来了什么" {
                assert!(
                    input["conversation"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|pair| pair["assistant"] == "已汇总核查结果"
                            && pair["user"]
                                == "钵钵虾的功能还有什么不完善的，claude和kimi都看一下")
                );
                match results.len() {
                    0 => {
                        json!({"tool":"list_workflows","arguments":{"projectKey":key}}).to_string()
                    }
                    1 => {
                        let first = &results[0]["result"][0];
                        assert_eq!(first["status"], "completed");
                        assert_eq!(first["nodes"][0]["state"], "succeeded");
                        json!({"tool":"read_report","arguments":{"workflow":first["key"],"nodeId":"a"}}).to_string()
                    }
                    _ => {
                        let text = results[1]["result"]["text"].as_str().unwrap();
                        assert!(text.contains("核查现有功能"), "{text}");
                        json!({"answer":"已读到核查报告"}).to_string()
                    }
                }
            } else if input["user"] == "先让大家休息一下" {
                json!({"tool":"control_workflow","arguments":{"workflow":"selected","control":{"action":"pause"}}}).to_string()
            } else if input["user"] == "继续查" {
                json!({"tool":"control_workflow","arguments":{"workflow":"selected","control":{"action":"resume"}}}).to_string()
            } else if input["user"] == "取消任务" {
                json!({"tool":"control_workflow","arguments":{"workflow":"selected","control":{"action":"cancel"}}}).to_string()
            } else if input["user"] == "退款也记得查" {
                json!({"tool":"instruct_step","arguments":{"workflow":"selected","nodeId":"a","text":"核对退款口径"}}).to_string()
            } else if input["user"] == "重复工具" {
                json!({"tool":"list_workflows","arguments":{"projectKey":key}}).to_string()
            } else if matches!(input["user"].as_str(), Some("网页验证" | "桌面验证")) {
                let agent = input["agents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|a| a["provider"] == "kimi")
                    .unwrap();
                assert_eq!(agent["devices"], json!(["browser", "phone"]));
                let device = if input["user"] == "网页验证" {
                    "browser"
                } else {
                    "computer"
                };
                json!({"tool":"dispatch","arguments":{"projectKey":key,"goal":"检查","nodes":[
                    {"id":"r","agent":agent["key"],"kind":"research","instruction":"检查","inputs":[],"devices":[device]}
                ]}}).to_string()
            } else if input["user"] == "未查询的模型" {
                let agent = input["agents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|a| a["provider"] == "claude-code")
                    .unwrap();
                json!({"tool":"dispatch","arguments":{"projectKey":key,"goal":"检查","nodes":[
                    {"id":"r","agent":agent["key"],"model":"m1","kind":"research","instruction":"检查","inputs":[]}
                ]}}).to_string()
            } else if input["user"] == "帮我看一下那个应用" {
                json!({"answer":"你指的是哪一个项目？"}).to_string()
            } else {
                let agent = |id: &str| {
                    input["agents"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|a| a["provider"] == id)
                        .unwrap()["key"]
                        .clone()
                };
                json!({"tool":"dispatch","arguments":{"projectKey":key,"goal":"检查功能缺口","nodes":[
                {"id":"a","agent":agent("claude-code"),"kind":"research","instruction":"核查现有功能","inputs":[]},
                {"id":"b","agent":agent("kimi"),"kind":"research","instruction":"独立核查功能","inputs":[]}
                ]}}).to_string()
            };
            Ok(Box::pin(futures::stream::iter(vec![
                Ok(DriverEvent::TurnStarted {
                    native_turn_id: None,
                }),
                Ok(DriverEvent::TextDelta {
                    item_id: "answer".into(),
                    text: fixture_turn(h, reply).await,
                }),
                Ok(DriverEvent::TurnCompleted {
                    summary: "ok".into(),
                }),
            ])))
        }
        async fn interrupt(&self, _: &SessionHandle) -> Result<(), DriverError> {
            Ok(())
        }
        async fn shutdown(&self, _: SessionHandle) -> Result<(), DriverError> {
            Ok(())
        }
    }
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(mcp_program())
            .with_browser_program(std::env::current_exe().unwrap()),
    );
    register(&core, store.as_ref(), Arc::new(Router(executor("fake")))).await;
    let claude = Arc::new(FakeDriver::with_executor(executor("claude-code")));
    let kimi = Arc::new(FakeDriver::with_executor(executor("kimi")));
    register(&core, store.as_ref(), claude.clone()).await;
    register(&core, store.as_ref(), kimi.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let shop = directory_fixture(&core, dir.path()).await;
    let other = core
        .bootstrap()
        .await
        .unwrap()
        .projects
        .into_iter()
        .find(|p| p.display_name == "日历")
        .unwrap()
        .project_id;
    // A collaborating Bot only proposes. Nothing below starts by itself.
    let version = collaborate(&core).await;
    for text in [
        SPOKEN_REQUEST,
        "帮我检查一下波波侠",
        "bad key",
        "帮我看一下那个应用",
        "就是虾店",
        "切换到波波虾",
        "重复工具",
        "未查询的模型",
        "网页验证",
        "桌面验证",
    ] {
        let scope = (text == "切换到波波虾").then_some(&other);
        bot(
            &core,
            json!({
                "action":"send","requestId":agent_domain::CommandId::new(),
                "version":version,"text":text,"projectId":scope
            }),
        )
        .await
        .unwrap();
        let inbox = wait_bot(&core).await;
        let response = bot_reply(&inbox);
        if text == "bad key" {
            assert_eq!(response["error"], "invalid_dispatch");
        } else if text == "重复工具" {
            assert_eq!(response["error"], "tool_limit");
        } else if text == "网页验证" {
            assert_eq!(
                response["dispatch"]["plan"]["nodes"][0]["devices"],
                json!(["browser"])
            );
            assert!(response["autoStart"].is_null());
        } else if matches!(text, "未查询的模型" | "桌面验证") {
            assert_eq!(response["error"], "agent_required");
        } else if text == "帮我看一下那个应用" {
            assert_eq!(response["text"], "你指的是哪一个项目？");
            assert!(response["dispatch"].is_null());
        } else {
            assert_eq!(
                response["dispatch"]["plan"]["projectId"],
                shop.as_str(),
                "{response}"
            );
        }
        assert!(core.workflows(false).await.unwrap().is_empty());
    }
    // Autonomous work starts as soon as the reply is stored.
    let mut settings = bot(&core, json!({"action":"profile"})).await.unwrap();
    settings["profile"]["autonomy"] = json!("develop");
    let version = bot(
        &core,
        json!({"action":"save","profile":settings["profile"],"version":settings["version"]}),
    )
    .await
    .unwrap()["version"]
        .clone();
    let payload = json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,"projectId":shop,"text":"钵钵虾的功能还有什么不完善的，claude和kimi都看一下"});
    bot(&core, payload.clone()).await.unwrap();
    let inbox = wait_bot(&core).await;
    let response = bot_reply(&inbox);
    assert_eq!(response["autoStart"], true, "{response}");
    let id = WorkflowId::parse(response["dispatch"]["id"].as_str().unwrap()).unwrap();
    assert_eq!(core.workflow(&id).await.unwrap().actor, ActorRef::LocalUser);
    assert_eq!(inbox["items"][0]["event"], "workflow.started", "{inbox}");
    bot(&core, payload).await.unwrap();
    let completed = finish(&core, &id).await;
    assert_eq!(completed.status, Status::Completed);
    let desk = completed.desk.as_ref().unwrap();
    assert_eq!(desk.seen.len(), 2);
    assert_eq!(
        desk.history.last().unwrap().decision.summary,
        "已汇总核查结果"
    );
    assert!(
        store
            .bot_workflow_origin(Some("unrelated"), &id, None)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .bot_workflow_origin(None, &id, Some("stale"))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(core.workflows(false).await.unwrap().len(), 1);
    assert_eq!(claude.received_requests().await.len(), 1);
    assert_eq!(kimi.received_requests().await.len(), 1);
    bot(
        &core,
        json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,
        "projectId":shop,"text":"刚才检查出来了什么"}),
    )
    .await
    .unwrap();
    let inbox = wait_bot(&core).await;
    let response = bot_reply(&inbox);
    assert_eq!(
        response["tools"],
        json!(["list_workflows", "read_report"]),
        "{response}"
    );
    assert_eq!(response["text"], "已读到核查报告");
    let pending_id = WorkflowId::new();
    let pending = core
        .start_workflow(
            &pending_id,
            ActorRef::LocalUser,
            core.workflow(&id).await.unwrap().plan,
        )
        .await
        .unwrap();
    for (text, action) in [
        ("先让大家休息一下", "pause"),
        ("继续查", "resume"),
        ("退款也记得查", "instruct"),
        ("取消任务", "cancel"),
    ] {
        let before = core.workflow(&pending_id).await.unwrap();
        bot(
            &core,
            json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,
            "projectId":shop,"workflowId":pending_id,"text":text}),
        )
        .await
        .unwrap();
        let inbox = wait_bot(&core).await;
        let response = bot_reply(&inbox);
        let after = core.workflow(&pending_id).await.unwrap();
        if action == "cancel" {
            let decision = &response["decision"];
            assert_eq!(decision["id"], pending_id.as_str(), "{response}");
            assert_eq!(decision["version"], before.version);
            assert_eq!(decision["control"]["action"], action);
            assert_eq!(after, before);
            continue;
        }
        assert_eq!(
            response["routed"]["workflowId"],
            pending_id.as_str(),
            "{response}"
        );
        assert_eq!(response["routed"]["action"], action);
        assert_eq!(after.version, before.version + 1);
        assert_eq!(
            after.status,
            if action == "pause" {
                Status::Paused
            } else {
                Status::Active
            }
        );
        if action == "instruct" {
            assert_eq!(
                after.plan.nodes[0].instruction,
                format!("{}\n{text}", pending.plan.nodes[0].instruction)
            );
            assert_eq!(after.plan.nodes[1], pending.plan.nodes[1]);
        }
    }
    bot(
        &core,
        json!({"action":"reset","requestId":agent_domain::CommandId::new()}),
    )
    .await
    .unwrap();
    bot(
        &core,
        json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,
        "projectId":shop,"text":"独立对话"}),
    )
    .await
    .unwrap();
    assert_eq!(
        wait_bot(&core).await["items"][0]["data"]["response"]["text"],
        "新对话"
    );
    // Compare the same two required observations with fresh history for each strategy.
    for strategy in ["single", "fixed", "auto"] {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
        register(&core, store.as_ref(), Arc::new(Router(executor("fake")))).await;
        for provider in ["claude-code", "kimi"] {
            register(
                &core,
                store.as_ref(),
                Arc::new(FakeDriver::with_executor(executor(provider))),
            )
            .await;
        }
        let shop = directory_fixture(&core, dir.path()).await;
        let start = std::time::Instant::now();
        let send = json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":0,"projectId":shop,"text":strategy});
        bot(&core, send.clone()).await.unwrap();
        let inbox = wait_bot(&core).await;
        let answer = &inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["event"] == "bot.reply")
            .unwrap()["data"]["response"];
        let dispatch = &answer["dispatch"];
        let id = WorkflowId::parse(
            dispatch["id"]
                .as_str()
                .unwrap_or_else(|| panic!("{strategy}: {answer}")),
        )
        .unwrap();
        let plan: Plan = serde_json::from_value(dispatch["plan"].clone()).unwrap();
        core.start_workflow(&id, ActorRef::LocalUser, plan)
            .await
            .unwrap();
        bot(&core, send).await.unwrap();
        let done = finish(&core, &id).await;
        let mut reports = String::new();
        for node in &done.plan.nodes {
            reports.push_str(&core.workflow_report(&id, &node.id, 1).await.unwrap());
        }
        let passed = ["现有功能", "退款流程"]
            .iter()
            .filter(|term| reports.contains(**term))
            .count();
        let metrics = core
            .workflow_call(
                ActorRef::LocalUser,
                WorkflowCall::Metrics { id: id.clone() },
            )
            .await
            .unwrap();
        println!(
            "ORCHESTRATOR_REPLAY {}",
            json!({"strategy":strategy,"driver":"fixture","elapsedMs":start.elapsed().as_millis(),"coverage":passed,"criteria":2,"confirmations":1,"metrics":metrics})
        );
        assert_eq!(done.status, Status::Completed);
        assert_eq!(passed, 2);
        assert_eq!(metrics["automatic"], if strategy == "auto" { 2 } else { 0 });
        assert_eq!(metrics["approvals"], 0);
        assert_eq!(metrics["duplicates"], 0);
        assert_eq!(
            metrics["attempts"],
            if strategy == "single" { 1 } else { 2 }
        );
        assert_eq!(core.workflows(false).await.unwrap().len(), 1);
        store.rebuild_projections().unwrap();
        assert_eq!(done, core.workflow(&id).await.unwrap());
    }
}

async fn local_bot_driver(
    provider: &str,
    path: std::path::PathBuf,
    version: String,
    zcode_script: Option<std::path::PathBuf>,
) -> Arc<dyn driver_api::AgentDriver> {
    use driver_api::SessionResumeCapability;
    let ex = executor(provider);
    let id = ex.installation_id.as_deref().unwrap();
    match provider {
        "codex" => Arc::new(codex_driver::CodexDriver::new(&path, id.into(), version).unwrap()),
        "claude-code" => Arc::new(
            claude_driver::ClaudeDriver::new(
                provider,
                id,
                path,
                Some(version),
                SessionResumeCapability::Unknown,
            )
            .unwrap(),
        ),
        "antigravity" => Arc::new(
            antigravity_driver::AntigravityDriver::connect_ready(
                provider,
                id,
                path.into(),
                Some(version),
            )
            .await
            .unwrap(),
        ),
        "pi" => Arc::new(pi_driver::PiDriver::new(id, path, Some(version)).unwrap()),
        "zcode" => Arc::new(
            zcode_driver::ZcodeDriver::new(
                provider,
                id,
                zcode_driver::ZcodeLaunch {
                    app_binary: path,
                    cli_script: zcode_script.unwrap(),
                },
                Some(version),
                SessionResumeCapability::Unknown,
            )
            .unwrap(),
        ),
        _ => Arc::new(
            acp_driver::AcpDriver::new(
                provider,
                id,
                acp_driver::AcpLaunch {
                    executable: path.into(),
                    args: agent_registry::BUILTIN_MANIFESTS
                        .iter()
                        .map(|m| agent_registry::ProviderManifest::parse_toml(m).unwrap())
                        .find(|m| m.id.as_str() == provider)
                        .unwrap()
                        .discovery
                        .launch_args,
                },
                Some(version),
                SessionResumeCapability::Unknown,
            )
            .unwrap(),
        ),
    }
}

#[tokio::test]
#[ignore = "requires DOGCODES_BOT_PROVIDER, DOGCODES_BOT_BIN, DOGCODES_BOT_VERSION, and a signed-in local CLI"]
async fn bot_live_selected_runtime() {
    use serde_json::json;
    let provider = std::env::var("DOGCODES_BOT_PROVIDER").unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("DOGCODES_BOT_BIN").unwrap());
    let version = std::env::var("DOGCODES_BOT_VERSION").unwrap();
    let ex = executor(&provider);
    let driver = local_bot_driver(
        &provider,
        path,
        version,
        std::env::var_os("DOGCODES_ZCODE_SCRIPT").map(Into::into),
    )
    .await;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    register(&core, store.as_ref(), driver.clone()).await;
    let runtimes = bot(&core, json!({"action":"runtimes"})).await.unwrap();
    assert_eq!(runtimes["automatic"], json!(ex));
    let catalog = driver.model_catalog().await.unwrap();
    let id = std::env::var("DOGCODES_BOT_MODEL")
        .ok()
        .or(catalog.default_model)
        .or_else(|| catalog.models.first().map(|m| m.id.clone()))
        .expect("missing provider model catalog");
    let model = catalog.models.iter().find(|m| m.id == id).unwrap();
    let stream_test = std::env::var_os("DOGCODES_BOT_TEST_STREAM").is_some();
    let coverage_test = std::env::var("DOGCODES_BOT_TEST_COVERAGE").ok();
    let preferred_effort = if stream_test || coverage_test.is_some() {
        "high"
    } else {
        "low"
    };
    let effort = model
        .thinking_options
        .iter()
        .find(|o| o.id == preferred_effort)
        .or_else(|| model.thinking_options.first())
        .map(|e| e.id.as_str());
    eprintln!("Testing {provider} {} {effort:?}", model.id);
    let profile = json!({"name":"Milo","persona":"concise","systemPrompt":"The test marker is PLUM-7321. When asked for it, reply with the exact marker.","executor":ex,"model":id,"thinking":effort,"learn":false,"recall":false});
    let saved = bot(
        &core,
        json!({"action":"save","version":0,"profile":profile}),
    )
    .await
    .unwrap();
    assert_eq!(saved["profile"], profile);
    if std::env::var_os("DOGCODES_BOT_SETUP_ONLY").is_some() {
        let dir = tempfile::tempdir().unwrap();
        let isolated = driver.orchestrator_driver().unwrap().unwrap_or(driver);
        let handle = isolated
            .create_orchestrator_session(
                dir.path().to_str().unwrap(),
                Some(&id),
                effort,
                "Private text only",
            )
            .await
            .unwrap();
        isolated.shutdown(handle).await.unwrap();
        return;
    }
    if let Some(case) = coverage_test {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("DogCodes");
        std::fs::create_dir(&root).unwrap();
        let readme = std::process::Command::new("git")
            .args(["show", "45f8836c:README.md"])
            .output()
            .unwrap();
        assert!(readme.status.success());
        std::fs::write(root.join("README.md"), readme.stdout).unwrap();
        for platform in ["desktop", "mobile"] {
            let src = root.join(format!("apps/{platform}/src/features"));
            std::fs::create_dir_all(&src).unwrap();
            for i in 0..220 {
                std::fs::write(src.join(format!("conversation_history_view_{i}.ts")), "").unwrap();
            }
            std::fs::write(
                root.join(format!("apps/{platform}/README.md")),
                if platform == "mobile" {
                    "Mobile supports chat and approval. Coverage label OAK-735. No terminal."
                } else {
                    "Desktop supports chat, approval and terminal."
                },
            )
            .unwrap();
        }
        let mut markers = vec![];
        if case == "deep" {
            for i in 1..=12 {
                let id = ProjectId::new();
                let marker = format!("batch-{}", &id.as_str()[id.as_str().len() - 7..]);
                std::fs::write(root.join(format!("check-{i}.md")), &marker).unwrap();
                markers.push(marker);
            }
        }
        core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
            RegisterProject {
                target_id: None,
                additional_directories: vec![],
                project_id: ProjectId::new(),
                display_name: "DogCodes".into(),
                path: root.to_str().unwrap().into(),
            },
        )))
        .await
        .unwrap();
        let natural = case == "natural";
        let question = if case == "deep" {
            "请在 DogCodes 项目按顺序逐个读取 check-1.md 到 check-12.md，每个文件单独调用一次 inspect_project。只按顺序列出文件中的 12 个批次号，不派发任务。"
        } else if natural {
            "手机端的功能现在涵盖了pc端的哪些"
        } else {
            "手机端的功能现在涵盖了pc端的哪些？请用 inspect_project 读取 DogCodes 的根目录以及 apps/mobile/README.md 和 apps/desktop/README.md，注明手机端的覆盖代号。"
        };
        bot(&core, json!({"action":"send","version":1,"requestId":agent_domain::CommandId::new(),"text":question})).await.unwrap();
        let page = wait_bot_for(&core, 300).await;
        let reply = &page["items"][0]["data"]["response"];
        eprintln!(
            "tools={} error={} recovered={}",
            reply["planningTools"], reply["error"], reply["recovered"]
        );
        let text = reply["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
        if case == "deep" {
            let reads = reply["planningTools"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|name| **name == "inspect_project")
                .count();
            assert!(reads >= markers.len(), "{reply}");
            let mut rest = text;
            for marker in &markers {
                rest = rest
                    .split_once(marker)
                    .unwrap_or_else(|| panic!("{reply}"))
                    .1;
            }
            eprintln!(
                "Verified {} distinct markers in order across {reads} calls.",
                markers.len()
            );
        } else if natural {
            eprintln!("Answer: {}", text.chars().take(240).collect::<String>());
            assert!(
                text.contains("审批") || text.contains("批准") || text.contains("权限"),
                "{reply}"
            );
        } else {
            assert!(text.contains("OAK-735"), "{reply}");
        }
        if case == "interrupted" {
            assert_eq!(reply["recovered"], true);
            assert_eq!(reply["inferences"], 2);
        }
        assert!(core.bootstrap().await.unwrap().tasks.is_empty());
        return;
    }
    if stream_test {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for (name, description) in [
            (
                "rain-desktop",
                "RAIN-724: a weather notebook for gardeners. Charts daily rainfall.",
            ),
            (
                "rain-app",
                "A phone app that reminds gardeners to water seedlings.",
            ),
            (
                "rain-server",
                "A service that syncs rainfall records and computes monthly totals.",
            ),
        ] {
            let path = dir.path().join(name);
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("README.md"), description).unwrap();
            paths.push(path.display().to_string());
        }
        let request = agent_domain::CommandId::new();
        let text = format!(
            "{} 这个项目是做什么的？请读取三个目录中的 README.md，列出桌面端项目代号，再用三段文字分别说明三个使用场景。",
            paths.join("\n")
        );
        bot(
            &core,
            json!({"action":"send","version":1,"requestId":request,"text":text}),
        )
        .await
        .unwrap();
        let started = std::time::Instant::now();
        let mut previews = Vec::new();
        let mut inspecting = false;
        let inbox = loop {
            let page = bot(&core, json!({"action":"inbox"})).await.unwrap();
            if page["pending"] == false {
                break page;
            }
            if !inspecting && page["stream"]["tool"] == "inspect_project" {
                inspecting = true;
                eprintln!("inspecting at {:?}", started.elapsed());
            }
            if let Some(text) = page["stream"]["text"].as_str().filter(|s| !s.is_empty()) {
                assert_eq!(page["stream"]["requestId"], json!(request));
                assert_eq!(page["stream"]["orchestrator"], provider);
                if previews.last().map(String::as_str) != Some(text) {
                    if previews.is_empty() {
                        eprintln!("first preview at {:?}", started.elapsed());
                    }
                    previews.push(text.to_owned());
                }
            }
            assert!(started.elapsed().as_secs() < 180);
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        };
        assert!(inbox.get("stream").is_none());
        let reply = &inbox["items"][0]["data"]["response"];
        let text = reply["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
        let prefixes = previews
            .iter()
            .filter(|s| s.len() < text.len() && text.starts_with(s.as_str()))
            .count();
        eprintln!(
            "finished at {:?}, {prefixes} distinct partial answers, {} characters",
            started.elapsed(),
            text.chars().count()
        );
        assert!(
            inspecting && text.contains("RAIN-724") && prefixes >= 2,
            "{reply}"
        );
        return;
    }
    if std::env::var_os("DOGCODES_BOT_TEST_CHAT").is_some() {
        for text in ["你好", "调用 list_agents 查询可用的 Agent，告诉我结果。"] {
            bot(&core, json!({"action":"send","version":1,"requestId":agent_domain::CommandId::new(),"text":text})).await.unwrap();
            let inbox = wait_bot(&core).await;
            let reply = &inbox["items"][0]["data"]["response"];
            assert_eq!(reply["orchestrator"], provider, "{reply}");
            assert!(
                reply["text"].as_str().is_some_and(
                    |t| !t.trim().is_empty() && !t.contains("failed to construct executor")
                ),
                "{reply}"
            );
            if text != "你好" {
                assert!(
                    reply["planningTools"]
                        .as_array()
                        .is_some_and(|calls| calls.contains(&json!("list_agents"))),
                    "{reply}"
                );
            }
            eprintln!("{text} => {}", reply["text"]);
        }
        assert!(core.bootstrap().await.unwrap().tasks.is_empty());
        return;
    }
    if std::env::var_os("DOGCODES_BOT_TEST_DISPATCH").is_some() {
        let root = tempfile::tempdir().unwrap();
        let project = directory_fixture(&core, root.path()).await;
        let workers =
            ["claude-code", "kimi"].map(|name| Arc::new(FakeDriver::with_executor(executor(name))));
        for worker in &workers {
            register(&core, store.as_ref(), worker.clone()).await;
        }
        bot(
            &core,
            json!({
                "action":"send","version":1,"requestId":agent_domain::CommandId::new(),
                "text":"波波虾的功能还有什么不完善的，claude和kimi都看一下"
            }),
        )
        .await
        .unwrap();
        let inbox = wait_bot(&core).await;
        let reply = &inbox["items"][0]["data"]["response"];
        assert_eq!(reply["orchestrator"], provider, "{reply}");
        let plan = &reply["dispatch"]["plan"];
        assert_eq!(plan["projectId"], project.as_str(), "{reply}");
        let mut agents = plan["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| {
                assert!(
                    node["inputs"].as_array().is_none_or(Vec::is_empty),
                    "{node}"
                );
                node["executor"]["providerId"].as_str().unwrap()
            })
            .collect::<Vec<_>>();
        agents.sort_unstable();
        assert_eq!(agents, ["claude-code", "kimi"]);
        for worker in workers {
            assert!(worker.received_requests().await.is_empty());
        }
        assert!(core.workflows(false).await.unwrap().is_empty());
        return;
    }
    bot(&core,json!({"action":"send","version":1,"requestId":agent_domain::CommandId::new(),"text":"What is the test marker? Reply with the marker alone. Do not use any tools."})).await.unwrap();
    let inbox = wait_bot(&core).await;
    let reply = &inbox["items"][0]["data"]["response"];
    assert_eq!(reply["orchestrator"], provider, "{reply}");
    assert!(
        reply["text"]
            .as_str()
            .is_some_and(|s| s.contains("PLUM-7321")),
        "{reply}"
    );
    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
}

#[tokio::test]
async fn bot_runtime_switch_preserves_context_and_rejects_stale_or_unavailable_selections() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runtime.db");
    let store = Arc::new(SqliteStore::open(&path).unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    let claude = executor("claude-code");
    let codex = executor("codex");
    let worker = executor("antigravity");
    for ex in [&codex, &worker, &claude] {
        register(&core, store.as_ref(), Arc::new(InventoryDriver(ex.clone()))).await;
    }
    let runtimes = bot(&core, json!({"action":"runtimes"})).await.unwrap();
    assert_eq!(runtimes["automatic"], json!(claude));
    assert_eq!(runtimes["choices"].as_array().unwrap().len(), 2);
    let save = |version: u64, ex: &agent_domain::ExecutorRef, id: &str, effort: &str| {
        json!({"action":"save","version":version,"profile":{
           "name":"Milo","persona":"concise","systemPrompt":"PLUM-7321","executor":ex,"model":id,"thinking":effort,"learn":false,"recall":true
        }})
    };
    for invalid in [
        save(0, &worker, "generic", "low"),
        save(0, &codex, "generic", "max"),
        save(0, &codex, "locked", "low"),
        save(0, &codex, "removed", "low"),
    ] {
        assert!(bot(&core, invalid).await.is_err());
    }
    let send = |version: u64| json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,"text":"hello"});
    for (i, ex) in [&claude, &codex].into_iter().enumerate() {
        let version = i as u64;
        bot(&core, save(version, ex, "generic", "low"))
            .await
            .unwrap();
        assert!(bot(&core, send(version)).await.is_err());
        bot(&core, send(version + 1)).await.unwrap();
        let inbox = wait_bot(&core).await;
        assert_eq!(
            inbox["items"][0]["data"]["response"]["orchestrator"],
            ex.provider_id.as_str(),
            "{inbox}"
        );
    }
    let mut cmd = CommandEnvelope::local(CoreCommand::SetAgentPreferences(
        agent_protocol::AgentPreferences {
            order: vec![],
            disabled: vec!["codex".into()],
        },
    ));
    cmd.expected_stream_version = Some(0);
    core.execute(cmd).await.unwrap();
    assert_eq!(
        bot(&core, json!({"action":"runtimes"})).await.unwrap()["choices"],
        json!([claude])
    );
    bot(&core, send(2)).await.unwrap();
    let inbox = wait_bot(&core).await;
    assert_eq!(
        inbox["items"][0]["data"]["response"]["error"],
        "runtime_unavailable"
    );
    let reopened = Arc::new(Core::new(Arc::new(SqliteStore::open(path).unwrap())));
    let saved = bot(&reopened, json!({"action":"profile"})).await.unwrap();
    assert_eq!(
        saved["profile"],
        save(2, &codex, "generic", "low")["profile"]
    );
    assert_eq!(wait_bot(&reopened).await["items"], inbox["items"]);
}

mod attachments;
mod delivery;
#[cfg(unix)]
mod orchestrators;

#[tokio::test]
async fn workflow_grants_only_the_confirmed_nodes_devices() {
    use agent_protocol::workflow::Device;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let exe = std::env::current_exe().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(exe.clone())
            .with_computer_use(exe.clone(), exe, temp.path().into()),
    );
    let driver = Arc::new(FakeDriver::with_executor(executor("fake")));
    register(&core, store.as_ref(), driver.clone()).await;
    let mut plan = test_plan(&core, temp.path().to_str().unwrap()).await;
    plan.nodes[0].devices.insert(Device::Phone);
    plan.nodes[1].devices.insert(Device::Computer);
    let id = WorkflowId::new();
    assert!(
        core.start_workflow(
            &id,
            ActorRef::PairedDevice(agent_domain::DeviceId::new()),
            plan.clone()
        )
        .await
        .is_err()
    );
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    let w = finish(&core, &id).await;
    assert_eq!(w.status, Status::Completed, "{w:?}");
    let prompts = driver.received_requests().await;
    assert_eq!(prompts.len(), 4);
    for id in ["a", "b", "c"] {
        let prompt = &prompts
            .iter()
            .find(|r| r.prompt.contains(&format!("内容-{id}")) && !r.prompt.contains("内容-judge"))
            .unwrap()
            .prompt;
        assert_eq!(prompt.contains("device_list"), id == "a");
        assert_eq!(prompt.contains("dogcodes_cu_"), id == "b");
        assert!(!prompt.contains("dogcodes_browser"));
    }
    let mut missing = w.plan.clone();
    missing.nodes[0].devices.insert(Device::Browser);
    assert!(
        core.start_workflow(&WorkflowId::new(), ActorRef::LocalUser, missing)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn workflow_does_not_dispatch_when_a_granted_device_is_disabled() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let exe = std::env::current_exe().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let core =
        Arc::new(Core::new(store.clone()).with_computer_use(exe.clone(), exe, temp.path().into()));
    let driver = Arc::new(FakeDriver::with_executor(executor("fake")));
    register(&core, store.as_ref(), driver.clone()).await;
    let mut plan = test_plan(&core, temp.path().to_str().unwrap()).await;
    plan.nodes.truncate(1);
    plan.deliverable = "a".into();
    plan.max_attempts = 1;
    plan.nodes[0]
        .devices
        .insert(agent_protocol::workflow::Device::Computer);
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    core.computer_use_control(serde_json::json!({"type":"set","enabled":false}))
        .await
        .unwrap();
    assert!(
        core.start_workflow(&WorkflowId::new(), ActorRef::LocalUser, plan)
            .await
            .is_err()
    );
    let w = finish(&core, &id).await;
    assert_eq!(w.status, Status::NeedsAttention);
    assert!(driver.received_requests().await.is_empty());
}

#[tokio::test]
async fn bot_completion_is_recovered_once_and_cancelled_work_never_wakes() {
    use agent_core::{AppendRequest, CoreRepository};
    use agent_protocol::{NewEvent, StreamRef, StreamType};
    use serde_json::json;
    use sha2::{Digest, Sha256};
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, plan) = setup(&store).await;
    let hash = hex::encode(Sha256::digest(json!(plan).to_string().as_bytes()));
    for cancel in [true, false] {
        let id = WorkflowId::new();
        let w = core
            .start_workflow(&id, ActorRef::LocalUser, plan.clone())
            .await
            .unwrap();
        if cancel {
            core.control_workflow(&id, w.version, Control::Cancel)
                .await
                .unwrap();
        } else {
            assert_eq!(finish(&core, &id).await.status, Status::Completed);
        }
        // A stale profile must consume the return without sending any
        // reports to a new provider, even after a restart.
        store
            .append(AppendRequest {
                command_id: agent_domain::CommandId::new(),
                idempotency_key: format!("fixture-{id}"),
                request_fingerprint: None,
                expected_stream_version: None,
                artifacts: vec![],
                events: vec![NewEvent::hub(
                    StreamRef {
                        stream_type: StreamType::System,
                        stream_id: "global-bot-chat".into(),
                    },
                    "bot.reply",
                    json!({"profileVersion":42,"response":{"wake":{"id":id,"plan":hash}}}),
                )],
            })
            .await
            .unwrap();
    }
    store.rebuild_projections().unwrap();
    assert_eq!(store.pending_bot_returns().await.unwrap().len(), 1);
    let reopened = Arc::new(Core::new(store.clone()));
    reopened.reconcile_workflows().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while !store.pending_bot_returns().await.unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    store.rebuild_projections().unwrap();
    assert!(store.pending_bot_returns().await.unwrap().is_empty());
    let inbox = wait_bot(&reopened).await;
    let rows = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["event"] == "bot.summary")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    assert!(rows[0]["data"]["text"].is_null());
}

mod questions;

#[tokio::test]
async fn workflow_dispatch_gate_and_subscriptions() {
    use agent_core::workflow::WorkflowCall;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, mut plan) = setup(&store).await;
    let source = WorkflowId::new();
    let downstream = WorkflowId::new();
    let local = ActorRef::LocalUser;
    let gate = |paused, version| WorkflowCall::DispatchGate {
        paused: Some(paused),
        version: Some(version),
    };
    core.workflow_call(local.clone(), gate(true, 0))
        .await
        .unwrap();
    core.workflow_call(local.clone(), gate(true, 0))
        .await
        .unwrap();
    assert!(
        core.workflow_call(local.clone(), gate(false, 0))
            .await
            .is_err()
    );
    let reopened = Arc::new(Core::new(store.clone()));
    assert_eq!(
        reopened
            .workflow_call(
                local.clone(),
                WorkflowCall::DispatchGate {
                    paused: None,
                    version: None
                }
            )
            .await
            .unwrap()["paused"],
        true
    );
    core.start_workflow(&source, local.clone(), plan.clone())
        .await
        .unwrap();
    let mut other = plan.clone();
    other.bot_id = Some("other".into());
    let sibling = WorkflowId::new();
    core.start_workflow(&sibling, local.clone(), other)
        .await
        .unwrap();
    plan.upstream.push(agent_protocol::workflow::Subscription {
        source: source.clone(),
        project: plan.project_id.clone(),
        revision: 1,
        node: plan.deliverable.clone(),
        condition: "inspect evidence".into(),
    });
    let mut bad = plan.clone();
    bad.bot_id = Some("other".into());
    assert!(
        core.start_workflow(&downstream, local.clone(), bad)
            .await
            .is_err()
    );
    let mut bad = plan.clone();
    bad.upstream[0].source = downstream.clone();
    assert!(
        core.start_workflow(&downstream, local.clone(), bad)
            .await
            .is_err()
    );
    core.start_workflow(&downstream, local.clone(), plan.clone())
        .await
        .unwrap();
    let stop = WorkflowId::new();
    core.start_workflow(&stop, local.clone(), plan)
        .await
        .unwrap();
    core.control_workflow(&stop, 1, Control::Cancel)
        .await
        .unwrap();
    core.reconcile_workflows().await.unwrap();
    assert!(!core.workflow(&sibling).await.unwrap().attempts.is_empty());
    assert!(core.workflow(&source).await.unwrap().attempts.is_empty());
    core.workflow_call(local, gate(false, 1)).await.unwrap();
    let w = finish(&core, &downstream).await;
    assert_eq!(w.status, Status::Completed);
    assert_eq!(w.accepted_inputs.len(), 1);
    assert!(w.attempts.values().all(|attempts| attempts.len() == 1));
    assert_eq!(
        core.workflow(&stop).await.unwrap().status,
        Status::Cancelled
    );
}

#[tokio::test]
async fn workflow_continuation_reuses_one_task_and_keeps_both_reports() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, mut plan) = setup(&store).await;
    plan.nodes.truncate(1);
    plan.deliverable = "a".into();
    let first = WorkflowId::new();
    core.start_workflow(&first, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    let old = finish(&core, &first).await;
    let parent = old.current("a").unwrap();
    let second = WorkflowId::new();
    plan.parent_task_id = Some(parent.task_id.clone());
    let key = format!("resume_{first}");
    plan.nodes[0].id = key.clone();
    plan.nodes[0].kind = NodeKind::Research;
    plan.nodes[0].instruction = "follow up".into();
    plan.deliverable = key.clone();
    core.start_workflow(&second, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    assert!(
        core.start_workflow(&WorkflowId::new(), ActorRef::LocalUser, plan)
            .await
            .is_err()
    );
    let next = finish(&core, &second).await;
    assert_eq!(next.status, Status::Completed, "{next:?}");
    let current = next.current(&key).unwrap();
    assert_eq!(current.task_id, parent.task_id);
    assert_ne!(current.binding, parent.binding);
    assert_eq!(driver.received_requests().await.len(), 2);
    store.rebuild_projections().unwrap();
    assert_eq!(core.bootstrap().await.unwrap().tasks.len(), 1);
    assert!(core.bootstrap().await.unwrap().tasks[0].workflow_child);
    assert_eq!(core.workflow(&first).await.unwrap(), old);
    assert_eq!(core.workflow(&second).await.unwrap(), next);
    assert!(
        core.workflow_report(&second, &key, 1)
            .await
            .unwrap()
            .contains("follow up")
    );
}

#[tokio::test]
async fn bot_turn_index_pairs_parallel_replies_across_resumes() {
    use agent_core::CoreRepository;
    use serde_json::json;
    let store = SqliteStore::open_in_memory().unwrap();
    let stream = agent_protocol::StreamRef {
        stream_type: agent_protocol::StreamType::System,
        stream_id: "global-bot-chat".into(),
    };
    let events = [
        ("bot.user", json!({"requestId":"a","text":"one"})),
        ("bot.user", json!({"requestId":"b","text":"two"})),
        (
            "bot.reply",
            json!({"requestId":"b","response":{"text":"second"}}),
        ),
        ("bot.reset", json!({})),
        ("bot.user", json!({"requestId":"c","text":"other"})),
        ("bot.reset", json!({"resume":0})),
        (
            "bot.reply",
            json!({"requestId":"a","response":{"text":"first"}}),
        ),
        ("bot.user", json!({"requestId":"d","text":"x".repeat(300)})),
    ];
    store
        .append(agent_core::AppendRequest {
            request_fingerprint: None,
            command_id: agent_domain::CommandId::new(),
            idempotency_key: "turn-index".into(),
            expected_stream_version: None,
            artifacts: vec![],
            events: events
                .into_iter()
                .map(|(name, data)| agent_protocol::NewEvent::hub(stream.clone(), name, data))
                .collect(),
        })
        .await
        .unwrap();
    let turns = store.bot_turn_index(None, 0).await.unwrap();
    assert_eq!(turns.len(), 3);
    assert_eq!(turns[0]["answer"], "first");
    assert_eq!(turns[1]["answer"], "second");
    assert_eq!(turns[2]["question"].as_str().unwrap().len(), 240);
    assert!(
        store
            .bot_turn_index(Some("other"), 0)
            .await
            .unwrap()
            .is_empty()
    );
}
