use super::{Action, Call, DeviceRef, MCP_NAME, Session, cancelled, driver::Driver};
use driver_api::AppMcp;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{Mutex, Semaphore, watch},
    task::JoinHandle,
};

const REQUEST_LIMIT: u64 = 64 * 1024;
const MAX_CONNECTIONS: usize = 32;

pub(super) struct Permission {
    allowed: AtomicBool,
    epoch: watch::Sender<u64>,
}

impl Default for Permission {
    fn default() -> Self {
        Self {
            allowed: AtomicBool::new(true),
            epoch: watch::Sender::default(),
        }
    }
}

impl Permission {
    pub(super) fn allowed(&self) -> bool {
        self.allowed.load(Ordering::Acquire)
    }
    pub(super) fn allow(&self, enabled: bool) {
        self.allowed.store(enabled, Ordering::Release);
        self.epoch
            .send_modify(|epoch| *epoch = epoch.wrapping_add(1));
    }
}

#[derive(Clone)]
struct Active {
    used: Arc<AtomicBool>,
    id: uuid::Uuid,
    driver: Arc<Driver>,
    root: PathBuf,
}

pub(crate) struct Lease {
    pub descriptor: AppMcp,
    id: uuid::Uuid,
    active: watch::Sender<Option<Active>>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.active.send_if_modified(|current| {
            if current.as_ref().is_some_and(|active| active.id == self.id) {
                *current = None;
                true
            } else {
                false
            }
        });
    }
}

type Routes = Arc<StdMutex<BTreeMap<String, Route>>>;

struct Route {
    session: Weak<Session>,
    turns: watch::Receiver<Option<Active>>,
    requests: Arc<Requests>,
}

/// The loopback endpoint every conversation's device MCP proxy connects to.
/// A request names its conversation and executor by the token in the proxy's
/// arguments, so conversations no longer hold a socket each.
pub(super) struct Server {
    address: std::net::SocketAddr,
    directory: tempfile::TempDir,
    routes: Routes,
    worker: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl Server {
    pub(super) async fn start() -> Result<Arc<Self>, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        let directory = tempfile::Builder::new()
            .prefix("dogcodes-phone-mcp-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let routes = Routes::default();
        let accepted = routes.clone();
        let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let worker = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                // A slow device call must not hold up other conversations.
                let Ok(permit) = connections.clone().try_acquire_owned() else {
                    continue;
                };
                let routes = accepted.clone();
                tokio::spawn(async move {
                    respond(socket, &routes).await;
                    drop(permit);
                });
            }
        });
        Ok(Arc::new(Self {
            address,
            directory,
            routes,
            worker,
        }))
    }
}

/// One conversation and executor's route on the shared server. Its token and
/// arguments stay the same across turns, so an agent session can be reused.
pub(super) struct Endpoint {
    descriptor: AppMcp,
    active: watch::Sender<Option<Active>>,
    token: String,
    routes: Routes,
    directory: PathBuf,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.revoke();
        self.routes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.token);
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

impl Endpoint {
    pub(super) fn lease(&self, driver: Arc<Driver>, root: PathBuf) -> Lease {
        let id = uuid::Uuid::new_v4();
        self.active.send_replace(Some(Active {
            id,
            driver,
            root,
            used: Arc::default(),
        }));
        Lease {
            descriptor: self.descriptor.clone(),
            id,
            active: self.active.clone(),
        }
    }

    pub(super) fn in_use(&self) -> bool {
        self.active
            .borrow()
            .as_ref()
            .is_some_and(|turn| turn.used.load(Ordering::Acquire))
    }

    pub(super) fn revoke(&self) {
        self.active.send_replace(None);
    }

    pub(super) fn register(
        server: &Server,
        program: &Path,
        session: &Arc<Session>,
    ) -> Result<Self, String> {
        let token = uuid::Uuid::new_v4().to_string();
        // Its own folder: a driver may write the session's MCP configuration there.
        let directory = server.directory.path().join(&token);
        std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
        let descriptor = AppMcp {
            name: MCP_NAME.into(),
            command: program.to_string_lossy().into_owned(),
            args: vec![
                "--phone-mcp".into(),
                server.address.to_string(),
                token.clone(),
            ],
            directory: directory.to_string_lossy().into_owned(),
        };
        let (active, turns) = watch::channel(None);
        server
            .routes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                token.clone(),
                Route {
                    session: Arc::downgrade(session),
                    turns,
                    requests: Arc::default(),
                },
            );
        Ok(Self {
            descriptor,
            active,
            token,
            routes: server.routes.clone(),
            directory,
        })
    }
}

struct Requests {
    slots: Semaphore,
    calls: Mutex<BTreeMap<(String, String), watch::Sender<u64>>>,
}

impl Default for Requests {
    fn default() -> Self {
        Self {
            slots: Semaphore::new(4),
            calls: Mutex::default(),
        }
    }
}

async fn respond(mut socket: TcpStream, routes: &Routes) {
    let mut line = String::new();
    let read = tokio::time::timeout(
        Duration::from_secs(3),
        BufReader::new((&mut socket).take(REQUEST_LIMIT + 1)).read_line(&mut line),
    )
    .await;
    if !matches!(read, Ok(Ok(length)) if length > 0 && length as u64 <= REQUEST_LIMIT) {
        return;
    }
    let Ok(input) = serde_json::from_str::<Value>(&line) else {
        return;
    };
    let route = input["token"].as_str().and_then(|token| {
        let routes = routes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let route = routes.get(token)?;
        Some((
            route.session.upgrade()?,
            route.turns.clone(),
            route.requests.clone(),
        ))
    });
    let Some((session, mut turns, requests)) = route else {
        let reply = tool_error("Device endpoint unavailable.");
        let _ = tokio::time::timeout(
            Duration::from_secs(8),
            socket.write_all(format!("{}\n", json!({"result":reply})).as_bytes()),
        )
        .await;
        return;
    };
    let client = input["client"].as_str().unwrap_or_default().to_owned();
    let request = &input["request"];
    let reply = if input["cancel"] == true {
        let request_id = input
            .get("requestId")
            .filter(|id| !id.is_null())
            .map(Value::to_string);
        let calls = requests.calls.lock().await;
        for ((owner, id), cancellation) in &*calls {
            if *owner == client && request_id.as_ref().is_none_or(|requested| requested == id) {
                cancellation.send_modify(|generation| *generation += 1);
            }
        }
        json!({})
    } else if let Ok(_slot) = requests.slots.try_acquire() {
        let key = (client, request["id"].to_string());
        let (cancel, mut cancellation) = watch::channel(0_u64);
        {
            let mut calls = requests.calls.lock().await;
            if calls.contains_key(&key) {
                return;
            }
            calls.insert(key.clone(), cancel);
        }
        let result = tokio::select! {
            biased;
            () = cancelled(&mut cancellation) => tool_error("Device call cancelled."),
            result = dispatch(&session, &mut turns, request) => result,
        };
        requests.calls.lock().await.remove(&key);
        result
    } else {
        tool_error("The device endpoint is busy.")
    };
    let _ = tokio::time::timeout(
        Duration::from_secs(8),
        socket.write_all(format!("{}\n", json!({"result":reply})).as_bytes()),
    )
    .await;
}

async fn dispatch(
    session: &Session,
    turns: &mut watch::Receiver<Option<Active>>,
    request: &Value,
) -> Value {
    match request["method"].as_str() {
        Some("initialize") => {
            return json!({
                "protocolVersion": "2024-11-05", "capabilities":{"tools":{}},
                "serverInfo":{"name":MCP_NAME,"version":"1"},
            });
        }
        Some("ping") => return json!({}),
        Some("tools/list") => return json!({"tools":catalog()}),
        Some("tools/call") => {}
        _ => return tool_error("Unknown device tool method."),
    }
    let Some(active) = turns.borrow_and_update().clone() else {
        return tool_error("This Agent turn ended.");
    };
    let mut permission = session.permission.epoch.subscribe();
    if !session.permission.allowed() {
        return tool_error("Device access is disabled for this conversation.");
    }
    // Registering tools or starting an unrelated turn must not lock manual input.
    active.used.store(true, Ordering::Release);
    let params = &request["params"];
    let name = params["name"].as_str().unwrap_or_default();
    let args = &params["arguments"];
    let result = tokio::select! {
        biased;
        _ = turns.changed() => Err("This Agent turn ended.".into()),
        () = cancelled(&mut permission) => Err("Device control changed.".into()),
        result = async {
            if name == "device_find" || name == "device_wait" {
                query(session, &active, args, name == "device_wait").await
            } else {
                session.execute(&active.driver, &active.root, operation(name,args)?, true).await
            }
        } => result,
    };
    match result {
        Ok(result) if name == "device_screenshot" => json!({"content":[
            {"type":"image","mimeType":"image/png","data":result["image"]},
            {"type":"text","text":format!("{} × {}. Gesture coordinates use fractions of the image.",result["width"],result["height"])}
        ]}),
        Ok(result) if name == "device_snapshot" => json!({"content":[{"type":"text","text":format!(
            "Elements on screen. To tap, pass action.type=tap and the full action.element ref (including @version) to device_action. Refresh after any input. Positions are fractions of the screen.\n{}",
            result["summary"].as_str().unwrap_or_default()
        )}]}),
        Ok(result) => json!({"content":[{"type":"text","text":result.to_string()}]}),
        Err(error) => tool_error(&error),
    }
}

fn tool_error(error: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":error}]})
}

async fn query(
    session: &Session,
    active: &Active,
    args: &Value,
    wait: bool,
) -> Result<Value, String> {
    let selector = args["selector"].as_object().ok_or("Provide a selector.")?;
    if selector.is_empty()
        || selector.iter().any(|(key, v)| {
            !matches!(key.as_str(), "text" | "id" | "role") || v.as_str().is_none_or(str::is_empty)
        })
    {
        return Err("Use nonempty text, id or role selector fields.".into());
    }
    let selected = session.selected().ok_or("Open a simulator first.")?;
    // A user who takes control ends the Agent's wait, as revoking access does.
    let (mut control, controlled) = session.control().ok_or("Open a simulator first.")?;
    if controlled {
        return Err("The user is controlling this device.".into());
    }
    let absent = args["absent"] == true;
    let timeout = args
        .get("timeoutMs")
        .map_or(Some(10000), Value::as_u64)
        .filter(|ms| (1..=60000).contains(ms))
        .ok_or("Timeout must be 1–60000 ms.")?;
    let read = async {
        loop {
            let result = session
                .execute(
                    &active.driver,
                    &active.root,
                    Call::Inspect {
                        app: args["app"].as_str().map(str::to_owned),
                    },
                    true,
                )
                .await?;
            if result["device"] != json!(selected) {
                return Err("The active simulator changed.".into());
            }
            let matches: Vec<_> = result["elements"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| {
                    selector.iter().all(|(key, value)| {
                        if key == "text" {
                            e["label"] == *value || e["value"] == *value
                        } else {
                            e[key] == *value
                        }
                    })
                })
                .collect();
            let complete = result["limited"] != true && result["omitted"] == 0;
            if !wait
                || (!absent && !matches.is_empty())
                || (absent && matches.is_empty() && complete)
            {
                return Ok(json!({"matches":matches,"complete":complete}));
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    };
    let read = async {
        tokio::select! {
            biased;
            () = cancelled(&mut control) => Err("Device control changed.".into()),
            result = read => result,
        }
    };
    if wait {
        tokio::time::timeout(Duration::from_millis(timeout), read)
            .await
            .map_err(|_| "Timed out waiting for the device selector.")?
    } else {
        read.await
    }
}

fn operation(name: &str, args: &Value) -> Result<Call, String> {
    Ok(match name {
        "device_list" => Call::List,
        "device_open" => {
            let device: DeviceRef =
                serde_json::from_value(args["device"].clone()).map_err(|e| e.to_string())?;
            if args["boot"] == true {
                Call::Boot { device }
            } else {
                Call::Select { device }
            }
        }
        "device_close" => Call::Close {
            shutdown: args["shutdown"] == true,
        },
        "device_screenshot" => Call::Frame {
            previous: None,
            preview: false,
        },
        "device_snapshot" => Call::Inspect {
            app: args["app"].as_str().map(str::to_owned),
        },
        "device_apps" => Call::Apps,
        "device_action" => {
            let action: Action =
                serde_json::from_value(args["action"].clone()).map_err(|e| e.to_string())?;
            Call::Act {
                action,
                device: None,
            }
        }
        _ => return Err("Unknown device tool.".into()),
    })
}

pub(super) fn catalog() -> Vec<Value> {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name":name,"description":description,"inputSchema":{
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        }})
    };
    let device = json!({"type":"object","required":["platform","id"],"properties":{
        "platform":{"type":"string","enum":["ios","android"]},"id":{"type":"string"}
    }});
    let point = json!({"type":"object","required":["x","y"],"properties":{
        "x":{"type":"number","minimum":0,"maximum":1},"y":{"type":"number","minimum":0,"maximum":1}
    }});
    let variant = |kind: &str, field: &str, definition: Value| json!({"type":"object","required":["type",field],"properties":{"type":{"type":"string","const":kind},(field):definition}});
    let actions = json!({"type":"object","oneOf":[
        {"type":"object","required":["type","start","end"],"properties":{"type":{"type":"string","const":"gesture"},"start":point,"end":point}},
        variant("key","key",json!({"type":"string","enum":["home","back","recents","lock","enter","backspace","delete","tab","left","right","up","down"]})),
        variant("rotate","orientation",json!({"type":"string","enum":["portrait","landscape"]})),
        variant("appearance","appearance",json!({"type":"string","enum":["light","dark"]})),
        variant("text","text",json!({"type":"string","maxLength":1024})),
        variant("launch","app",json!({"type":"string"})),
        variant("terminate","app",json!({"type":"string"})),
        variant("openUrl","url",json!({"type":"string"})),
        variant("install","path",json!({"type":"string","description":"Project-relative .app or .apk built for the simulator"})),
        variant("tap","element",json!({"type":"string","pattern":"^e[0-9]+@[0-9]+$","description":"The full versioned ref from the latest device_snapshot"})),
        {"type":"object","required":["type","element","text"],"properties":{"type":{"type":"string","const":"fill"},"element":{"type":"string"},"text":{"type":"string","maxLength":4096}}},
        {"type":"object","required":["type","element"],"properties":{"type":{"type":"string","const":"longPress"},"element":{"type":"string"},"durationMs":{"type":"integer","minimum":200,"maximum":5000}}},
        variant("pinch","scale",json!({"type":"number","minimum":0.1,"maximum":10})),
        variant("prepareInspector","app",json!({"type":"string","description":"iOS only. Bring this bundle to the foreground and prepare its element reader."})),
        variant("textSize","size",json!({"type":"string","enum":["small","default","large","extraLarge"]})),
        {"type":"object","required":["type","latitude","longitude"],"properties":{"type":{"type":"string","const":"location"},
            "latitude":{"type":"number","minimum":-90,"maximum":90},"longitude":{"type":"number","minimum":-180,"maximum":180}}},
        {"type":"object","required":["type"],"properties":{"type":{"type":"string","const":"clearLocation"}},"description":"iOS only"},
        {"type":"object","required":["type","app","permission","decision"],"properties":{"type":{"type":"string","const":"permission"},
            "app":{"type":"string","description":"Bundle identifier or Android package"},
            "permission":{"type":"string","enum":["camera","microphone","photos","contacts","calendar","reminders","location","notifications","motion","media-library","faceid"]},
            "decision":{"type":"string","enum":["grant","revoke","reset"]}}},
        {"type":"object","required":["type","app","payload"],"description":"iOS only: deliver a push notification",
            "properties":{"type":{"type":"string","const":"push"},"app":{"type":"string"},
            "payload":{"description":"Alert text, or a full APNs payload object","oneOf":[{"type":"string"},{"type":"object"}]}}},
        {"type":"object","required":["type","setting","enabled"],"properties":{"type":{"type":"string","const":"setting"},
            "setting":{"type":"string","enum":["reduceMotion","increaseContrast","reduceTransparency","showBorders","voiceOver","network"],
                "description":"network is Android only; reduceTransparency, showBorders and voiceOver are iOS only"},
            "enabled":{"type":"boolean"}}}
    ]});
    let selector = json!({"type":"object","minProperties":1,"additionalProperties":false,"properties":{"text":{"type":"string"},"id":{"type":"string"},"role":{"type":"string"}}});
    vec![
        tool(
            "device_find",
            "Find elements by exact label/value, identifier or role. Fields combine. Returns versioned refs.",
            json!({"selector":selector,"app":{"type":"string"}}),
            &["selector"],
        ),
        tool(
            "device_wait",
            "Wait for a matching element to appear, or disappear with absent=true.",
            json!({"selector":selector,"app":{"type":"string"},"absent":{"type":"boolean"},"timeoutMs":{"type":"integer","minimum":1,"maximum":60000}}),
            &["selector"],
        ),
        tool(
            "device_list",
            "List simulators on this conversation's execution host.",
            json!({}),
            &[],
        ),
        tool(
            "device_open",
            "Attach a listed simulator to the Device panel. Set boot true for a stopped simulator.",
            json!({"device":device,"boot":{"type":"boolean"}}),
            &["device"],
        ),
        tool(
            "device_close",
            "Detach the current simulator. It stays powered on unless shutdown is true.",
            json!({"shutdown":{"type":"boolean"}}),
            &[],
        ),
        tool(
            "device_screenshot",
            "Read a fresh screenshot of the attached simulator before sending a gesture.",
            json!({}),
            &[],
        ),
        tool(
            "device_snapshot",
            "Read the screen without switching apps. Returns versioned refs, labels, values and positions. On iOS, use device_action with prepareInspector first for the full app tree, then pass the same bundle ID or omit app to read the prepared app.",
            json!({"app":{"type":"string","description":"iOS bundle identifier of the app in front"}}),
            &[],
        ),
        tool(
            "device_apps",
            "List installed apps and application identifiers.",
            json!({}),
            &[],
        ),
        tool(
            "device_action",
            "Operate the attached simulator: tap an element ref from device_snapshot, or send a gesture in normalized (0–1) coordinates with the same start and end for a tap. Also types, presses keys, manages apps, and changes test settings such as text size, location and permissions.",
            json!({"action":actions}),
            &["action"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_tool_models_receive_typed_phone_properties() {
        fn check(value: &Value) {
            if let Some(fields) = value["properties"].as_object() {
                for (name, field) in fields {
                    if name != "payload" {
                        assert!(field["type"].is_string(), "missing type for {name}");
                    }
                    check(field);
                }
            }
            for option in value["oneOf"].as_array().into_iter().flatten() {
                check(option);
            }
        }
        for tool in catalog() {
            check(&tool["inputSchema"]);
        }
    }

    async fn attach(
        device: DeviceRef,
    ) -> (
        Session,
        watch::Sender<Option<Active>>,
        watch::Receiver<Option<Active>>,
    ) {
        let session = Session::default();
        let active = Active {
            used: Arc::default(),
            id: uuid::Uuid::new_v4(),
            driver: Arc::new(Driver::new(agent_runtime::local_target())),
            root: ".".into(),
        };
        let root = active.root.as_path();
        session
            .execute(&active.driver, root, Call::Select { device }, false)
            .await
            .unwrap();
        session.permission.allow(true);
        let (sender, turns) = watch::channel(Some(active));
        (session, sender, turns)
    }

    async fn run(
        session: &Session,
        turns: &mut watch::Receiver<Option<Active>>,
        name: &str,
        args: Value,
    ) -> Value {
        let reply = dispatch(
            session,
            turns,
            &json!({"method":"tools/call","params":{"name":name,"arguments":args}}),
        )
        .await;
        assert_ne!(reply["isError"], true, "{name}: {reply}");
        let text = reply["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }

    #[tokio::test]
    #[ignore = "requires a disposable iOS simulator with the app inspector installed"]
    async fn ios_automation_roundtrip() {
        let (session, _sender, mut turns) = attach(DeviceRef {
            platform: super::super::Platform::Ios,
            id: std::env::var("DOGCODES_TEST_IOS_UDID").unwrap(),
        })
        .await;
        run(
            &session,
            &mut turns,
            "device_action",
            json!({"action":{"type":"prepareInspector","app":"com.apple.Preferences"}}),
        )
        .await;
        let screen = run(
            &session,
            &mut turns,
            "device_find",
            json!({"selector":{"text":"General"}}),
        )
        .await;
        let general = screen["matches"][0]["ref"]
            .as_str()
            .expect("General on an English-language Settings screen");
        run(
            &session,
            &mut turns,
            "device_action",
            json!({"action":{"type":"longPress","element":general,"durationMs":350}}),
        )
        .await;
        run(
            &session,
            &mut turns,
            "device_action",
            json!({"action":{"type":"pinch","scale":1.3}}),
        )
        .await;

        // The long press opened General; restart Settings at its root, which has a search field.
        for action in [
            json!({"type":"terminate","app":"com.apple.Preferences"}),
            json!({"type":"prepareInspector","app":"com.apple.Preferences"}),
        ] {
            run(
                &session,
                &mut turns,
                "device_action",
                json!({ "action": action }),
            )
            .await;
        }
        // Fill the search field by ref, then wait until it reads back exactly.
        let search = run(
            &session,
            &mut turns,
            "device_wait",
            json!({"selector":{"role":"SearchField"},"timeoutMs":30000}),
        )
        .await;
        run(&session,&mut turns,"device_action",json!({"action":{"type":"fill","element":search["matches"][0]["ref"],"text":"Wallpaper"}})).await;
        let filled = run(
            &session,
            &mut turns,
            "device_wait",
            json!({"selector":{"role":"SearchField","text":"Wallpaper"},"timeoutMs":30000}),
        )
        .await;
        assert_eq!(filled["matches"][0]["value"], "Wallpaper", "{filled}");

        // Taking control, or revoking the Agent's access, ends a wait at once.
        let driver = turns.borrow().as_ref().unwrap().driver.clone();
        let never = json!({"method":"tools/call","params":{"name":"device_wait",
            "arguments":{"selector":{"text":"No such element"},"timeoutMs":30000}}});
        let started = std::time::Instant::now();
        let (reply, ()) = tokio::join!(dispatch(&session, &mut turns, &never), async {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            session.manual(&driver, true, None).await.unwrap();
        });
        assert_eq!(
            reply["content"][0]["text"], "Device control changed.",
            "{reply}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        let refused = dispatch(&session, &mut turns, &never).await;
        assert_eq!(
            refused["content"][0]["text"],
            "The user is controlling this device."
        );
        session.manual(&driver, false, None).await.unwrap();
        let started = std::time::Instant::now();
        let (reply, ()) = tokio::join!(dispatch(&session, &mut turns, &never), async {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            session.permission.allow(false);
        });
        assert_eq!(
            reply["content"][0]["text"], "Device control changed.",
            "{reply}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        session.permission.allow(true);
        run(&session, &mut turns, "device_close", json!({})).await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable English-language Android emulator open to Settings"]
    async fn android_automation_roundtrip() {
        let serial = std::env::var("DOGCODES_TEST_ANDROID_SERIAL").unwrap();
        let (session, sender, mut turns) = attach(DeviceRef {
            platform: super::super::Platform::Android,
            id: serial,
        })
        .await;
        let search = run(
            &session,
            &mut turns,
            "device_find",
            json!({"selector":{"text":"Search Settings"}}),
        )
        .await;
        let element = search["matches"][0]["ref"].as_str().unwrap();
        run(
            &session,
            &mut turns,
            "device_action",
            json!({"action":{"type":"tap","element":element}}),
        )
        .await;
        let field = run(
            &session,
            &mut turns,
            "device_wait",
            json!({"selector":{"role":"EditText"},"timeoutMs":30000}),
        )
        .await;
        run(&session,&mut turns,"device_action",json!({"action":{"type":"fill","element":field["matches"][0]["ref"],"text":"设备测试"}})).await;
        run(
            &session,
            &mut turns,
            "device_wait",
            json!({"selector":{"text":"设备测试"},"timeoutMs":30000}),
        )
        .await;
        run(
            &session,
            &mut turns,
            "device_action",
            json!({"action":{"type":"text","text":"完成"}}),
        )
        .await;
        run(
            &session,
            &mut turns,
            "device_wait",
            json!({"selector":{"text":"设备测试"},"absent":true}),
        )
        .await;
        let final_text = run(
            &session,
            &mut turns,
            "device_find",
            json!({"selector":{"text":"设备测试完成"}}),
        )
        .await;
        assert!(!final_text["matches"].as_array().unwrap().is_empty());
        run(
            &session,
            &mut turns,
            "device_action",
            json!({"action":{"type":"longPress","element":final_text["matches"][0]["ref"]}}),
        )
        .await;
        run(
            &session,
            &mut turns,
            "device_action",
            json!({"action":{"type":"pinch","scale":1.5}}),
        )
        .await;
        run(&session, &mut turns, "device_close", json!({})).await;
        drop(sender);
    }

    async fn call(address: &str, token: &str) -> Value {
        let mut socket = TcpStream::connect(address).await.unwrap();
        let line = json!({"token":token,"client":"c","request":{"id":1,"method":"tools/list"}});
        socket
            .write_all(format!("{line}\n").as_bytes())
            .await
            .unwrap();
        let mut reply = String::new();
        BufReader::new(socket).read_line(&mut reply).await.unwrap();
        serde_json::from_str::<Value>(&reply).unwrap()["result"].clone()
    }

    #[tokio::test]
    async fn conversations_share_one_listener_by_token() {
        let server = Server::start().await.unwrap();
        let (first, second) = (Arc::new(Session::default()), Arc::new(Session::default()));
        let one = Endpoint::register(&server, Path::new("dogcodes"), &first).unwrap();
        let two = Endpoint::register(&server, Path::new("dogcodes"), &second).unwrap();
        assert_eq!(one.descriptor.args[1], two.descriptor.args[1]);
        assert_ne!(one.descriptor.args[2], two.descriptor.args[2]);
        assert_ne!(one.descriptor.directory, two.descriptor.directory);
        let (address, token) = (
            one.descriptor.args[1].clone(),
            one.descriptor.args[2].clone(),
        );
        assert!(call(&address, &token).await["tools"].as_array().is_some());
        let directory = PathBuf::from(&one.descriptor.directory);
        assert!(directory.is_dir());
        drop(one);
        assert!(!directory.exists());
        assert_eq!(
            call(&address, &token).await["content"][0]["text"],
            "Device endpoint unavailable."
        );
        // A conversation that went away answers the same, even while its endpoint lingers.
        let token = two.descriptor.args[2].clone();
        drop(second);
        assert_eq!(
            call(&address, &token).await["content"][0]["text"],
            "Device endpoint unavailable."
        );
    }

    #[tokio::test]
    async fn agent_needs_live_permission_and_yields_to_manual_control() {
        let session = Arc::new(Session::default());
        let server = Server::start().await.unwrap();
        let endpoint = Endpoint::register(&server, Path::new("dogcodes"), &session).unwrap();
        let command = json!({"method":"tools/call","params":{"name":"device_close"}});
        assert_eq!(
            dispatch(&session, &mut endpoint.active.subscribe(), &command).await["isError"],
            true
        );
        assert!(session.permission.allowed());
        let driver = Arc::new(Driver::new(agent_runtime::local_target()));
        session
            .execute(
                &driver,
                Path::new("."),
                Call::Select {
                    device: DeviceRef {
                        platform: super::super::Platform::Android,
                        id: "emulator-5554".into(),
                    },
                },
                false,
            )
            .await
            .unwrap();
        let lease = endpoint.lease(driver.clone(), ".".into());
        assert!(!endpoint.in_use());
        session.manual(&driver, true, None).await.unwrap();
        assert_eq!(
            dispatch(&session, &mut endpoint.active.subscribe(), &command).await["isError"],
            true
        );
        session.manual(&driver, false, None).await.unwrap();
        assert!(
            dispatch(&session, &mut endpoint.active.subscribe(), &command)
                .await
                .get("isError")
                .is_none()
        );
        assert!(endpoint.in_use());
        drop(lease);
        assert!(!endpoint.in_use());
        assert_eq!(
            dispatch(&session, &mut endpoint.active.subscribe(), &command).await["isError"],
            true
        );
    }
}
