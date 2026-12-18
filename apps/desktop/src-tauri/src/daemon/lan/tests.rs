use super::*;
use agent_domain::{ExecutorRef, ProjectId, ProviderId, TaskId};
use agent_protocol::{CommandEnvelope, CoreCommand, CreateTask, RegisterProject};
use agent_store::SqliteStore;

struct Computer {
    core: Arc<Core>,
    lan: Lan,
    key: String,
    address: SocketAddrV4,
    _dir: tempfile::TempDir,
}
impl Computer {
    async fn boot(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let lan = Lan::new(dir.path().into());
        let core = Arc::new(Core::new(Arc::new(SqliteStore::open_in_memory().unwrap())));
        let identity = Identity::generate().unwrap();
        let key = hex::encode(identity.public);
        let shared = Arc::new(Shared {
            project_gate: lan.project_gate.clone(),
            core: core.clone(),
            directory: lan.directory.clone(),
            name: name.into(),
            identity,
            state: Mutex::new(State {
                config: Config {
                    identity: key.clone(),
                    ..Config::default()
                },
                pending: BTreeMap::new(),
                pair_error: None,
                chat_requests: BTreeMap::new(),
            }),
        });
        let runtime = Runtime::start(shared, Ipv4Addr::LOCALHOST).await.unwrap();
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, runtime.port);
        *lan.running.lock().await = Some(runtime);
        Self {
            core,
            lan,
            key,
            address,
            _dir: dir,
        }
    }
    async fn call(&self, args: Value) -> Value {
        self.lan.call(&self.core, args).await.unwrap()
    }
    async fn status(&self) -> Value {
        self.call(json!({"type":"status"})).await
    }
    async fn project(&self, title: &str) -> (ProjectId, TaskId) {
        let project_id = ProjectId::new();
        let task_id = TaskId::new();
        self.core
            .execute(CommandEnvelope::local(CoreCommand::RegisterProject(
                RegisterProject {
                    target_id: None,
                    project_id: project_id.clone(),
                    display_name: title.into(),
                    path: format!("/private/no-disclosure/{title}"),
                    additional_directories: vec![],
                },
            )))
            .await
            .unwrap();
        self.core
            .execute(CommandEnvelope::local(CoreCommand::CreateTask(
                CreateTask {
                    task_id: task_id.clone(),
                    project_id: project_id.clone(),
                    title: format!("task {title}"),
                    preferred_executor: ExecutorRef {
                        provider_id: ProviderId::parse("fake").unwrap(),
                        installation_id: None,
                        account_id: None,
                    },
                },
            )))
            .await
            .unwrap();
        (project_id, task_id)
    }
    async fn pair(&self, other: &Self) -> Value {
        self.call(json!({"type":"pair","address":other.address}))
            .await;
        let local = &self.status().await["pending"][0];
        let remote = &other.status().await["pending"][0];
        assert_eq!(local["code"], remote["code"]);
        assert_eq!(local["code"].as_str().unwrap().len(), 12);
        assert_eq!(remote["inbound"], true);
        assert_eq!(local["inbound"], false);
        assert_eq!(self.status().await["links"], json!([]));
        assert_eq!(
            self.lan
                .call(
                    &self.core,
                    json!({"type":"approve","mode":"all","id":local["id"]})
                )
                .await
                .unwrap_err(),
            "Invalid"
        );
        remote["id"].clone()
    }
    async fn connect(&self, other: &Self) {
        self.connect_with(other, "all").await;
    }
    async fn connect_with(&self, other: &Self, mode: &str) {
        let id = self.pair(other).await;
        other
            .call(json!({"type":"approve","mode":mode,"id":id}))
            .await;
        assert_eq!(
            other
                .lan
                .call(&other.core, json!({"type":"approve","mode":"all","id":id}))
                .await
                .unwrap_err(),
            "Expired"
        );
        timeout(Duration::from_secs(6), async {
            while self.status().await["links"][0]["key"] != other.key {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
    }
    async fn list(&self, other: &Self) -> Result<Value> {
        self.lan
            .execute(
                &self.core,
                Call::Catalog {
                    key: other.key.clone(),
                    offset: 0,
                },
            )
            .await
    }
    async fn read(&self, other: &Self, project: &ProjectId) -> Result<Value> {
        self.lan
            .execute(
                &self.core,
                Call::Read {
                    key: other.key.clone(),
                    project: project.as_str().into(),
                },
            )
            .await
    }
}

#[tokio::test]
async fn host_consent_alone_connects_and_lists_local_projects() {
    let a = Computer::boot("A").await;
    let b = Computer::boot("Windows").await;
    let (first, task) = b.project("first").await;
    let (second, other) = b.project("second").await;
    b.project(agent_domain::SCRATCH_PROJECT_NAME).await;
    assert_eq!(a.list(&b).await, Err(Error::Denied));
    a.connect(&b).await;
    let list = a.list(&b).await.unwrap();
    assert_eq!(list["Catalog"]["name"], "Windows");
    assert_eq!(list["Catalog"]["projects"].as_array().unwrap().len(), 2);
    assert!(!list.to_string().contains("no-disclosure"));
    assert!(!list.to_string().contains("task first"));
    let history = a
        .call(json!({"type":"history","key":b.key,"offset":0}))
        .await;
    let tasks = history["History"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().any(|t| t["title"] == "task first"));
    assert!(tasks.iter().any(|t| t["title"] == "task second"));
    assert_eq!(b.list(&a).await, Err(Error::Denied));
    let saved = std::fs::read_to_string(b.lan.directory.join("peers.json")).unwrap();
    assert!(
        serde_json::from_str::<Config>(&saved)
            .unwrap()
            .grants
            .contains_key(&a.key)
    );
    assert!(!saved.contains("private"));
    let (later, _) = b.project("added later").await;
    for project in [&first, &second, &later] {
        assert_eq!(a.read(&b, project).await.unwrap()["Project"]["chat"], true);
    }
    assert_eq!(b.status().await["requests"], json!([]));
    assert_eq!(
        a.list(&b).await.unwrap()["Catalog"]["projects"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let session =
        |id: &TaskId| json!({"type":"conversation","key":b.key,"project":first,"task":id});
    assert_eq!(
        a.call(session(&task)).await["Conversation"]["task"],
        json!(task)
    );
    assert_eq!(
        a.lan.call(&a.core, session(&other)).await.unwrap_err(),
        "Denied"
    );
    b.call(json!({"type":"revoke","key":a.key})).await;
    assert_eq!(a.list(&b).await, Err(Error::Denied));
    assert_eq!(a.read(&b, &first).await, Err(Error::Denied));
    a.call(json!({"type":"forget","key":b.key})).await;
    assert_eq!(a.status().await["links"], json!([]));
}

#[tokio::test]
async fn rejected_request_does_not_establish_a_connection() {
    let a = Computer::boot("A").await;
    let b = Computer::boot("B").await;
    let id = a.pair(&b).await;
    b.call(json!({"type":"reject","id":id})).await;
    timeout(Duration::from_secs(6), async {
        while a.status().await["pairError"] != "Rejected" {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(a.status().await["links"], json!([]));
    assert_eq!(b.status().await["grants"], json!([]));
}

#[tokio::test]
async fn expiry_wrong_key_and_disable_fail_closed() {
    let a = Computer::boot("A").await;
    let b = Computer::boot("B").await;
    b.project("local").await;
    let id = a.pair(&b).await;
    let host = b.lan.running.lock().await.as_ref().unwrap().shared.clone();
    host.state
        .lock()
        .await
        .pending
        .get_mut(id.as_str().unwrap())
        .unwrap()
        .expires = Instant::now();
    assert_eq!(
        b.lan
            .call(&b.core, json!({"type":"approve","mode":"all","id":id}))
            .await
            .unwrap_err(),
        "Expired"
    );
    assert_eq!(b.status().await["grants"], json!([]));
    let bad = Request::Read {
        project: "absent".into(),
        link: id.as_str().unwrap().into(),
    };
    let client = a.lan.running.lock().await.as_ref().unwrap().shared.clone();
    assert_eq!(
        wire::exchange(&client.identity, b.address, Some(&"00".repeat(32)), &bad)
            .await
            .unwrap_err(),
        Error::Denied
    );
    b.call(json!({"type":"disable"})).await;
    assert_eq!(b.status().await, json!({"enabled":false,"name":"B"}));
    let fresh = Lan::new(b.lan.directory.clone());
    assert_eq!(
        fresh
            .call(&b.core, json!({"type":"startup"}))
            .await
            .unwrap(),
        json!({"enabled":false,"name":"B"})
    );
    let empty = tempfile::tempdir().unwrap();
    assert!(!Lan::new(empty.path().into()).preferences().unwrap().1);
    assert!(a.list(&b).await.is_err());
}

#[test]
fn only_the_desktop_can_manage_lan_and_no_general_rpc_is_accepted() {
    use super::super::access::{MethodAccess, method_access};
    assert_eq!(method_access("lan_control"), Some(MethodAccess::HostOnly));
    assert!(serde_json::from_value::<Call>(json!({"type":"approve","id":"missing-mode"})).is_err());
    assert!(serde_json::from_value::<Request>(json!({"Ask":{"link":"unscoped"}})).is_err());
    assert!(serde_json::from_value::<Request>(json!({"method":"terminal_start"})).is_err());
    assert!(serde_json::from_value::<Request>(json!({"Read":{"link":"x","path":"/"}})).is_err());
    assert!(!discovery::local("203.0.113.3:43210".parse().unwrap()));
    assert!(label("  ").is_none());
}

// Separate mDNS port, loopback-only multicast, no announcements on physical interfaces.
#[tokio::test]
#[ignore = "requires multicast on the loopback interface"]
async fn mdns_same_alias_and_changed_route() {
    let a = Computer::boot("Laptop").await;
    let b = Computer::boot("Laptop").await;
    let port = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    for machine in [&a, &b] {
        let mut running = machine.lan.running.lock().await;
        let runtime = running.as_mut().unwrap();
        runtime.discovery = Some(
            discovery::Discovery::isolated(
                &runtime.shared.name,
                runtime.port,
                runtime.shared.identity.public,
                port,
            )
            .unwrap(),
        );
    }
    timeout(Duration::from_secs(12), async {
        loop {
            if a.status().await["nearby"][0]["addresses"][0] == b.address.to_string()
                && b.status().await["nearby"][0]["addresses"][0] == a.address.to_string()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("discover both peers over multicast");
    assert_eq!(a.status().await["nearby"].as_array().unwrap().len(), 1);
    b.project("local").await;
    a.connect(&b).await;
    // The persisted route is now stale. Only the freshly discovered route can work.
    let client = a.lan.running.lock().await.as_ref().unwrap().shared.clone();
    client
        .state
        .lock()
        .await
        .config
        .links
        .get_mut(&b.key)
        .unwrap()
        .address = a.address;
    assert_eq!(a.status().await["links"][0]["nearby"], true);
    assert_eq!(
        a.list(&b).await.unwrap()["Catalog"]["projects"][0]["name"],
        "local"
    );
}

async fn ready(core: &Arc<Core>, provider: &str) -> agent_domain::ExecutorRef {
    let mut probe = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
        agent_protocol::RecordInstallationProbe {
            target_id: None,
            provider_id: provider.into(),
            executable: format!("fixture:{provider}"),
            fingerprint: "fixture".into(),
            status: agent_protocol::InstallationStatus::Ready,
            version: None,
            version_text: None,
            diagnostic: None,
            elapsed_millis: 0,
        },
    ));
    probe.actor = agent_protocol::ActorRef::SystemRecovery;
    core.execute(probe).await.unwrap();
    let installation = core
        .bootstrap()
        .await
        .unwrap()
        .installations
        .into_iter()
        .find(|i| i.provider_id == provider)
        .unwrap();
    agent_domain::ExecutorRef {
        provider_id: agent_domain::ProviderId::parse(provider).unwrap(),
        installation_id: Some(installation.installation_id.to_string()),
        account_id: None,
    }
}

#[tokio::test]
async fn remote_chat_is_idempotent_and_bound_to_project_approval() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let driver = Arc::new(driver_api::FakeDriver::with_executor(
        ready(&b.core, "test-agent").await,
    ));
    b.core.register_driver(driver.clone()).await;
    let (project, local) = b.project("demo").await;
    a.connect_with(&b, "perProject").await;
    let session =
        |task: &str| json!({"type":"conversation","key":b.key,"project":project,"task":task});
    let mut send = json!({"type":"send","key":b.key,"turn":{
        "operation":uuid::Uuid::new_v4().to_string(),"project":project,"version":1,"provider":"test-agent","prompt":"hello Windows"
    }});
    assert_eq!(
        a.lan.call(&a.core, send.clone()).await.unwrap_err(),
        "Denied"
    );
    let ask = json!({"type":"ask","key":b.key,"project":project,"version":1});
    a.call(ask.clone()).await;
    let status = b.status().await;
    let request = &status["requests"][0];
    assert_eq!(request["project"]["name"], "demo");
    let revision = &status["grants"][0]["revision"];
    assert_eq!(
        a.read(&b, &project).await.unwrap()["Project"]["asking"],
        true
    );
    b.call(json!({"type":"decide","id":request["id"],"allow":false}))
        .await;
    assert_eq!(
        a.read(&b, &project).await.unwrap()["Project"]["asking"],
        false
    );
    a.call(ask).await;
    let pending = b.status().await;
    assert_eq!(
        b.lan
            .call(
                &b.core,
                json!({"type":"decide","id":request["id"],"allow":true})
            )
            .await
            .unwrap_err(),
        "Expired"
    );
    b.call(json!({"type":"decide","id":pending["requests"][0]["id"],"allow":true}))
        .await;
    let page = a.read(&b, &project).await.unwrap();
    assert_eq!(page["Project"]["agents"], json!(["test-agent"]));
    assert_eq!(
        a.call(session(local.as_str())).await["Conversation"]["task"],
        json!(local)
    );
    let mut stale = send.clone();
    stale["turn"]["version"] = json!(2);
    assert_eq!(a.lan.call(&a.core, stale).await.unwrap_err(), "Denied");
    let reply = a.call(send.clone()).await;
    let id = reply["Sent"]["task"].as_str().unwrap();
    assert_eq!(a.call(send.clone()).await, reply);
    assert!(a.core.bootstrap().await.unwrap().tasks.is_empty());
    let wait = || async {
        timeout(Duration::from_secs(6), async {
            loop {
                let state = a.call(session(id)).await;
                if state["Conversation"]["running"] == false {
                    break state;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap()
    };
    let first = wait().await;
    assert_eq!(driver.received_requests().await.len(), 1);
    assert_eq!(
        first["Conversation"]["messages"][0]["text"],
        "hello Windows"
    );
    assert_eq!(
        first["Conversation"]["messages"][1]["kind"],
        "assistant_message"
    );
    send["turn"]["operation"] = json!(uuid::Uuid::new_v4().to_string());
    send["turn"]["expected"] = first["Conversation"]["version"].clone();
    send["turn"]["prompt"] = json!("follow up");
    send["turn"]["task"] = json!(id);
    assert_eq!(a.call(send.clone()).await, reply);
    let second = wait().await;
    assert_eq!(driver.received_requests().await.len(), 2);
    let history = a
        .call(json!({"type":"history","key":b.key,"offset":0}))
        .await;
    let tasks = history["History"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().any(|t| t["id"] == id));
    assert!(tasks.iter().any(|t| t["id"] == json!(local)));
    assert_eq!(second["Conversation"]["messages"][2]["text"], "follow up");
    b.call(json!({"type":"revokeProject","key":a.key,"revision":revision,"project":project}))
        .await;
    assert_eq!(
        a.lan.call(&a.core, session(id)).await.unwrap_err(),
        "Denied"
    );
    assert_eq!(a.lan.call(&a.core, send).await.unwrap_err(), "Denied");
    assert_eq!(b.core.bootstrap().await.unwrap().tasks.len(), 2);
}

#[tokio::test]
async fn individual_approval_is_bound_to_one_project_and_link() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let (first, _) = b.project("one").await;
    let (second, task) = b.project("two").await;
    a.connect_with(&b, "perProject").await;
    let ask = |id: &ProjectId, version: u64| json!({"type":"ask","key":b.key,"project":id,"version":version});
    assert_eq!(
        a.lan.call(&a.core, ask(&first, 2)).await.unwrap_err(),
        "Denied"
    );
    a.call(ask(&first, 1)).await;
    a.call(ask(&first, 1)).await;
    assert_eq!(
        a.read(&b, &second).await.unwrap()["Project"]["asking"],
        false
    );
    a.call(ask(&second, 1)).await;
    let status = b.status().await;
    let requests = status["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 2);
    let decide = |name: &str| json!({"type":"decide","allow":true,"id":requests.iter().find(|r|r["project"]["name"]==name).unwrap()["id"]});
    b.call(decide("one")).await;
    assert_eq!(a.read(&b, &first).await.unwrap()["Project"]["chat"], true);
    assert_eq!(
        a.list(&b).await.unwrap()["Catalog"]["approved"],
        json!([first])
    );
    let page = a.read(&b, &second).await.unwrap();
    assert_eq!(page["Project"]["chat"], false);
    assert_eq!(page["Project"]["agents"], json!([]));
    assert_eq!(
        a.lan
            .call(
                &a.core,
                json!({"type":"conversation","key":b.key,"project":second,"task":task})
            )
            .await
            .unwrap_err(),
        "Denied"
    );
    assert_eq!(a.lan.call(&a.core,json!({"type":"send","key":b.key,"turn":{"operation":uuid::Uuid::new_v4().to_string(),"project":second,"version":1,"provider":"fake","prompt":"test"}})).await.unwrap_err(),"Denied");
    let saved: Config =
        serde_json::from_slice(&std::fs::read(b.lan.directory.join("peers.json")).unwrap())
            .unwrap();
    let grant = &saved.grants[&a.key];
    let mut project = grant.approved[first.as_str()].clone();
    assert!(grant.can_operate(&project));
    project.version += 1;
    assert!(!grant.can_operate(&project));
    let switch = |mode: &str| json!({"type":"setMode","key":a.key,"revision":grant.id,"mode":mode});
    b.call(switch("all")).await;
    assert_eq!(b.status().await["requests"], json!([]));
    assert_eq!(a.read(&b, &second).await.unwrap()["Project"]["chat"], true);
    b.call(switch("perProject")).await;
    assert_eq!(
        b.lan.call(&b.core, decide("two")).await.unwrap_err(),
        "Expired"
    );
    assert_eq!(a.read(&b, &first).await.unwrap()["Project"]["chat"], false);
}

#[tokio::test]
async fn all_projects_can_start_chats_without_requesting_even_on_new_projects() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let driver = Arc::new(driver_api::FakeDriver::with_executor(
        ready(&b.core, "test-agent").await,
    ));
    b.core.register_driver(driver).await;
    let (before, _) = b.project("existing").await;
    a.connect(&b).await;
    let (after, _) = b.project("added later").await;
    for project in [before, after] {
        let reply = a
            .call(json!({"type":"send","key":b.key,"turn":{
                "operation":uuid::Uuid::new_v4().to_string(),"project":project,"version":1,
                "provider":"test-agent","prompt":"direct chat"
            }}))
            .await;
        assert!(reply["Sent"]["task"].is_string());
    }
    assert_eq!(b.status().await["requests"], json!([]));
    assert_eq!(b.status().await["grants"][0]["mode"], "all");
    assert_eq!(b.core.bootstrap().await.unwrap().tasks.len(), 4);
}

#[tokio::test]
async fn expired_project_request_cannot_grant_access() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let (project, _) = b.project("scope").await;
    a.connect_with(&b, "perProject").await;
    a.call(json!({"type":"ask","key":b.key,"project":project,"version":1}))
        .await;
    let id = b.status().await["requests"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let host = b.lan.running.lock().await.as_ref().unwrap().shared.clone();
    host.state
        .lock()
        .await
        .chat_requests
        .get_mut(&id)
        .unwrap()
        .expires = Instant::now();
    assert_eq!(
        b.lan
            .call(&b.core, json!({"type":"decide","id":id,"allow":true}))
            .await
            .unwrap_err(),
        "Expired"
    );
    assert_eq!(b.status().await["requests"], json!([]));
    assert_eq!(
        a.read(&b, &project).await.unwrap()["Project"]["chat"],
        false
    );
}

#[tokio::test]
async fn rename_updates_the_host_and_checks_project_grant_task_and_version() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let (project, task) = b.project("shared").await;
    let (other, private) = b.project("private").await;
    a.connect_with(&b, "perProject").await;
    let rename = |project: &ProjectId, task: &TaskId, expected: u64, title: &str| json!({"type":"rename","key":b.key,"project":project,"task":task,"expected":expected,"title":title});
    let request = rename(&project, &task, 1, "跨机重命名");
    assert_eq!(
        a.lan.call(&a.core, request.clone()).await.unwrap_err(),
        "Denied"
    );
    a.call(json!({"type":"ask","key":b.key,"project":project,"version":1}))
        .await;
    let status = b.status().await;
    b.call(json!({"type":"decide","id":status["requests"][0]["id"],"allow":true}))
        .await;
    for wrong in [
        rename(&other, &private, 1, "wrong"),
        rename(&project, &private, 1, "wrong"),
    ] {
        assert_eq!(a.lan.call(&a.core, wrong).await.unwrap_err(), "Denied");
    }
    assert_eq!(a.call(request).await, "Renamed");
    let list = json!({"type":"history","key":b.key,"offset":0});
    let row = &a.call(list).await["History"]["tasks"][0];
    assert_eq!(row["title"], "跨机重命名");
    let version = row["version"].as_u64().unwrap();
    assert!(version > 1);
    assert_eq!(
        a.lan
            .call(&a.core, rename(&project, &task, 1, "stale"))
            .await
            .unwrap_err(),
        "Conflict"
    );
    assert!(
        a.lan
            .call(&a.core, rename(&project, &task, version, &"a".repeat(121)))
            .await
            .is_err()
    );
    b.call(json!({"type":"revokeProject","key":a.key,"revision":status["grants"][0]["revision"],"project":project})).await;
    assert_eq!(
        a.lan
            .call(&a.core, rename(&project, &task, version, "revoked"))
            .await
            .unwrap_err(),
        "Denied"
    );
    let host = b.core.bootstrap().await.unwrap();
    assert_eq!(
        host.tasks.iter().find(|t| t.task_id == task).unwrap().title,
        "跨机重命名"
    );
    assert_eq!(
        host.tasks
            .iter()
            .find(|t| t.task_id == private)
            .unwrap()
            .title,
        "task private"
    );
    assert!(a.core.bootstrap().await.unwrap().tasks.is_empty());
}

#[tokio::test]
async fn project_history_and_followups_include_existing_host_chats_only_after_consent() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let driver = Arc::new(driver_api::FakeDriver::with_executor(
        ready(&b.core, "test-agent").await,
    ));
    b.core.register_driver(driver.clone()).await;
    let (project, local) = b.project("shared").await;
    let (other, private) = b.project("private").await;
    a.connect_with(&b, "perProject").await;
    let list = json!({"type":"history","key":b.key,"offset":0});
    assert_eq!(a.call(list.clone()).await["History"]["tasks"], json!([]));
    a.call(json!({"type":"ask","key":b.key,"project":project,"version":1}))
        .await;
    let status = b.status().await;
    b.call(json!({"type":"decide","id":status["requests"][0]["id"],"allow":true}))
        .await;
    let models =
        |id: &ProjectId| json!({"type":"models","key":b.key,"project":id,"provider":"test-agent"});
    assert_eq!(
        a.lan.call(&a.core, models(&other)).await.unwrap_err(),
        "Denied"
    );
    assert!(a.call(models(&project)).await["Models"]["models"].is_array());
    let history = a.call(list.clone()).await;
    let tasks = history["History"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["id"], json!(local));
    let session = |project: &ProjectId, task: &TaskId| json!({"type":"conversation","key":b.key,"project":project,"task":task});
    for wrong in [
        session(&project, &private),
        session(&other, &private),
        session(&other, &local),
    ] {
        assert_eq!(a.lan.call(&a.core, wrong).await.unwrap_err(), "Denied");
    }
    let state = a.call(session(&project, &local)).await;
    let send = json!({"type":"send","key":b.key,"turn":{"operation":uuid::Uuid::new_v4().to_string(),"project":project,"version":1,"provider":"test-agent","task":local,"expected":state["Conversation"]["version"],"prompt":"continue the host conversation"}});
    assert_eq!(a.call(send.clone()).await["Sent"]["task"], json!(local));
    timeout(Duration::from_secs(5), async {
        while a.call(session(&project, &local)).await["Conversation"]["running"] == true {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(b.core.bootstrap().await.unwrap().tasks.len(), 2);
    assert!(a.core.bootstrap().await.unwrap().tasks.is_empty());
    let reply = a.call(session(&project, &local)).await;
    let items = &reply["Conversation"]["messages"];
    assert_eq!(items[0]["kind"], "user_message");
    assert_eq!(items[0]["text"], "continue the host conversation");
    assert_eq!(items[1]["attachments"], json!([]));
    assert!(!reply.to_string().contains("no-disclosure"));
    b.call(json!({"type":"revokeProject","key":a.key,"revision":status["grants"][0]["revision"],"project":project})).await;
    assert_eq!(a.call(list).await["History"]["tasks"], json!([]));
    assert_eq!(
        a.lan
            .call(&a.core, session(&project, &local))
            .await
            .unwrap_err(),
        "Denied"
    );
    assert_eq!(a.lan.call(&a.core, send).await.unwrap_err(), "Denied");
    b.call(json!({"type":"setMode","key":a.key,"revision":status["grants"][0]["revision"],"mode":"all"})).await;
    assert_eq!(
        a.call(session(&project, &local)).await["Conversation"]["task"],
        json!(local)
    );
}

#[tokio::test]
async fn long_conversations_cross_noise_frames_without_shortening_messages() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let driver = Arc::new(driver_api::FakeDriver::with_executor(
        ready(&b.core, "test-agent").await,
    ));
    b.core.register_driver(driver).await;
    let (project, task) = b.project("shared").await;
    a.connect(&b).await;
    let read = json!({"type":"conversation","key":b.key,"project":project,"task":task});
    let mut state = a.call(read.clone()).await;
    let prompt = "a".repeat(11000);
    for _ in 0..6 {
        a.call(json!({"type":"send","key":b.key,"turn":{"operation":uuid::Uuid::new_v4().to_string(),"project":project,"version":1,"provider":"test-agent","task":task,"expected":state["Conversation"]["version"],"prompt":prompt}})).await;
        state = timeout(Duration::from_secs(5), async {
            loop {
                let state = a.call(read.clone()).await;
                if state["Conversation"]["running"] == false {
                    return state;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
    }
    assert_eq!(state["Conversation"]["truncated"], false);
    assert_eq!(
        state["Conversation"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["text"] == prompt)
            .count(),
        6
    );
}
