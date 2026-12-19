use super::*;
use agent_domain::{ExecutorRef, ProjectId, ProviderId, TaskId};
use agent_protocol::{CommandEnvelope, CoreCommand, CreateTask, RegisterProject};
use agent_store::SqliteStore;
use tokio::time::timeout;

struct Computer {
    core: Arc<Core>,
    lan: Lan,
    key: String,
    address: SocketAddrV4,
    _services: Arc<super::super::ServiceControl>,
    _dir: tempfile::TempDir,
}
impl Computer {
    async fn boot(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let lan = Lan::new(dir.path().into());
        let core = Arc::new(
            Core::new(Arc::new(SqliteStore::open_in_memory().unwrap()))
                .with_conversation_drafts(dir.path().join("scratch"))
                .with_history_query_program(std::env::current_exe().unwrap()),
        );
        let identity = Identity::generate().unwrap();
        let key = hex::encode(identity.public);
        let services = super::super::ServiceControl::shared(dir.path());
        let shared = Arc::new(Shared {
            pool: wire::Pool::default(),
            control: Arc::downgrade(&services),
            project_gate: lan.project_gate.clone(),
            core: core.clone(),
            directory: lan.directory.clone(),
            name: name.into(),
            identity,
            state: Mutex::new(State {
                access: access::Access::default(),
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
            _services: services,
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
        self.project_at(title, format!("/private/no-disclosure/{title}"))
            .await
    }
    async fn project_at(&self, title: &str, path: String) -> (ProjectId, TaskId) {
        self.project_on(title, path, None).await
    }
    async fn project_on(
        &self,
        title: &str,
        path: String,
        target_id: Option<agent_domain::TargetId>,
    ) -> (ProjectId, TaskId) {
        let project_id = ProjectId::new();
        let task_id = TaskId::new();
        self.core
            .execute(CommandEnvelope::local(CoreCommand::RegisterProject(
                RegisterProject {
                    target_id,
                    project_id: project_id.clone(),
                    display_name: title.into(),
                    path,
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
        self.connect_as(other, mode, false).await;
    }
    async fn connect_as(&self, other: &Self, mode: &str, trusted: bool) {
        let id = self.pair(other).await;
        other
            .call(json!({"type":"approve","mode":mode,"id":id,"trusted":trusted}))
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

async fn ready(core: &Arc<Core>, provider: &str) -> ExecutorRef {
    ready_on(core, provider, None).await
}

async fn ready_on(
    core: &Arc<Core>,
    provider: &str,
    target: Option<agent_domain::TargetId>,
) -> ExecutorRef {
    let mut probe = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
        agent_protocol::RecordInstallationProbe {
            target_id: target.clone(),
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
        .find(|i| i.provider_id == provider && i.target_id == target)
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
    let mut check = send.clone();
    check["check"] = json!(true);
    assert_eq!(a.call(check.clone()).await, "Unconfirmed");
    assert_eq!(b.core.bootstrap().await.unwrap().tasks.len(), 1);
    let reply = a.call(send.clone()).await;
    assert_eq!(a.call(check).await, reply);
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
async fn composer_checks_scope_and_only_creates_an_idle_consultation_once() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let driver = Arc::new(driver_api::FakeDriver::with_executor(
        ready(&b.core, "test-agent").await,
    ));
    b.core.register_driver(driver).await;
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("remote.txt"), "Windows").unwrap();
    let (project, task) = b
        .project_at("Composer", root.path().to_string_lossy().into_owned())
        .await;
    let (_, foreign) = b.project("other").await;
    a.connect_with(&b, "perProject").await;
    let list = |task: Option<&TaskId>, version: u64| json!({"type":"composer","key":b.key,"query":{"project":project,"version":version,"task":task,"action":{"kind":"files","query":"remote"}}});
    let consult = json!({"type":"consultTask","key":b.key,"project":project,"version":1,"provider":"test-agent"});
    assert_eq!(
        a.lan.call(&a.core, list(None, 1)).await.unwrap_err(),
        "Denied"
    );
    assert_eq!(
        a.lan.call(&a.core, consult.clone()).await.unwrap_err(),
        "Denied"
    );
    a.call(json!({"type":"ask","key":b.key,"project":project,"version":1}))
        .await;
    let status = b.status().await;
    b.call(json!({"type":"decide","allow":true,"id":status["requests"][0]["id"]}))
        .await;
    for id in [None, Some(&task)] {
        assert_eq!(
            a.call(list(id, 1)).await["Composer"]["files"][0]["path"],
            "remote.txt"
        );
    }
    assert_eq!(
        a.lan.call(&a.core, list(Some(&task), 2)).await.unwrap_err(),
        "Denied"
    );
    assert_eq!(
        a.lan
            .call(&a.core, list(Some(&foreign), 1))
            .await
            .unwrap_err(),
        "Denied"
    );
    let first = a.call(consult.clone()).await;
    assert!(first["Composer"]["task"].is_string());
    assert_eq!(a.call(consult.clone()).await, first);
    let snapshot = b.core.bootstrap().await.unwrap();
    assert_eq!(snapshot.tasks.len(), 3);
    assert!(
        snapshot
            .tasks
            .iter()
            .all(|t| t.active_primary_run.is_none())
    );
    b.call(json!({"type":"revokeProject","key":a.key,"revision":status["grants"][0]["revision"],"project":project})).await;
    assert_eq!(
        a.lan.call(&a.core, list(None, 1)).await.unwrap_err(),
        "Denied"
    );
    assert_eq!(a.lan.call(&a.core, consult).await.unwrap_err(), "Denied");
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
    let run = |kind: &str, args: Value| json!({"type":"runtime","key":b.key,"project":project,"task":local,"operation":{"kind":kind,"args":args}});
    let new = TaskId::new();
    let fork=a.call(run("fork",json!({"taskId":local,"turnId":items[0]["turnId"],"environment":"workspace","newTaskId":new}))).await;
    assert_eq!(fork["Runtime"]["data"], json!(new), "{fork}");
    let receipt = a.call(run("forkReceipt", json!(new))).await;
    assert_eq!(receipt["Runtime"]["data"]["completed"], true, "{receipt}");
    assert_eq!(
        a.call(run("forkTarget", json!(new))).await["Runtime"]["data"]["id"],
        json!(project)
    );
    assert!(a.core.bootstrap().await.unwrap().tasks.is_empty());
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
    let messages = state["Conversation"]["messages"].as_array().unwrap();
    let mut older = read;
    older["before"] = messages[2]["itemId"].clone();
    let previous = a.call(older).await;
    assert_eq!(
        previous["Conversation"]["messages"].as_array().unwrap(),
        &messages[..2]
    );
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

#[tokio::test]
async fn runtime_multiplexes_workspace_reads_while_waiting_on_host_changes() {
    let a = Computer::boot("client").await;
    let b = Computer::boot("host").await;
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("hello.txt"), "remote body").unwrap();
    let (project, task) = b
        .project_at("demo", root.path().to_string_lossy().into_owned())
        .await;
    let (_, other) = b.project("private").await;
    a.connect(&b).await;
    let action = |op: Value| json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":op});
    let caps = a.call(action(json!({"kind":"capabilities"}))).await;
    assert_eq!(caps["Runtime"]["data"]["protocol"], 2);
    let wait = a.call(action(json!({"kind":"wait","args":1})));
    let change = async {
        let directory = a
            .call(action(
                json!({"kind":"directory","args":{"taskId":task,"root":0,"path":""}}),
            ))
            .await;
        assert_eq!(directory["Runtime"]["data"][0]["name"], "hello.txt");
        let read = |path: &str, id: &TaskId| {
            action(json!({"kind":"preview","args":{"taskId":id,"root":0,"path":path}}))
        };
        let preview = a.call(read("hello.txt", &task)).await;
        assert_eq!(preview["Runtime"]["data"]["text"], "remote body");
        for invalid in [
            read("../hello.txt", &task),
            read("hello.txt", &other),
            action(
                json!({"kind":"review","args":{"operation":"query","arguments":{"taskId":other,"mode":"uncommitted"}}}),
            ),
        ] {
            assert!(a.call(invalid).await["Runtime"]["error"].is_string());
        }
        a.call(json!({"type":"rename","key":b.key,"project":project,"task":task,"expected":1,"title":"next"})).await
    };
    let (event, result) = timeout(Duration::from_secs(5), async { tokio::join!(wait, change) })
        .await
        .unwrap();
    assert_eq!(event["Runtime"]["data"], true);
    assert_eq!(result, "Renamed");
    let mut swapped = action(json!({"kind":"roots"}));
    swapped["task"] = json!(other);
    assert_eq!(a.lan.call(&a.core, swapped).await.unwrap_err(), "Denied");
    for kind in ["execute", "computer", "terminal_start", "remote_control"] {
        assert!(
            a.lan
                .call(&a.core, action(json!({"kind":kind})))
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn lan_devices_require_individual_consent_and_revoke_without_repairing() {
    let a = Computer::boot("client").await;
    let b = Computer::boot("host").await;
    let (project, task) = b.project("demo").await;
    a.connect(&b).await;
    let action = |kind: &str, args: Value| json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":{"kind":kind,"args":args}});
    let status = action("browser", json!({"type":"status"}));
    assert_eq!(
        a.lan.call(&a.core, status.clone()).await.unwrap_err(),
        "Denied"
    );
    let decide = async |allow: bool| {
        loop {
            let pending = b.status().await;
            if let Some(id) = pending["deviceRequests"][0]["id"].as_str() {
                b.call(json!({"type":"deviceDecision","id":id,"allow":allow,"always":false}))
                    .await;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let (answer, ()) = timeout(Duration::from_secs(4), async {
        tokio::join!(a.call(action("devices", json!("browser"))), decide(true))
    })
    .await
    .unwrap();
    assert_eq!(answer["Runtime"]["data"], true);
    assert_eq!(
        a.call(status.clone()).await["Runtime"]["data"]["open"],
        false
    );
    assert_eq!(
        a.lan
            .call(&a.core, action("phone", json!({"type":"status"})))
            .await
            .unwrap_err(),
        "Denied"
    );
    let state = b.status().await;
    let grant = &state["grants"][0];
    assert_eq!(grant["sharing"], true);
    b.call(json!({"type":"releaseDevices","key":a.key,"revision":grant["revision"]}))
        .await;
    assert_eq!(a.lan.call(&a.core, status).await.unwrap_err(), "Denied");
    let open = action(
        "terminal",
        json!({"action":"open","id":uuid::Uuid::new_v4(),"directoryIndex":0,"cols":80,"rows":24}),
    );
    let (answer, ()) = timeout(Duration::from_secs(4), async {
        tokio::join!(a.call(open.clone()), decide(false))
    })
    .await
    .unwrap();
    assert_eq!(answer["Runtime"]["error"], "Rejected");
    b.call(
        json!({"type":"terminalPolicy","policy":"deny","key":a.key,"revision":grant["revision"]}),
    )
    .await;
    assert_eq!(a.call(open).await["Runtime"]["error"], "Denied");
}

#[tokio::test]
async fn borrowed_phone_is_task_bound_and_released_with_its_channel() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("host").await;
    let (project, task) = b.project("project").await;
    a.connect(&b).await;
    let session = uuid::Uuid::new_v4();
    let action = |action: Value| json!({"type":"provide","key":b.key,"task":task,"project":project,"session":session,"device":"phone","action":action});
    assert!(
        a.lan
            .call(&a.core, action(json!({"type":"status"})))
            .await
            .is_err()
    );
    assert_eq!(a.call(action(json!("start"))).await, true);
    let host = b.lan.running.lock().await.as_ref().unwrap().shared.clone();
    let snapshot = catalog::snapshot(&host.core).await.unwrap();
    let p = catalog::projects(&snapshot)
        .find(|p| p.id == project.as_str())
        .unwrap();
    let state = host.state.lock().await;
    let link = &state.config.grants[&a.key].id;
    assert!(state.access.tools(link, &p, "wrong").providers.is_empty());
    let tools = state.access.tools(link, &p, task.as_str());
    drop(state);
    assert!(tools.phone.is_none() && tools.browser.is_none());
    let (endpoint, _) = &tools.providers[0];
    assert_eq!(endpoint.name, "dogcodes_phone");
    let mut client = tokio::net::TcpStream::connect(&endpoint.args[1])
        .await
        .unwrap();
    let request = json!({"token":endpoint.args[2],"request":{"method":"tools/list","id":1}});
    client
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();
    let mut response = String::new();
    timeout(
        Duration::from_secs(4),
        BufReader::new(client).read_line(&mut response),
    )
    .await
    .unwrap()
    .unwrap();
    let reply: Value = serde_json::from_str(&response).unwrap();
    assert!(
        reply["result"]["tools"]
            .as_array()
            .is_some_and(|t| !t.is_empty())
    );
    a.call(action(json!("stop"))).await;
    timeout(Duration::from_secs(3), async {
        while host.state.lock().await.access.sharing(&a.key) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        a.lan
            .call(&a.core, action(json!({"type":"status"})))
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "opens a temporary interactive PTY"]
async fn terminal_ownership_and_revoke() {
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("host").await;
    let c = Computer::boot("other viewer").await;
    let dir = tempfile::tempdir().unwrap();
    let (project, task) = b
        .project_at("project", dir.path().to_string_lossy().into_owned())
        .await;
    a.connect(&b).await;
    let revision = b.status().await["grants"][0]["revision"].clone();
    let policy = |policy: &str| json!({"type":"terminalPolicy","key":a.key,"revision":revision,"policy":policy});
    b.call(policy("allow")).await;
    c.connect(&b).await;
    let action = |args: Value| json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":{"kind":"terminal","args":args}});
    let id = uuid::Uuid::new_v4();
    let open = action(json!({"action":"open","id":id,"directoryIndex":0,"cols":80,"rows":24}));
    let resp = a.call(open).await;
    assert_eq!(resp["Runtime"]["data"]["id"], json!(id), "{resp}");
    let get = action(json!({"action":"get","id":id}));
    assert!(a.call(get.clone()).await["Runtime"]["data"]["epoch"].is_string());
    assert!(c.call(get.clone()).await["Runtime"]["error"].is_string());
    assert_eq!(
        c.call(action(json!({"action":"list"}))).await["Runtime"]["data"],
        json!([])
    );
    b.call(policy("deny")).await;
    assert!(a.call(get).await["Runtime"]["error"].is_string());

    let trust =
        |trusted: bool| json!({"type":"trust","key":a.key,"revision":revision,"trusted":trusted});
    b.call(trust(true)).await;
    let second = uuid::Uuid::new_v4();
    let open = action(json!({"action":"open","id":second,"directoryIndex":0,"cols":80,"rows":24}));
    let opened = timeout(Duration::from_secs(4), a.call(open)).await.unwrap();
    assert_eq!(opened["Runtime"]["data"]["id"], json!(second), "{opened}");
    b.call(trust(false)).await;
    assert!(
        a.call(action(json!({"action":"get","id":second}))).await["Runtime"]["error"].is_string()
    );
}

#[tokio::test]
async fn preview_tunnel_only_for_approved_loopback_port_and_active_device() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("host").await;
    let (project, task) = b.project("project").await;
    a.connect(&b).await;
    let viewer = a.lan.running.lock().await.as_ref().unwrap().shared.clone();
    let link = viewer.state.lock().await.config.links[&b.key].clone();
    let scope = bridge::Scope {
        link: link.id.clone(),
        project: project.to_string(),
        task: task.to_string(),
        device: access::Device::Browser,
    };
    let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = server.local_addr().unwrap().port();
    let preview = preview::Preview {
        host: Arc::downgrade(&viewer),
        key: b.key.clone(),
        link: link.clone(),
        scope: scope.clone(),
        ports: Default::default(),
    };
    let mut url = json!(format!("http://localhost:{port}/ui"));
    assert!(preview.map(&mut url).await.is_err());
    let channel = wire::open_channel(&viewer, &b.key, &link, &Request::Provide(scope))
        .await
        .unwrap();
    let allow = async {
        loop {
            let state = b.status().await;
            let ticket = &state["deviceRequests"][0];
            if let Some(id) = ticket["id"].as_str() {
                assert_eq!(ticket["device"], "preview");
                assert_eq!(ticket["detail"], format!("127.0.0.1:{port}"));
                b.call(json!({"type":"deviceDecision","id":id,"allow":true,"always":false}))
                    .await;
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(6), async {
        let (result, ()) = tokio::join!(preview.map(&mut url), allow);
        result.unwrap();
        let url = tauri::Url::parse(url.as_str().unwrap()).unwrap();
        assert_eq!(url.path(), "/ui");
        assert_ne!(url.port(), Some(port));
        let (mut remote, _) = server.accept().await.unwrap();
        let mut local = tokio::net::TcpStream::connect(("127.0.0.1", url.port().unwrap()))
            .await
            .unwrap();
        let data = vec![17u8; 99000];
        let mut reply = vec![0; data.len()];
        local.write_all(&data).await.unwrap();
        remote.read_exact(&mut reply).await.unwrap();
        assert_eq!(data, reply);
        remote.write_all(b"pong").await.unwrap();
        local.read_exact(&mut reply[..4]).await.unwrap();
        assert_eq!(&reply[..4], b"pong");
        drop(channel);
        assert_eq!(local.read(&mut reply).await.unwrap_or(0), 0);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn git_snapshot_stage_and_run_catalog_belong_to_the_host() {
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("host").await;
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    git(&["init", "--quiet"]);
    std::fs::write(dir.path().join("file.txt"), "before\n").unwrap();
    git(&["add", "file.txt"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.hooksPath=/dev/null",
        "commit",
        "--quiet",
        "-m",
        "base",
    ]);
    std::fs::write(dir.path().join("file.txt"), "after\n").unwrap();
    let (project, task) = b
        .project_at("app", dir.path().to_string_lossy().into_owned())
        .await;
    a.connect(&b).await;
    let operation = |op: Value| json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":op});
    let review = |name: &str, args: Value| {
        operation(json!({"kind":"review","args":{"operation":name,"arguments":args}}))
    };
    let response = a
        .call(review("query", json!({"taskId":task,"mode":"uncommitted"})))
        .await;
    let data = &response["Runtime"]["data"];
    assert_eq!(
        data["roots"][0]["files"][0]["path"], "file.txt",
        "{response}"
    );
    let executor = interactions::analyst(&b).await;
    let id = agent_domain::RunId::new();
    let start = review(
        "start_project_review",
        json!({
            "taskId":task,"turnId":null,"sourceSnapshot":format!("consult:{}",data["id"].as_str().unwrap()),
            "executor":executor,"kind":"code","retryOf":null,"runId":id,
            "consultation":{"mode":"review","question":"Review the edit","projectVersion":1}
        }),
    );
    let started = a.call(start.clone()).await;
    assert_eq!(
        started["Runtime"]["data"]["request"]["runId"],
        json!(id),
        "{started}"
    );
    timeout(Duration::from_secs(8), async {
        loop {
            let reply = a.call(operation(json!({"kind":"reviews"}))).await;
            let rows = reply["Runtime"]["data"].as_array().unwrap();
            assert_eq!(rows.len(), 1);
            if !rows[0]["finishedAt"].is_null() {
                assert_eq!(rows[0]["result"], "isolated result", "{reply}");
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    let replay = a.call(start).await;
    assert_eq!(
        replay["Runtime"]["data"]["result"], "isolated result",
        "{replay}"
    );
    assert!(
        b.core
            .bootstrap()
            .await
            .unwrap()
            .tasks
            .iter()
            .all(|t| t.active_primary_run.is_none())
    );
    let op = uuid::Uuid::new_v4();
    let staged=a.call(review("index",json!({"taskId":task,"operationId":op,"snapshotId":data["id"],"rootId":data["roots"][0]["root"]["id"],"paths":["file.txt"],"action":"stage"}))).await;
    assert!(staged["Runtime"]["error"].is_null(), "{staged}");
    assert_eq!(git(&["diff", "--cached", "--name-only"]).trim(), "file.txt");
    let runs = a.call(operation(json!({"kind":"runs"}))).await;
    assert!(runs["Runtime"]["data"]["directories"].is_array(), "{runs}");
    assert!(a.core.bootstrap().await.unwrap().tasks.is_empty());
}

#[tokio::test]
async fn ssh_requires_explicit_host_share_and_never_falls_back_to_hub() {
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("owner").await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hub-secret"), "private").unwrap();
    let target = agent_domain::TargetId::new();
    let (project, task) = b
        .project_on(
            "SSH repo",
            dir.path().to_string_lossy().into_owned(),
            Some(target.clone()),
        )
        .await;
    a.connect(&b).await;
    let revision = b.status().await["grants"][0]["revision"].clone();
    let history = json!({"type":"history","key":b.key,"offset":0});
    let request = |op: &str| json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":{"kind":op,"args":{"taskId":task,"root":0,"path":""}}});
    assert_eq!(a.list(&b).await.unwrap()["Catalog"]["projects"], json!([]));
    assert_eq!(a.call(history.clone()).await["History"]["tasks"], json!([]));
    assert_eq!(a.read(&b, &project).await, Err(Error::Denied));
    assert_eq!(
        a.lan
            .call(
                &a.core,
                json!({"type":"ask","key":b.key,"project":project,"version":1})
            )
            .await
            .unwrap_err(),
        "Denied"
    );
    let share = json!({"type":"shareSsh","key":a.key,"revision":revision,"project":project,"version":1,"target":target});
    let mut stale = share.clone();
    stale["version"] = json!(2);
    assert_eq!(b.lan.call(&b.core, stale).await.unwrap_err(), "Denied");
    b.call(share).await;
    assert_eq!(
        a.list(&b).await.unwrap()["Catalog"]["projects"][0]["target"],
        json!(target)
    );
    assert_eq!(
        a.call(history.clone()).await["History"]["tasks"][0]["id"],
        json!(task)
    );
    let offline = a.call(request("directory")).await;
    assert!(offline["Runtime"]["error"].is_string(), "{offline}");
    assert!(!offline.to_string().contains("hub-secret"));
    b.call(json!({"type":"revokeProject","key":a.key,"revision":revision,"project":project}))
        .await;
    assert_eq!(
        a.lan.call(&a.core, request("directory")).await.unwrap_err(),
        "Denied"
    );
    assert_eq!(a.call(history).await["History"]["tasks"], json!([]));
}

struct QuotaProbe(ExecutorRef);
#[async_trait::async_trait]
impl driver_api::QuotaProvider for QuotaProbe {
    fn executor(&self) -> &ExecutorRef {
        &self.0
    }
    async fn read_quota(
        &self,
        _: Option<&str>,
    ) -> std::result::Result<driver_api::QuotaSnapshot, driver_api::DriverError> {
        Ok(driver_api::QuotaSnapshot {
            windows: vec![driver_api::QuotaWindow {
                scope: None,
                id: "primary".into(),
                window_minutes: 300,
                used_percent: Some(17.0),
                resets_at_unix: None,
            }],
            account: Some(driver_api::QuotaAccount {
                email: Some("private@example.com".into()),
                organization: None,
            }),
            ..Default::default()
        })
    }
}
#[tokio::test]
async fn quota_is_project_bound_and_excludes_account_and_installation() {
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("owner").await;
    let executor = ready(&b.core, "test-agent").await;
    b.core
        .register_driver(Arc::new(driver_api::FakeDriver::with_executor(
            executor.clone(),
        )))
        .await;
    b.core
        .register_quota_provider(Arc::new(QuotaProbe(executor.clone())))
        .await;
    let (project, task) = b.project("repo").await;
    let (_, other) = b.project("private").await;
    a.connect(&b).await;
    let mut query = json!({"type":"quota","key":b.key,"project":project,"provider":"test-agent"});
    let result = a.call(query.clone()).await;
    assert_eq!(result["Quota"]["windows"][0]["usedPercent"], 17.0);
    assert!(!result.to_string().contains("private@example.com"));
    assert!(
        !result
            .to_string()
            .contains(executor.installation_id.as_deref().unwrap())
    );
    query["task"] = json!(task);
    assert_eq!(a.call(query.clone()).await, result);
    query["task"] = json!(other);
    assert_eq!(a.lan.call(&a.core, query).await.unwrap_err(), "Denied");
}

#[tokio::test]
async fn attachment_resume_receipt_and_chat_are_scoped_to_the_shared_project() {
    use sha2::{Digest, Sha256};
    let a = Computer::boot("client").await;
    let b = Computer::boot("host").await;
    b.core
        .register_driver(Arc::new(driver_api::FakeDriver::with_executor(
            ready(&b.core, "test-agent").await,
        )))
        .await;
    let (project, task) = b.project("repo").await;
    let (other, other_task) = b.project("separate").await;
    a.connect(&b).await;
    let file = json!({"uploadId":uuid::Uuid::new_v4().to_string(),"name":"hello.txt","mimeType":"text/plain","byteLength":5,"sha256":hex::encode(Sha256::digest(b"hello"))});
    let transfer = |step: Value| json!({"type":"transfer","key":b.key,"project":project,"version":1,"transfer":{"file":file,"step":step}});
    let begin = transfer(json!({"kind":"begin"}));
    assert_eq!(a.call(begin.clone()).await["Transfer"]["offset"], 0);
    a.call(transfer(json!({"kind":"chunk","offset":0,"bytes":"aGU="})))
        .await;
    assert_eq!(a.call(begin.clone()).await["Transfer"]["offset"], 2);
    a.call(transfer(json!({"kind":"chunk","offset":2,"bytes":"bGxv"})))
        .await;
    a.call(transfer(json!({"kind":"commit"}))).await;
    let receipt = a.call(begin).await;
    assert_eq!(receipt["Transfer"]["completed"], true);
    assert!(!receipt.to_string().contains("path"));
    let send = |p: &ProjectId, t: &TaskId| json!({"type":"send","key":b.key,"turn":{"operation":uuid::Uuid::new_v4().to_string(),"project":p,"version":1,"task":t,"expected":1,"provider":"test-agent","prompt":"read attachment","attachments":[file]}});
    assert_eq!(
        a.lan
            .call(&a.core, send(&other, &other_task))
            .await
            .unwrap_err(),
        "Denied"
    );
    a.call(send(&project, &task)).await;
    let result = a
        .call(json!({"type":"conversation","key":b.key,"project":project,"task":task}))
        .await;
    let item = &result["Conversation"]["messages"][0];
    assert_eq!(item["attachments"][0]["path"], "");
    let get = |p: &ProjectId, t: &TaskId| json!({"type":"runtime","key":b.key,"project":p,"task":t,"operation":{"kind":"attachment","args":{"item":item["itemId"],"index":0,"offset":0}}});
    assert_eq!(
        a.call(get(&project, &task)).await["Runtime"]["data"]["data"],
        "aGVsbG8="
    );
    assert!(a.call(get(&other, &other_task)).await["Runtime"]["error"].is_string());
}

#[cfg(unix)]
#[path = "../../../../../../crates/target-link/tests/support/mod.rs"]
mod ssh_support;

// Run after building the target-link examples and target-shim binary.
#[cfg(unix)]
#[tokio::test]
#[ignore = "needs OpenSSH, dogcodes-shim and askpass_helper"]
async fn paired_viewer_reads_and_runs_a_terminal_through_the_owners_ssh_connection() {
    use target_link::{AskpassPrompt, ConnectObserver, ConnectRequest, ConnectStep};
    struct Observer;
    #[async_trait::async_trait]
    impl ConnectObserver for Observer {
        fn step(&self, _: ConnectStep) {}
        fn log(&self, _: &str) {}
        async fn prompt(&self, _: AskpassPrompt) -> Option<String> {
            None
        }
    }
    let server = ssh_support::Sshd::start("", "");
    let (_dir, shims) = ssh_support::catalog();
    let link = target_link::connect(
        ConnectRequest {
            connection: server.connection(),
            program: target_link::find_ssh(&[]).await.unwrap(),
            askpass_program: ssh_support::built("examples/askpass_helper"),
            shims,
            config_file: Some(server.config.clone()),
        },
        Arc::new(Observer),
    )
    .await
    .unwrap();
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("owner").await;
    let target = agent_domain::TargetId::new();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("remote.txt"), "SSH via LAN").unwrap();
    let (project, task) = b
        .project_on(
            "SSH repo",
            root.path().to_string_lossy().into_owned(),
            Some(target.clone()),
        )
        .await;
    b._services.targets.attach_test_link(target.clone(), link);
    a.connect(&b).await;
    let revision = b.status().await["grants"][0]["revision"].clone();
    b.call(json!({"type":"shareSsh","key":a.key,"revision":revision,"project":project,"version":1,"target":target})).await;
    for id in [None, Some(&task)] {
        let result=a.call(json!({"type":"composer","key":b.key,"query":{"project":project,"version":1,"task":id,"action":{"kind":"inspect","root":0,"path":"remote.txt","directory":false}}})).await;
        assert_eq!(result["Composer"]["text"], "SSH via LAN");
    }
    let request = |kind: &str, args: Value| json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":{"kind":kind,"args":args}});
    let read = request(
        "preview",
        json!({"taskId":task,"root":0,"path":"remote.txt"}),
    );
    let result = a.call(read.clone()).await;
    assert_eq!(result["Runtime"]["data"]["text"], "SSH via LAN", "{result}");
    let files = a
        .call(request(
            "directory",
            json!({"taskId":task,"root":0,"path":""}),
        ))
        .await;
    assert_eq!(files["Runtime"]["data"][0]["name"], "remote.txt", "{files}");
    b.call(json!({"type":"terminalPolicy","key":a.key,"revision":revision,"policy":"allow"}))
        .await;
    let id = uuid::Uuid::new_v4();
    let shell = a
        .call(request(
            "terminal",
            json!({"action":"open","id":id,"directoryIndex":0,"cols":80,"rows":24}),
        ))
        .await;
    assert_eq!(shell["Runtime"]["data"]["id"], json!(id), "{shell}");
    b.call(json!({"type":"revokeProject","key":a.key,"revision":revision,"project":project}))
        .await;
    assert_eq!(a.lan.call(&a.core, read).await.unwrap_err(), "Denied");
}

mod interactions {
    use super::Computer;
    use agent_domain::ExecutorRef;
    use driver_api::*;
    use serde_json::json;
    use std::sync::Arc;
    use tokio::sync::Notify;
    use tokio::time::{Duration, timeout};

    struct Interactive {
        executor: ExecutorRef,
        decided: Arc<Notify>,
        answered: Arc<Notify>,
    }
    pub(super) async fn analyst(b: &Computer) -> ExecutorRef {
        let executor = super::ready(&b.core, "test-agent").await;
        b.core
            .register_driver(Arc::new(Interactive {
                executor: executor.clone(),
                decided: Arc::default(),
                answered: Arc::default(),
            }))
            .await;
        executor
    }
    #[async_trait::async_trait]
    impl AgentDriver for Interactive {
        fn executor(&self) -> &ExecutorRef {
            &self.executor
        }
        fn driver_version(&self) -> &'static str {
            "fixture"
        }
        fn resume_capability(&self) -> SessionResumeCapability {
            SessionResumeCapability::Unsupported
        }
        async fn create_session(&self, _: SessionRequest) -> Result<SessionHandle, DriverError> {
            Ok(SessionHandle::new("session".into()))
        }
        fn supports_orchestrator(&self) -> bool {
            true
        }
        async fn create_orchestrator_session(
            &self,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
            _: &str,
        ) -> Result<SessionHandle, DriverError> {
            Ok(SessionHandle::scoped("consult".into()))
        }
        async fn prompt(
            &self,
            handle: &SessionHandle,
            prompt: PromptRequest,
        ) -> Result<DriverEventStream, DriverError> {
            if handle.native_session_id == "consult" {
                assert!(
                    prompt.prompt.contains("Review the edit")
                        && prompt.prompt.contains("+after")
                        && prompt.prompt.contains("-before")
                );
                assert!(
                    prompt.permission_mode.is_none() && prompt.additional_directories.is_empty()
                );
                return Ok(Box::pin(futures_util::stream::iter([
                    Ok(DriverEvent::TextDelta {
                        item_id: "answer".into(),
                        text: "isolated result".into(),
                    }),
                    Ok(DriverEvent::TurnCompleted {
                        summary: "isolated result".into(),
                    }),
                ])));
            }
            let decided = self.decided.clone();
            let answered = self.answered.clone();
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            tokio::spawn(async move {
                let _ = tx.send(Ok(DriverEvent::ApprovalRequested {
                    native_request_id: "choice".into(),
                    tool_name: "shell".into(),
                    command_summary: "echo hello".into(),
                    options: vec![ApprovalOption {
                        option_id: "once".into(),
                        label: "Allow".into(),
                        semantic_role: ApprovalSemanticRole::ApproveOnce,
                    }],
                }));
                decided.notified().await;
                let _ = tx.send(Ok(DriverEvent::QuestionRequested {
                    native_request_id: "question".into(),
                    form: agent_domain::QuestionForm {
                        title: "Choose".into(),
                        schema: json!({"type":"object","properties":{"city":{"type":"string"}}}),
                    },
                }));
                answered.notified().await;
                let _ = tx.send(Ok(DriverEvent::TurnCompleted {
                    summary: "done".into(),
                }));
            });
            Ok(Box::pin(futures_util::stream::unfold(
                rx,
                |mut rx| async move { rx.recv().await.map(|item| (item, rx)) },
            )))
        }
        async fn respond_to_interaction(
            &self,
            _: &SessionHandle,
            id: &str,
            option: &str,
        ) -> Result<(), DriverError> {
            assert_eq!((id, option), ("choice", "once"));
            self.decided.notify_one();
            Ok(())
        }
        async fn respond_to_question(
            &self,
            _: &SessionHandle,
            id: &str,
            answer: agent_domain::QuestionAnswer,
        ) -> Result<(), DriverError> {
            assert_eq!(id, "question");
            assert_eq!(answer.values["city"], "Taipei");
            self.answered.notify_one();
            Ok(())
        }
        async fn interrupt(&self, _: &SessionHandle) -> Result<(), DriverError> {
            Ok(())
        }
        async fn shutdown(&self, _: SessionHandle) -> Result<(), DriverError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn owner_must_delegate_before_viewer_can_approve_or_answer() {
        let a = Computer::boot("viewer").await;
        let b = Computer::boot("owner").await;
        b.core
            .register_driver(Arc::new(Interactive {
                executor: super::ready(&b.core, "test-agent").await,
                decided: Arc::default(),
                answered: Arc::default(),
            }))
            .await;
        let (project, task) = b.project("repo").await;
        a.connect(&b).await;
        let revision = b.status().await["grants"][0]["revision"].clone();
        let delegate =
            |allow: bool| json!({"type":"delegate","key":a.key,"revision":revision,"allow":allow});
        a.call(json!({"type":"send","key":b.key,"turn":{"operation":uuid::Uuid::new_v4().to_string(),"project":project,"version":1,"task":task,"expected":1,"provider":"test-agent","prompt":"interactive"}})).await;
        let read = json!({"type":"conversation","key":b.key,"project":project,"task":task});
        for id in ["choice", "question"] {
            timeout(Duration::from_secs(5), async {
                while !b
                    .core
                    .pending_approvals(&task, 5)
                    .await
                    .unwrap()
                    .iter()
                    .any(|p| p.approval_id == id)
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(
                a.call(read.clone()).await["Conversation"]["approvals"],
                json!([])
            );
            b.call(delegate(true)).await;
            let state = a.call(read.clone()).await;
            let approval = &state["Conversation"]["approvals"][0];
            assert_eq!(approval["approvalId"], id, "{state}");
            let mut response = json!({"taskId":task,"approvalId":id,"optionId":"once","turnId":approval["turnId"],"requestedAtSequence":approval["requestedAtSequence"]});
            if id == "question" {
                response["optionId"] = json!("");
                response["answer"] = json!({"cancelled":false,"values":{"city":"Taipei"}});
            }
            let request = json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":{"kind":"answer","args":{"expected":state["Conversation"]["version"],"response":response}}});
            b.call(delegate(false)).await;
            assert_eq!(
                a.lan.call(&a.core, request.clone()).await.unwrap_err(),
                "Denied"
            );
            b.call(delegate(true)).await;
            let result = a.call(request.clone()).await;
            assert_eq!(result["Runtime"], json!({"data":null}), "{result}");
            assert_eq!(a.call(request).await, result);
            b.call(delegate(false)).await;
        }
        timeout(Duration::from_secs(5), async {
            while a.call(read.clone()).await["Conversation"]["running"] == true {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }
}

#[test]
fn activity_exposes_only_filtered_details_and_opaque_child_links() {
    let activity = super::chat::activity_summary(json!({
        "type":"subagent","childId":"private-handle","details":"history","status":"completed",
        "input":{"description":"read files","command":"secret"},"output":"secret","text":"secret",
    }))
    .unwrap();
    assert_eq!(activity["details"], "history");
    assert_eq!(activity["input"]["description"], "read files");
    assert!(!activity.to_string().contains("private-handle"));
    assert!(!activity.to_string().contains("secret"));
    let child =
        super::chat::activity_summary(json!({"type":"tool","sessionId":"private-handle"})).unwrap();
    assert_eq!(child["sessionId"], activity["childId"]);
    assert!(child["sessionId"].is_string());
}

#[tokio::test]
async fn ssh_menu_uses_the_target_installation_even_if_the_owner_has_the_same_agent() {
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("owner").await;
    let target = agent_domain::TargetId::new();
    let (project, task) = b
        .project_on("demo", "/srv/project".into(), Some(target.clone()))
        .await;
    let local = ready(&b.core, "test-agent").await;
    b.core
        .register_driver(Arc::new(driver_api::FakeDriver::with_executor(
            local.clone(),
        )))
        .await;
    a.connect(&b).await;
    let revision = b.status().await["grants"][0]["revision"].clone();
    b.call(json!({"type":"shareSsh","key":a.key,"revision":revision,"project":project,"version":1,"target":target})).await;
    let query =
        json!({"type":"quota","key":b.key,"project":project,"task":task,"provider":"test-agent"});
    assert_eq!(
        a.lan.call(&a.core, query.clone()).await.unwrap_err(),
        "AgentUnavailable"
    );
    let remote = ready_on(&b.core, "test-agent", Some(target)).await;
    assert_ne!(local, remote);
    b.core
        .register_driver(Arc::new(driver_api::FakeDriver::with_executor(
            remote.clone(),
        )))
        .await;
    b.core
        .register_quota_provider(Arc::new(QuotaProbe(remote)))
        .await;
    let result = a.call(query).await;
    assert_eq!(result["Quota"]["windows"][0]["usedPercent"], 17.0);
}

#[tokio::test]
async fn trust_is_directional_persisted_scoped_and_revocable() {
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("host").await;
    let (project, task) = b.project("one").await;
    let (other, _) = b.project("two").await;
    let (ssh, _) = b
        .project_on(
            "ssh",
            "/srv/app".into(),
            Some(agent_domain::TargetId::new()),
        )
        .await;
    a.connect_as(&b, "perProject", true).await;
    assert_eq!(a.status().await["grants"], json!([]));
    let saved = || {
        serde_json::from_slice::<Config>(
            &std::fs::read(b.lan.directory.join("peers.json")).unwrap(),
        )
        .unwrap()
    };
    assert!(saved().grants[&a.key].trusted);
    let grant = &b.status().await["grants"][0];
    assert_eq!(grant["trusted"], true);
    assert_eq!(grant["delegate"], true);
    assert_eq!(grant["terminal"], "allow");
    let change = |trusted: bool| json!({"type":"trust","key":a.key,"revision":grant["revision"],"trusted":trusted});
    let action = |kind: &str, args: Value| json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":{"kind":kind,"args":args}});
    assert_eq!(
        a.lan
            .call(&a.core, action("devices", json!("browser")))
            .await
            .unwrap_err(),
        "Denied"
    );
    a.call(json!({"type":"ask","key":b.key,"project":project,"version":1}))
        .await;
    let ticket = b.status().await["requests"][0]["id"].clone();
    b.call(json!({"type":"decide","id":ticket,"allow":true}))
        .await;
    assert_eq!(a.read(&b, &other).await.unwrap()["Project"]["chat"], false);
    assert_eq!(a.read(&b, &ssh).await, Err(Error::Denied));
    for device in ["browser", "phone"] {
        let answer = timeout(
            Duration::from_secs(3),
            a.call(action("devices", json!(device))),
        )
        .await
        .unwrap();
        assert_eq!(answer["Runtime"]["data"], true);
    }
    assert_eq!(b.status().await["deviceRequests"], json!([]));
    let mut stale = change(false);
    stale["revision"] = json!("expired");
    assert_eq!(b.lan.call(&b.core, stale).await.unwrap_err(), "Denied");
    b.call(change(false)).await;
    let untrusted = b.status().await;
    assert_eq!(untrusted["grants"][0]["sharing"], false);
    assert_eq!(untrusted["grants"][0]["delegate"], false);
    assert_eq!(untrusted["grants"][0]["terminal"], "ask");
    assert!(!saved().grants[&a.key].trusted);
    assert_eq!(
        a.lan
            .call(&a.core, action("browser", json!({"type":"status"})))
            .await
            .unwrap_err(),
        "Denied"
    );
    assert_eq!(a.read(&b, &project).await.unwrap()["Project"]["chat"], true);
    b.call(change(true)).await;
    assert_eq!(b.status().await["grants"][0]["trusted"], true);
    assert!(serde_json::from_value::<Request>(change(true)).is_err());
}

#[tokio::test]
async fn collaboration_requires_consent_for_direct_and_continued_git_writes() {
    let a = Computer::boot("viewer").await;
    let b = Computer::boot("host").await;
    let (project, task) = b.project("one").await;
    a.connect(&b).await;
    let revision = b.status().await["grants"][0]["revision"].clone();
    b.call(json!({"type":"terminalPolicy","key":a.key,"revision":revision,"policy":"allow"}))
        .await;
    for action in ["commit", "push", "sync", "advance"] {
        let id = uuid::Uuid::new_v4();
        let request = if action == "advance" {
            json!({"operation":"git_advance","arguments":{"taskId":task,"operationId":id}})
        } else {
            json!({"operation":"git_action","arguments":{"taskId":task,"operationId":id,"rootId":"missing","action":action,"message":"demo"}})
        };
        let query = json!({"type":"runtime","key":b.key,"project":project,"task":task,"operation":{"kind":"review","args":request}});
        let deny = async {
            loop {
                let ticket = &b.status().await["deviceRequests"][0];
                if let Some(id) = ticket["id"].as_str() {
                    assert_eq!(ticket["device"], "git");
                    b.call(json!({"type":"deviceDecision","id":id,"allow":false,"always":false}))
                        .await;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let (reply, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(a.call(query), deny)
        })
        .await
        .unwrap();
        assert_eq!(reply["Runtime"]["error"], "GitConsentDenied");
    }
    b.call(json!({"type":"trust","key":a.key,"revision":revision,"trusted":true}))
        .await;
    let host = b.lan.running.lock().await.as_ref().unwrap().shared.clone();
    let grant = host.state.lock().await.config.grants[&a.key].clone();
    let p = catalog::projects(&b.core.bootstrap().await.unwrap())
        .find(|p| p.id == project.as_str())
        .unwrap();
    for device in [
        access::Device::Run,
        access::Device::Terminal,
        access::Device::Preview,
        access::Device::Git,
    ] {
        timeout(
            Duration::from_secs(1),
            host.consent(&a.key, &grant, &p, device, String::new()),
        )
        .await
        .unwrap()
        .unwrap();
    }
}

#[tokio::test]
async fn machine_mention_requires_consent_without_a_project_and_only_returns_its_own_turn() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let driver = Arc::new(driver_api::FakeDriver::with_executor(
        ready(&b.core, "test-agent").await,
    ));
    b.core.register_driver(driver.clone()).await;
    a.connect_with(&b, "perProject").await;
    let page = a.list(&b).await.unwrap();
    assert_eq!(page["Catalog"]["projects"], json!([]));
    assert_eq!(page["Catalog"]["assistants"], json!(["test-agent"]));
    let revision = a.status().await["links"][0]["revision"].clone();
    let operation = uuid::Uuid::new_v4().to_string();
    let mention = |action: Value| {
        json!({"type":"mention","key":b.key,"revision":revision,
        "request":{"target":{"kind":"machine"},"operation":operation,"action":action}})
    };
    let start = mention(json!({"kind":"start","prompt":"check Docker","provider":"test-agent"}));
    let result = mention(json!({"kind":"result"}));
    for allow in [false, true] {
        let decide = async {
            let id = timeout(Duration::from_secs(4), async {
                loop {
                    let status = b.status().await;
                    if let Some(id) = status["deviceRequests"][0]["id"].as_str() {
                        assert_eq!(status["deviceRequests"][0]["device"], "assistant");
                        assert_eq!(status["deviceRequests"][0]["detail"], "check Docker");
                        break id.to_owned();
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            })
            .await
            .unwrap();
            b.call(json!({"type":"deviceDecision","id":id,"allow":allow,"always":false}))
                .await;
        };
        let (reply, _) = tokio::join!(a.lan.call(&a.core, start.clone()), decide);
        if !allow {
            assert_eq!(reply.unwrap_err(), "Rejected");
            assert!(b.core.bootstrap().await.unwrap().tasks.is_empty());
        } else {
            assert!(reply.unwrap()["Sent"]["task"].is_string());
        }
    }
    let answer = wait_mention(&a, &result).await;
    let replay = timeout(Duration::from_secs(3), a.call(start.clone()))
        .await
        .unwrap();
    assert!(replay["Sent"]["task"].is_string());
    let requests = driver.received_requests().await;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].prompt.contains("check Docker"));
    assert!(requests[0].prompt.contains("this computer over the LAN"));
    assert_eq!(answer["question"], "check Docker");
    assert!(!answer["answer"].as_str().unwrap().is_empty());
    let snapshot = b.core.bootstrap().await.unwrap();
    let task = &snapshot.tasks[0];
    assert!(
        task.working_directory
            .as_ref()
            .unwrap()
            .ends_with(task.task_id.as_str())
    );
    assert_eq!(a.list(&b).await.unwrap()["Catalog"]["projects"], json!([]));
    assert_eq!(
        a.call(json!({"type":"history","key":b.key,"offset":0}))
            .await["History"]["tasks"],
        json!([])
    );
    assert_eq!(a.lan.call(&a.core, json!({"type":"conversation","key":b.key,"task":task.task_id,"project":task.project_id})).await.unwrap_err(), "Denied");
    b.call(json!({"type":"trust","key":a.key,"revision":revision,"trusted":true}))
        .await;
    a.call(start.clone()).await;
    assert_eq!(driver.received_requests().await.len(), 1);
    let mut next = start.clone();
    next["request"]["operation"] = json!(uuid::Uuid::new_v4().to_string());
    a.call(next).await;
    assert_eq!(b.core.bootstrap().await.unwrap().tasks.len(), 2);
    b.call(json!({"type":"revoke","key":a.key})).await;
    assert_eq!(a.lan.call(&a.core, result).await.unwrap_err(), "Denied");
}

async fn wait_mention(a: &Computer, result: &Value) -> Value {
    timeout(Duration::from_secs(6), async {
        loop {
            let reply = a.call(result.clone()).await;
            if reply["Mention"]["running"] == false {
                break reply["Mention"].clone();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn project_mention_cannot_follow_another_turn_or_outlive_the_grant() {
    let a = Computer::boot("Mac").await;
    let b = Computer::boot("Windows").await;
    let driver = Arc::new(driver_api::FakeDriver::with_executor(
        ready(&b.core, "test-agent").await,
    ));
    b.core.register_driver(driver.clone()).await;
    let (project, _) = b.project("remote only").await;
    a.connect_with(&b, "perProject").await;
    let revision = a.status().await["links"][0]["revision"].clone();
    let op = uuid::Uuid::new_v4().to_string();
    let request = |action: Value| json!({"type":"mention","key":b.key,"revision":revision,"request":{"operation":op,"target":{"kind":"project","id":project,"version":1},"action":action}});
    let start = request(json!({"kind":"start","prompt":"inspect project","provider":"test-agent"}));
    let result = request(json!({"kind":"result"}));
    assert_eq!(
        a.lan.call(&a.core, start.clone()).await.unwrap_err(),
        "Denied"
    );
    a.call(json!({"type":"ask","key":b.key,"project":project,"version":1}))
        .await;
    let id = b.status().await["requests"][0]["id"].clone();
    b.call(json!({"type":"decide","id":id,"allow":true})).await;
    let sent = a.call(start.clone()).await;
    assert_eq!(a.call(start).await, sent);
    let first = wait_mention(&a, &result).await;
    assert_eq!(first["question"], "inspect project");
    assert_eq!(first["failed"], false);
    let task = &sent["Sent"]["task"];
    let state = a
        .call(json!({"type":"conversation","key":b.key,"project":project,"task":task}))
        .await;
    a.call(json!({"type":"send","key":b.key,"turn":{"operation":uuid::Uuid::new_v4().to_string(),"provider":"test-agent","prompt":"private follow up","project":project,"version":1,"task":task,"expected":state["Conversation"]["version"]}})).await;
    assert_eq!(a.call(result.clone()).await["Mention"], first);
    assert_eq!(
        a.lan
            .call(&a.core, request(json!({"kind":"cancel"})))
            .await
            .unwrap_err(),
        "Conflict"
    );
    b.call(json!({"type":"revokeProject","key":a.key,"revision":revision,"project":project}))
        .await;
    assert_eq!(a.lan.call(&a.core, result).await.unwrap_err(), "Denied");
}
