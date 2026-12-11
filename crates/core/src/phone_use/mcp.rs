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

#[derive(Default)]
pub(super) struct Permission {
    allowed: AtomicBool,
    epoch: watch::Sender<u64>,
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
        self.active.send_replace(Some(Active { id, driver, root }));
        Lease {
            descriptor: self.descriptor.clone(),
            id,
            active: self.active.clone(),
        }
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
    let params = &request["params"];
    let name = params["name"].as_str().unwrap_or_default();
    let result = match operation(name, &params["arguments"]) {
        Ok(call) => {
            tokio::select! {
                biased;
                _ = turns.changed() => Err("This Agent turn ended.".into()),
                () = cancelled(&mut permission) => Err("Device control changed.".into()),
                result = session.execute(&active.driver, &active.root, call, true) => result,
            }
        }
        Err(error) => Err(error),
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

fn catalog() -> Vec<Value> {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name":name,"description":description,"inputSchema":{
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        }})
    };
    let device = json!({"type":"object","required":["platform","id"],"properties":{
        "platform":{"enum":["ios","android"]},"id":{"type":"string"}
    }});
    let point = json!({"type":"object","required":["x","y"],"properties":{
        "x":{"type":"number","minimum":0,"maximum":1},"y":{"type":"number","minimum":0,"maximum":1}
    }});
    let variant = |kind: &str, field: &str, definition: Value| json!({"type":"object","required":["type",field],"properties":{"type":{"const":kind},(field):definition}});
    let actions = json!({"oneOf":[
        {"type":"object","required":["type","start","end"],"properties":{"type":{"const":"gesture"},"start":point,"end":point}},
        variant("key","key",json!({"enum":["home","back","recents","lock","enter"]})),
        variant("rotate","orientation",json!({"enum":["portrait","landscape"]})),
        variant("appearance","appearance",json!({"enum":["light","dark"]})),
        variant("text","text",json!({"type":"string","maxLength":1024})),
        variant("launch","app",json!({"type":"string"})),
        variant("terminate","app",json!({"type":"string"})),
        variant("openUrl","url",json!({"type":"string"})),
        variant("install","path",json!({"type":"string","description":"Project-relative .app or .apk built for the simulator"})),
        variant("tap","element",json!({"type":"string","pattern":"^e[0-9]+@[0-9]+$","description":"The full versioned ref from the latest device_snapshot"})),
        variant("prepareInspector","app",json!({"type":"string","description":"iOS only. Bring this bundle to the foreground and prepare its element reader."})),
        variant("textSize","size",json!({"enum":["small","default","large","extraLarge"]})),
        {"type":"object","required":["type","latitude","longitude"],"properties":{"type":{"const":"location"},
            "latitude":{"type":"number","minimum":-90,"maximum":90},"longitude":{"type":"number","minimum":-180,"maximum":180}}},
        {"type":"object","required":["type"],"properties":{"type":{"const":"clearLocation"}},"description":"iOS only"},
        {"type":"object","required":["type","app","permission","decision"],"properties":{"type":{"const":"permission"},
            "app":{"type":"string","description":"Bundle identifier or Android package"},
            "permission":{"enum":["camera","microphone","photos","contacts","calendar","reminders","location","notifications","motion","media-library","faceid"]},
            "decision":{"enum":["grant","revoke","reset"]}}},
        {"type":"object","required":["type","app","payload"],"description":"iOS only: deliver a push notification",
            "properties":{"type":{"const":"push"},"app":{"type":"string"},
            "payload":{"description":"Alert text, or a full APNs payload object","oneOf":[{"type":"string"},{"type":"object"}]}}},
        {"type":"object","required":["type","setting","enabled"],"properties":{"type":{"const":"setting"},
            "setting":{"enum":["reduceMotion","increaseContrast","reduceTransparency","showBorders","voiceOver","network"],
                "description":"network is Android only; reduceTransparency, showBorders and voiceOver are iOS only"},
            "enabled":{"type":"boolean"}}}
    ]});
    vec![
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
        session.permission.allow(true);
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
        drop(lease);
        assert_eq!(
            dispatch(&session, &mut endpoint.active.subscribe(), &command).await["isError"],
            true
        );
    }
}
