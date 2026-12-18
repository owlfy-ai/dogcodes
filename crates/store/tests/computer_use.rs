#[path = "support/installations.rs"]
mod installations;
use agent_core::Core;
use agent_domain::{ExecutorRef, ProjectId, TaskId};
use agent_protocol::{CommandEnvelope, CoreCommand, CreateTask, RegisterProject, SubmitTurn};
use agent_store::SqliteStore;
use driver_api::{
    AgentDriver, AppMcp, DriverError, DriverEvent, DriverEventStream, PromptRequest, SessionHandle,
    SessionRequest,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

fn assert_capture_response(response: &Value) {
    let content = response["result"]["content"].as_array().unwrap();
    let image = content.iter().find(|item| item["type"] == "image").unwrap();
    assert_eq!(image["mimeType"], "image/png");
    assert_eq!(
        image["data"],
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a1XcAAAAASUVORK5CYII="
    );
    assert!(content.iter().any(|item| {
        item["text"]
            .as_str()
            .is_some_and(|text| text.contains("fixture:1"))
    }));
}

struct Waiting {
    executor: ExecutorRef,
    servers: Mutex<Vec<AppMcp>>,
    sink: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Result<DriverEvent, DriverError>>>>,
}
#[async_trait::async_trait]
impl AgentDriver for Waiting {
    fn executor(&self) -> &ExecutorRef {
        &self.executor
    }
    fn driver_version(&self) -> &'static str {
        "fixture"
    }
    async fn create_session(&self, request: SessionRequest) -> Result<SessionHandle, DriverError> {
        *self.servers.lock().unwrap() = request.app_mcps;
        Ok(SessionHandle::new(TaskId::new().to_string()))
    }
    async fn prompt(
        &self,
        _: &SessionHandle,
        request: PromptRequest,
    ) -> Result<DriverEventStream, DriverError> {
        assert_eq!(
            request.prompt.contains("computer use enabled"),
            self.servers.lock().unwrap().iter().any(AppMcp::is_computer)
        );
        for computer in self
            .servers
            .lock()
            .unwrap()
            .iter()
            .filter(|server| server.is_computer())
        {
            assert!(request.prompt.contains(&format!(
                "Current computer-use MCP server: {}.",
                computer.name
            )));
        }
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        *self.sink.lock().unwrap() = Some(tx);
        Ok(Box::pin(futures::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|event| (event, rx))
        })))
    }
    async fn shutdown(&self, _: SessionHandle) -> Result<(), DriverError> {
        Ok(())
    }
    async fn interrupt(&self, _: &SessionHandle) -> Result<(), DriverError> {
        Ok(())
    }
}
async fn query(server: &AppMcp, id: u64, name: &str, args: Value) -> Value {
    let mut socket = tokio::net::TcpStream::connect(&server.args[1])
        .await
        .unwrap();
    let request = json!({"token":server.args[2],"client":"fixture","request":{"id":id,"method":if name=="catalog"{"tools/list"}else{"tools/call"},"params":{"name":name,"arguments":args}}});
    socket
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();
    let mut line = String::new();
    tokio::io::BufReader::new(socket)
        .read_line(&mut line)
        .await
        .unwrap();
    serde_json::from_str(&line).unwrap()
}
async fn wait(mut check: impl FnMut() -> bool) {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !check() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn computer_tool_identity_survives_restart_and_migrates_old_history_without_reusing_tokens() {
    use agent_core::{AppendRequest, CoreRepository};
    use agent_domain::{CommandId, TurnId};
    use agent_protocol::{NewEvent, StreamRef, StreamType};
    for migrate in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SqliteStore::open(dir.path().join("restart.db")).unwrap());
        let task = TaskId::new();
        let mut previous: Option<AppMcp> = None;
        for generation in 0..2 {
            let core = Arc::new(Core::new(store.clone()).with_computer_use(
                std::env::current_exe().unwrap(),
                env!("CARGO_BIN_EXE_computer-use-mcp-fixture").into(),
                dir.path().join("driver"),
            ));
            let driver = Arc::new(Waiting {
                executor: installations::executor("codex"),
                servers: Mutex::new(vec![]),
                sink: Mutex::new(None),
            });
            installations::register(&core, store.as_ref(), driver.clone()).await;
            if generation == 0 {
                let project = ProjectId::new();
                core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
                    RegisterProject {
                        target_id: None,
                        project_id: project.clone(),
                        display_name: "restart".into(),
                        path: dir.path().to_string_lossy().into_owned(),
                        additional_directories: vec![],
                    },
                )))
                .await
                .unwrap();
                core.execute(CommandEnvelope::local(CoreCommand::CreateTask(
                    CreateTask {
                        task_id: task.clone(),
                        project_id: project,
                        title: "restart".into(),
                        preferred_executor: driver.executor.clone(),
                    },
                )))
                .await
                .unwrap();
                if migrate {
                    store.append(AppendRequest { request_fingerprint: None, command_id: CommandId::new(), idempotency_key: "legacy-tool".into(),
                        expected_stream_version: None, artifacts: vec![], events: vec![NewEvent::hub(
                            StreamRef { stream_type: StreamType::Task, stream_id: task.to_string() }, "activity.updated",
                            json!({"taskId":task,"turnId":TurnId::new(),"itemId":"legacy-tool", "data":{"type":"tool","name":"mcp__dogcodes_cu_c04b722635ff__list_windows","status":"completed"}}),
                        )] }).await.unwrap();
                }
            }
            let mut command = CommandEnvelope::local(CoreCommand::SubmitTurn(SubmitTurn {
                task_id: task.clone(),
                prompt: "observe".into(),
                executor_override: None,
                model: None,
                thinking: None,
                permission_mode: None,
                review_fix: None,
                attachments: vec![],
            }));
            command.expected_stream_version = Some(
                core.bootstrap()
                    .await
                    .unwrap()
                    .tasks
                    .iter()
                    .find(|item| item.task_id == task)
                    .unwrap()
                    .stream_version,
            );
            core.execute(command).await.unwrap();
            wait(|| driver.sink.lock().unwrap().is_some()).await;
            let computer = driver
                .servers
                .lock()
                .unwrap()
                .iter()
                .find(|server| server.is_computer())
                .unwrap()
                .clone();
            if migrate {
                assert_eq!(computer.name, "dogcodes_cu_c04b722635ff");
            }
            if let Some(old) = &previous {
                assert_eq!(computer.name, old.name);
                assert_ne!(computer.args[2], old.args[2]);
                let mut stale = computer.clone();
                stale.args[2] = old.args[2].clone();
                assert!(query(&stale, 1, "catalog", json!({})).await["error"].is_string());
            }
            assert_capture_response(&query(&computer, 2, "get_window_state", json!({})).await);
            driver
                .sink
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(Ok(DriverEvent::TurnCompleted {
                    summary: "done".into(),
                }))
                .unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                while !core.bootstrap().await.unwrap().active_runs.is_empty() {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            previous = Some(computer);
        }
        let bound = store
            .task_events_of_types(
                &task,
                0,
                store.event_head().await.unwrap(),
                &["computer_use.namespace_bound"],
                10,
            )
            .await
            .unwrap();
        assert_eq!(bound.len(), 1);
    }
}

#[tokio::test]
async fn global_default_preserves_images_deduplicates_actions_and_preempts_in_flight_work() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("driver");
    let store = Arc::new(SqliteStore::open(dir.path().join("test.db")).unwrap());
    let core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(std::env::current_exe().unwrap())
            .with_computer_use(
                std::env::current_exe().unwrap(),
                env!("CARGO_BIN_EXE_computer-use-mcp-fixture").into(),
                home.clone(),
            )
            .with_computer_use_notice(),
    );
    let driver = Arc::new(Waiting {
        executor: installations::executor("codex"),
        servers: Mutex::new(vec![]),
        sink: Mutex::new(None),
    });
    installations::register(&core, store.as_ref(), driver.clone()).await;
    let project = ProjectId::new();
    let task = TaskId::new();
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            target_id: None,
            project_id: project.clone(),
            display_name: "fixture".into(),
            path: dir.path().to_string_lossy().into_owned(),
            additional_directories: vec![],
        },
    )))
    .await
    .unwrap();
    core.execute(CommandEnvelope::local(CoreCommand::CreateTask(
        CreateTask {
            task_id: task.clone(),
            project_id: project.clone(),
            title: "fixture".into(),
            preferred_executor: driver.executor.clone(),
        },
    )))
    .await
    .unwrap();
    assert_eq!(
        core.computer_use_control(json!({"type":"status"}))
            .await
            .unwrap()["enabled"],
        true
    );
    core.computer_use_control(json!({"type":"set","enabled":false}))
        .await
        .unwrap();
    let reopened = Core::new(store.clone()).with_computer_use(
        std::env::current_exe().unwrap(),
        env!("CARGO_BIN_EXE_computer-use-mcp-fixture").into(),
        home.clone(),
    );
    assert_eq!(
        reopened
            .computer_use_control(json!({"type":"status"}))
            .await
            .unwrap()["enabled"],
        false
    );
    core.computer_use_control(json!({"type":"set","enabled":true}))
        .await
        .unwrap();
    let mut command = CommandEnvelope::local(CoreCommand::SubmitTurn(SubmitTurn {
        review_fix: None,
        attachments: vec![],
        permission_mode: None,
        thinking: None,
        model: None,
        task_id: task.clone(),
        prompt: "test".into(),
        executor_override: None,
    }));
    command.expected_stream_version = Some(core.bootstrap().await.unwrap().tasks[0].stream_version);
    core.execute(command).await.unwrap();
    wait(|| driver.sink.lock().unwrap().is_some()).await;
    let servers = driver.servers.lock().unwrap().clone();
    // The fixture configures history, phone and computer, but no browser program.
    assert_eq!(servers.len(), 3);
    assert!(servers.iter().any(|server| server.name == "dogcodes_phone"));
    let computer = servers
        .iter()
        .find(|server| server.is_computer())
        .unwrap()
        .clone();
    let catalog = query(&computer, 1, "catalog", json!({})).await;
    assert_eq!(catalog["result"]["tools"].as_array().unwrap().len(), 2);
    let state = query(&computer, 2, "get_window_state", json!({})).await;
    assert_capture_response(&state);
    let timeline = core.timeline(&task).await.unwrap();
    let audit = timeline
        .iter()
        .find(|item| item.kind == "computer_use")
        .expect("computer action in timeline");
    assert!(audit.turn_id.is_some());
    let details: Value = serde_json::from_str(&audit.text).unwrap();
    assert_eq!(details["tool"], "get_window_state");
    assert_eq!(details["imageCount"], 1);
    assert!(details.get("arguments").is_none());
    let first_sink = driver.sink.lock().unwrap().take().unwrap();
    let second = TaskId::new();
    core.execute(CommandEnvelope::local(CoreCommand::CreateTask(
        CreateTask {
            task_id: second.clone(),
            project_id: project,
            title: "Concurrent coding task".into(),
            preferred_executor: driver.executor.clone(),
        },
    )))
    .await
    .unwrap();
    let mut command = CommandEnvelope::local(CoreCommand::SubmitTurn(SubmitTurn {
        review_fix: None,
        attachments: vec![],
        permission_mode: None,
        thinking: None,
        model: None,
        task_id: second.clone(),
        prompt: "test".into(),
        executor_override: None,
    }));
    command.expected_stream_version = Some(
        core.bootstrap()
            .await
            .unwrap()
            .tasks
            .into_iter()
            .find(|task| task.task_id == second)
            .unwrap()
            .stream_version,
    );
    core.execute(command).await.unwrap();
    wait(|| driver.sink.lock().unwrap().is_some()).await;
    let second_computer = driver
        .servers
        .lock()
        .unwrap()
        .iter()
        .find(|server| server.is_computer())
        .unwrap()
        .clone();
    assert!(query(&second_computer, 1, "catalog", json!({})).await["result"]["tools"].is_array());
    assert!(
        query(&second_computer, 2, "get_window_state", json!({})).await["error"]
            .as_str()
            .unwrap()
            .contains("desktop_busy")
    );
    let second_sink = driver.sink.lock().unwrap().take().unwrap();
    let first = query(&computer, 3, "click", json!({})).await;
    assert_eq!(query(&computer, 3, "click", json!({})).await, first);
    assert_eq!(std::fs::read_to_string(home.join("effects")).unwrap(), "1");
    // Foreground input must not reach the driver before a matching painted notice.
    let foreground = {
        let computer = computer.clone();
        tokio::spawn(async move {
            query(
                &computer,
                90,
                "click",
                json!({"delivery_mode":"foreground"}),
            )
            .await
        })
    };
    let activity = core.subscribe_computer_use_activity();
    wait(|| activity.borrow().mode == agent_core::computer_use::ActivityMode::Foreground).await;
    assert!(activity.borrow().preparing);
    assert_eq!(std::fs::read_to_string(home.join("effects")).unwrap(), "1");
    assert_eq!(
        core.computer_use_activity(json!({"type":"presented","operationId":"stale"}))
            .await
            .unwrap()["accepted"],
        false
    );
    let operation = activity.borrow().operation_id.clone().unwrap();
    core.computer_use_activity(json!({"type":"presented","operationId":operation}))
        .await
        .unwrap();
    assert!(foreground.await.unwrap()["result"]["content"].is_array());
    assert_eq!(std::fs::read_to_string(home.join("effects")).unwrap(), "2");
    assert_eq!(
        activity.borrow().mode,
        agent_core::computer_use::ActivityMode::Idle
    );
    std::fs::remove_file(home.join("in-flight")).unwrap();
    let delayed = {
        let computer = computer.clone();
        tokio::spawn(async move { query(&computer, 4, "click", json!({"delay_ms":2500})).await })
    };
    wait(|| home.join("in-flight").exists()).await;
    let stopped = std::time::Instant::now();
    let manual = core.begin_computer_use_manual_input().await;
    assert!(stopped.elapsed() < std::time::Duration::from_secs(2));
    assert_eq!(
        activity.borrow().mode,
        agent_core::computer_use::ActivityMode::Idle
    );
    assert!(
        delayed.await.unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("cancelled")
    );
    assert!(query(&computer, 5, "click", json!({})).await["error"].is_string());
    assert_eq!(std::fs::read_to_string(home.join("effects")).unwrap(), "2");
    assert_eq!(
        core.computer_use_control(json!({"type":"status"}))
            .await
            .unwrap()["externalInput"],
        true
    );
    drop(manual);
    // A new observation resumes only when explicitly requested; the canceled
    // click was not replayed when the manual-input permit was released.
    let resumed = query(&computer, 6, "get_window_state", json!({})).await;
    assert_capture_response(&resumed);
    assert_eq!(std::fs::read_to_string(home.join("effects")).unwrap(), "2");
    std::fs::remove_file(home.join("in-flight")).unwrap();
    let delayed = {
        let computer = computer.clone();
        tokio::spawn(async move { query(&computer, 7, "click", json!({"delay_ms":2500})).await })
    };
    wait(|| home.join("in-flight").exists()).await;
    let stopped = std::time::Instant::now();
    core.computer_use_control(json!({"type":"set","enabled":false}))
        .await
        .unwrap();
    assert!(stopped.elapsed() < std::time::Duration::from_secs(2));
    assert!(
        delayed.await.unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("cancelled")
    );
    assert!(query(&computer, 8, "get_window_state", json!({})).await["error"].is_string());
    assert!(query(&second_computer, 3, "catalog", json!({})).await["error"].is_string());
    second_sink
        .send(Ok(DriverEvent::TurnCompleted {
            summary: "continued coding without desktop access".into(),
        }))
        .unwrap();
    drop(second_sink);
    first_sink
        .send(Ok(DriverEvent::TurnCompleted {
            summary: "done".into(),
        }))
        .unwrap();
    drop(first_sink);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while core
            .bootstrap()
            .await
            .unwrap()
            .tasks
            .iter()
            .any(|task| task.active_primary_run.is_some())
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(home.join("effects")).unwrap(), "2");
    // The same task drops the MCP on its next turn, and receives it again after
    // enabling globally. No per-task opt-in is involved in either transition.
    for enabled in [false, true] {
        core.computer_use_control(json!({"type":"set","enabled":enabled}))
            .await
            .unwrap();
        let mut command = CommandEnvelope::local(CoreCommand::SubmitTurn(SubmitTurn {
            review_fix: None,
            attachments: vec![],
            permission_mode: None,
            thinking: None,
            model: None,
            task_id: task.clone(),
            prompt: "test".into(),
            executor_override: None,
        }));
        command.expected_stream_version = Some(
            core.bootstrap()
                .await
                .unwrap()
                .tasks
                .iter()
                .find(|entry| entry.task_id == task)
                .unwrap()
                .stream_version,
        );
        core.execute(command).await.unwrap();
        wait(|| driver.sink.lock().unwrap().is_some()).await;
        let computer = driver
            .servers
            .lock()
            .unwrap()
            .iter()
            .find(|server| server.is_computer())
            .cloned();
        assert_eq!(computer.is_some(), enabled);
        if let Some(computer) = computer {
            assert_capture_response(&query(&computer, 100, "get_window_state", json!({})).await);
            let foreground = tokio::spawn({
                let computer = computer.clone();
                async move {
                    query(
                        &computer,
                        101,
                        "click",
                        json!({"delivery_mode":"foreground"}),
                    )
                    .await
                }
            });
            wait(|| activity.borrow().mode == agent_core::computer_use::ActivityMode::Foreground)
                .await;
            let operation = activity.borrow().operation_id.clone().unwrap();
            core.computer_use_activity(json!({"type":"stop","operationId":operation}))
                .await
                .unwrap();
            assert!(foreground.await.unwrap()["error"].is_string());
            // Escape stops this lease without changing the global preference.
            assert_eq!(
                core.computer_use_control(json!({"type":"status"}))
                    .await
                    .unwrap()["enabled"],
                true
            );
            assert!(query(&computer, 102, "click", json!({})).await["error"].is_string());
        }
        driver
            .sink
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(Ok(DriverEvent::TurnCompleted {
                summary: "done".into(),
            }))
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while core
                .bootstrap()
                .await
                .unwrap()
                .tasks
                .iter()
                .any(|entry| entry.active_primary_run.is_some())
            {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn global_preference_survives_reopen_without_any_task() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.db");
    {
        let core = Core::new(Arc::new(SqliteStore::open(&path).unwrap()));
        let status = core
            .computer_use_control(json!({"type":"status"}))
            .await
            .unwrap();
        assert_eq!(status["enabled"], true);
        assert_eq!(status["available"], false);
        core.computer_use_control(json!({"type":"set","enabled":false}))
            .await
            .unwrap();
    }
    let store = Arc::new(SqliteStore::open(path).unwrap());
    store.rebuild_projections().unwrap();
    let core = Core::new(store);
    assert_eq!(
        core.computer_use_control(json!({"type":"status"}))
            .await
            .unwrap()["enabled"],
        false
    );
    let events = core.sync_events(0, 10).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].stream.stream_id,
        agent_core::computer_use::SETTINGS_STREAM
    );
}

/// A form batch written the way the instructions teach: named targets, a
/// read-back before the submit click. The audit event keeps the call's shape
/// (counts and key names) and never a value.
#[tokio::test]
async fn form_batches_stop_before_submit_and_audit_only_their_shape() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(dir.path().join("form.db")).unwrap());
    let core = Arc::new(Core::new(store.clone()).with_computer_use(
        std::env::current_exe().unwrap(),
        env!("CARGO_BIN_EXE_computer-use-mcp-fixture").into(),
        dir.path().join("driver"),
    ));
    let driver = Arc::new(Waiting {
        executor: installations::executor("codex"),
        servers: Mutex::new(vec![]),
        sink: Mutex::new(None),
    });
    installations::register(&core, store.as_ref(), driver.clone()).await;
    let (project, task) = (ProjectId::new(), TaskId::new());
    core.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
        RegisterProject {
            target_id: None,
            project_id: project.clone(),
            display_name: "form".into(),
            path: dir.path().to_string_lossy().into_owned(),
            additional_directories: vec![],
        },
    )))
    .await
    .unwrap();
    core.execute(CommandEnvelope::local(CoreCommand::CreateTask(
        CreateTask {
            task_id: task.clone(),
            project_id: project,
            title: "form".into(),
            preferred_executor: driver.executor.clone(),
        },
    )))
    .await
    .unwrap();
    let mut command = CommandEnvelope::local(CoreCommand::SubmitTurn(SubmitTurn {
        review_fix: None,
        attachments: vec![],
        permission_mode: None,
        thinking: None,
        model: None,
        task_id: task.clone(),
        prompt: "fill".into(),
        executor_override: None,
    }));
    command.expected_stream_version = Some(core.bootstrap().await.unwrap().tasks[0].stream_version);
    core.execute(command).await.unwrap();
    wait(|| driver.sink.lock().unwrap().is_some()).await;
    let computer = driver
        .servers
        .lock()
        .unwrap()
        .iter()
        .find(|server| server.is_computer())
        .unwrap()
        .clone();
    let batch = |title: &str, name: &str| {
        json!({"app":"Form","observe":{},"steps":[
            {"set_value":{"role":"textfield","name":name,"value":title},
             "expect":[{"name":name,"value":title}]},
            {"click":{"role":"button","name":"Save"},"expect":[{"text":"Saved"}]}]})
    };
    // 1. Exact names win over substrings; the read-back holds; Save shows its receipt.
    let done = query(&computer, 1, "run_steps", batch("Quarterly plan", "Title")).await;
    let content = &done["result"]["structuredContent"];
    assert_eq!(content["ok"], true, "{done}");
    assert!(
        content["steps"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Commit unproven")
    );
    // 2. An app that ignores the write: the read-back fails and Save never runs.
    let dropped = query(&computer, 2, "run_steps", batch("!drop:Other", "Title")).await;
    let content = &dropped["result"]["structuredContent"];
    assert_eq!(dropped["result"]["isError"], true);
    assert_eq!(content["failed_step"], 0);
    assert_eq!(content["steps"].as_array().unwrap().len(), 1);
    assert_eq!(content["steps"][0]["phase"], "expect");
    // 3. A name matching several fields fails and lists candidates instead of guessing.
    let vague = query(&computer, 3, "run_steps", batch("x", "itle")).await;
    assert_eq!(
        vague["result"]["structuredContent"]["steps"][0]["code"],
        "ambiguous"
    );
    let timeline = core.timeline(&task).await.unwrap();
    let audits: Vec<(String, Value)> = timeline
        .iter()
        .filter(|item| item.kind == "computer_use")
        .map(|item| (item.text.clone(), serde_json::from_str(&item.text).unwrap()))
        .filter(|(_, details): &(String, Value)| details["tool"] == "run_steps")
        .collect();
    assert_eq!(audits.len(), 3);
    for (text, details) in &audits {
        let shape = &details["batch"];
        assert_eq!(shape["steps"], 2);
        assert_eq!(shape["named"], 2);
        assert_eq!(shape["tokened"], 0);
        assert_eq!(shape["expects"], 2);
        assert_eq!(shape["observe"], true);
        for secret in ["Quarterly plan", "!drop:Other", "Save"] {
            assert!(!text.contains(secret), "audit leaked {secret}");
        }
    }
    assert_eq!(audits[0].1["batch"]["verification"]["commit_unproven"], 1);
    assert!(!audits[0].1.to_string().contains("echoes an AXValue"));
    assert!(audits[0].1["batch"]["failedStep"].is_null());
    assert_eq!(audits[1].1["batch"]["failedStep"], 0);
    assert_eq!(audits[1].1["batch"]["failedPhase"], "expect");
    assert_eq!(audits[2].1["batch"]["failedCode"], "ambiguous");
}
