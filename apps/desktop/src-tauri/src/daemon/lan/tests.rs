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
                .call(&self.core, json!({"type":"approve","id":local["id"]}))
                .await
                .unwrap_err(),
            "Invalid"
        );
        remote["id"].clone()
    }
    async fn connect(&self, other: &Self) {
        let id = self.pair(other).await;
        other.call(json!({"type":"approve","id":id})).await;
        assert_eq!(
            other
                .lan
                .call(&other.core, json!({"type":"approve","id":id}))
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
    async fn read(
        &self,
        other: &Self,
        project: &ProjectId,
        task: Option<&TaskId>,
    ) -> Result<Value> {
        self.lan
            .execute(
                &self.core,
                Call::Read {
                    key: other.key.clone(),
                    project: project.as_str().into(),
                    task: task.map(|t| t.as_str().into()),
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
    assert_eq!(
        a.read(&b, &first, None).await.unwrap()["Project"]["tasks"][0]["title"],
        "task first"
    );
    assert_eq!(
        a.read(&b, &second, None).await.unwrap()["Project"]["tasks"][0]["title"],
        "task second"
    );
    assert_eq!(a.read(&b, &first, Some(&task)).await, Err(Error::Denied));
    assert_eq!(b.list(&a).await, Err(Error::Denied));
    let saved = std::fs::read_to_string(b.lan.directory.join("peers.json")).unwrap();
    assert!(
        serde_json::from_str::<Config>(&saved)
            .unwrap()
            .grants
            .contains_key(&a.key)
    );
    assert!(!saved.contains("private"));
    b.project("added later").await;
    assert_eq!(
        a.list(&b).await.unwrap()["Catalog"]["projects"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    b.call(json!({"type":"messages","key":a.key,"enabled":true}))
        .await;
    assert_eq!(
        a.read(&b, &first, Some(&task)).await.unwrap(),
        json!({"Messages":[]})
    );
    assert_eq!(a.read(&b, &first, Some(&other)).await, Err(Error::Denied));
    b.call(json!({"type":"revoke","key":a.key})).await;
    assert_eq!(a.list(&b).await, Err(Error::Denied));
    assert_eq!(a.read(&b, &first, None).await, Err(Error::Denied));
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
            .call(&b.core, json!({"type":"approve","id":id}))
            .await
            .unwrap_err(),
        "Expired"
    );
    assert_eq!(b.status().await["grants"], json!([]));
    let bad = Request::Read {
        project: "absent".into(),
        link: id.as_str().unwrap().into(),
        task: None,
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
    assert!(a.list(&b).await.is_err());
}

#[test]
fn only_the_desktop_can_manage_lan_and_no_general_rpc_is_accepted() {
    use super::super::access::{MethodAccess, method_access};
    assert_eq!(method_access("lan_control"), Some(MethodAccess::HostOnly));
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

#[tokio::test]
async fn legacy_grants_stay_narrow_until_explicitly_upgraded() {
    let a = Computer::boot("A").await;
    let b = Computer::boot("B").await;
    let (first, task) = b.project("first").await;
    let (second, _) = b.project("second").await;
    a.connect(&b).await;
    let host = b.lan.running.lock().await.as_ref().unwrap().shared.clone();
    let snapshot = catalog::snapshot(&b.core).await.unwrap();
    let original = catalog::projects(&snapshot)
        .find(|p| p.id == first.as_str())
        .unwrap();
    {
        let mut state = host.state.lock().await;
        let id = state.config.grants[&a.key].id.clone();
        let old: Grant =
            serde_json::from_value(json!({"name":"A","id":id,"project":original,"messages":true}))
                .unwrap();
        state.config.grants.insert(a.key.clone(), old);
    }
    assert_eq!(
        a.list(&b).await.unwrap()["Catalog"]["projects"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(a.read(&b, &second, None).await, Err(Error::Denied));
    assert!(a.read(&b, &first, Some(&task)).await.is_ok());
    b.call(json!({"type":"shareAll","key":a.key})).await;
    assert!(a.read(&b, &second, None).await.is_ok());
    assert_eq!(a.read(&b, &first, Some(&task)).await, Err(Error::Denied));
}
