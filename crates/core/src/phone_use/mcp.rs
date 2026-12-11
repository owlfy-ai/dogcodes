use super::{Action, Call, DeviceRef, MCP_NAME, Session, cancelled, driver::Driver};
use driver_api::AppMcp;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{Mutex, Semaphore, watch},
    task::{JoinHandle, JoinSet},
};

const REQUEST_LIMIT: u64 = 64 * 1024;

#[derive(Default)]
pub(super) struct Permission {
    allowed: AtomicBool,
    manual: AtomicBool,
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
    pub(super) fn manual(&self, enabled: bool) {
        self.manual.store(enabled, Ordering::Release);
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

pub(super) struct Endpoint {
    descriptor: AppMcp,
    active: watch::Sender<Option<Active>>,
    worker: JoinHandle<()>,
    _directory: tempfile::TempDir,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.revoke();
        self.worker.abort();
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

    pub(super) async fn start(program: &Path, session: &Arc<Session>) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        let token = uuid::Uuid::new_v4().to_string();
        let directory = tempfile::Builder::new()
            .prefix("dogcodes-phone-mcp-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let descriptor = AppMcp {
            name: MCP_NAME.into(),
            command: program.to_string_lossy().into_owned(),
            args: vec!["--phone-mcp".into(), address.to_string(), token.clone()],
            directory: directory.path().to_string_lossy().into_owned(),
        };
        let (active, turns) = watch::channel(None);
        let session = Arc::downgrade(session);
        let worker = tokio::spawn(async move {
            let requests = Arc::new(Requests::default());
            let mut connections = JoinSet::new();
            while let Ok((socket, _)) = listener.accept().await {
                while connections.try_join_next().is_some() {}
                if connections.len() >= 16 {
                    continue;
                }
                let (session, token, turns, requests) = (
                    session.clone(),
                    token.clone(),
                    turns.clone(),
                    requests.clone(),
                );
                connections.spawn(async move {
                    let Some(session) = session.upgrade() else {
                        return;
                    };
                    respond(socket, &token, &session, turns, requests).await;
                });
            }
        });
        Ok(Self {
            descriptor,
            active,
            worker,
            _directory: directory,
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

async fn respond(
    mut socket: TcpStream,
    token: &str,
    session: &Session,
    mut turns: watch::Receiver<Option<Active>>,
    requests: Arc<Requests>,
) {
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
    if input["token"] != token {
        return;
    }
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
            result = dispatch(session, &mut turns, request) => result,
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
            if session.permission.manual.load(Ordering::Acquire)
                && !matches!(
                    call,
                    Call::List | Call::Frame { .. } | Call::Inspect | Call::Apps
                )
            {
                return tool_error("The user is controlling this device.");
            }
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
        "device_close" => Call::Close,
        "device_screenshot" => Call::Frame {
            previous: None,
            preview: false,
        },
        "device_snapshot" => Call::Inspect,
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
        variant("install","path",json!({"type":"string","description":"Project-relative .app or .apk built for the simulator"}))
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
            "Detach the current simulator and leave it powered on.",
            json!({}),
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
            "Inspect the current simulator screen's accessibility hierarchy.",
            json!({}),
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
            "Operate the attached simulator. Touch coordinates are normalized (0–1); use the same start and end for a tap.",
            json!({"action":actions}),
            &["action"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn agent_needs_live_permission_and_yields_to_manual_control() {
        let session = Arc::new(Session::default());
        let endpoint = Endpoint::start(Path::new("dogcodes"), &session)
            .await
            .unwrap();
        let command = json!({"method":"tools/call","params":{"name":"device_close"}});
        assert_eq!(
            dispatch(&session, &mut endpoint.active.subscribe(), &command).await["isError"],
            true
        );
        session.permission.allow(true);
        let lease = endpoint.lease(
            Arc::new(Driver::new(agent_runtime::local_target())),
            ".".into(),
        );
        session.permission.manual(true);
        assert_eq!(
            dispatch(&session, &mut endpoint.active.subscribe(), &command).await["isError"],
            true
        );
        session.permission.manual(false);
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
