//! Conversation-scoped device state shared by the sidebar, paired clients and Agents.
mod driver;
mod ios;
mod mcp;
mod stream;

use crate::Core;
use agent_domain::{TargetId, TaskId};
use agent_runtime::{SharedTarget, local_target};
use base64::{Engine, engine::general_purpose::STANDARD};
use driver::Driver;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    path::{Component, Path, PathBuf},
    sync::{Arc, RwLock},
};
use tokio::sync::{Mutex, watch};

pub(crate) use mcp::Lease;
pub(crate) const MCP_NAME: &str = "dogcodes_phone";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Ios,
    Android,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct DeviceRef {
    pub platform: Platform,
    pub id: String,
}

impl DeviceRef {
    fn ios_id(&self) -> Result<&str, String> {
        let id = &self.id;
        if id.len() != 36 || uuid::Uuid::parse_str(id).is_err() {
            return Err("Invalid iOS Simulator ID.".into());
        }
        Ok(id)
    }

    fn android_id(&self) -> Result<&str, String> {
        driver::emulator_port(&self.id).ok_or("Select a running Android emulator.")?;
        Ok(&self.id)
    }

    fn validate(&self) -> Result<(), String> {
        match self.platform {
            Platform::Ios => {
                self.ios_id()?;
            }
            Platform::Android if self.id.strip_prefix("avd:").is_some_and(driver::avd_name) => {}
            Platform::Android => {
                self.android_id()?;
            }
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Device {
    #[serde(flatten)]
    reference: DeviceRef,
    name: String,
    ready: bool,
    starting: bool,
    avd: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
pub struct Point {
    x: f64,
    y: f64,
}

impl Point {
    fn valid(self) -> bool {
        (0.0..=1.0).contains(&self.x) && (0.0..=1.0).contains(&self.y)
    }

    // Callers validate that coordinates are normalized and the frame dimensions are positive.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn pixels(self, (width, height): (u32, u32)) -> (u32, u32) {
        (
            (self.x * f64::from(width - 1)).round() as u32,
            (self.y * f64::from(height - 1)).round() as u32,
        )
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Key {
    Home,
    Back,
    Recents,
    Lock,
    Enter,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "type", deny_unknown_fields)]
pub enum Action {
    Gesture { start: Point, end: Point },
    Text { text: String },
    Key { key: Key },
    Rotate { orientation: Orientation },
    Appearance { appearance: Appearance },
    Launch { app: String },
    Terminate { app: String },
    OpenUrl { url: String },
    Install { path: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "type", deny_unknown_fields)]
pub enum Call {
    Status,
    List,
    Select {
        device: DeviceRef,
    },
    Boot {
        device: DeviceRef,
    },
    Stop,
    Close,
    Frame {
        #[serde(default)]
        previous: Option<String>,
        #[serde(default)]
        preview: bool,
    },
    Inspect,
    Apps,
    Act {
        action: Action,
        #[serde(default)]
        device: Option<DeviceRef>,
    },
    SetupIos,
    AllowAgent {
        enabled: bool,
    },
    Manual {
        enabled: bool,
    },
}

pub(crate) struct Host {
    local: Arc<Driver>,
    remote: RwLock<BTreeMap<TargetId, Arc<Driver>>>,
    sessions: Mutex<BTreeMap<TaskId, Arc<Session>>>,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            local: Arc::new(Driver::new(local_target())),
            remote: RwLock::default(),
            sessions: Mutex::default(),
        }
    }
}

#[derive(Default)]
struct State {
    device: Option<DeviceRef>,
    agent_enabled: bool,
    manual: bool,
    size: Option<(u32, u32)>,
    revision: u64,
    agent_open: u64,
}

impl State {
    fn selection(&mut self, device: Option<DeviceRef>) {
        if self.device != device {
            self.device = device;
            self.size = None;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn status(&self) -> Value {
        json!({"selected":self.device,"agentEnabled":self.agent_enabled,"manual":self.manual,"revision":self.revision,"agentOpen":self.agent_open})
    }
}

#[derive(Default)]
struct Session {
    state: Mutex<State>,
    endpoints: Mutex<BTreeMap<String, mcp::Endpoint>>,
    // Separate from the state lock so manual takeover or stopping a turn can
    // cancel a call even while an adapter command is waiting.
    permission: mcp::Permission,
}

impl Core {
    pub fn register_phone_target(&self, id: TargetId, target: SharedTarget) {
        self.phone_use
            .remote
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, Arc::new(Driver::new(target)));
    }

    pub fn unregister_phone_target(&self, id: &TargetId) {
        self.phone_use
            .remote
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
    }

    pub async fn phone_use(&self, task: &TaskId, request: Value) -> Result<Value, String> {
        let call: Call = serde_json::from_value(request).map_err(|err| err.to_string())?;
        if matches!(call, Call::Status) {
            let session = self.phone_use.sessions.lock().await.get(task).cloned();
            return Ok(match session {
                Some(session) => session.state.lock().await.status(),
                None => State::default().status(),
            });
        }
        let workspace = self
            .repository
            .task_execution_state(task)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("Conversation unavailable.")?
            .workspace;
        let adapter = self.phone_use.driver(workspace.target_id.as_ref())?;
        let session = self.phone_use.session(task).await;
        if let Call::Manual { enabled } = call {
            session.permission.manual(enabled);
            session.state.lock().await.manual = enabled;
            return Ok(Value::Null);
        }
        if let Call::AllowAgent { enabled } = call {
            session.permission.allow(enabled);
            session.state.lock().await.agent_enabled = enabled;
            return Ok(Value::Null);
        }
        session
            .execute(&adapter, Path::new(&workspace.path), call, false)
            .await
    }

    pub(crate) async fn phone_lease(
        &self,
        task: &TaskId,
        executor: &agent_domain::ExecutorRef,
        workspace: &crate::TaskWorkspace,
    ) -> Option<Lease> {
        let program = self.history_query_program.as_deref()?;
        let session = self.phone_use.session(task).await;
        if !session.permission.allowed() {
            return None;
        }
        let driver = self.phone_use.driver(workspace.target_id.as_ref()).ok()?;
        let mut endpoints = session.endpoints.lock().await;
        let key = serde_json::to_string(executor).ok()?;
        let endpoint = match endpoints.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                entry.insert(mcp::Endpoint::start(program, &session).await.ok()?)
            }
        };
        Some(endpoint.lease(driver, PathBuf::from(&workspace.path)))
    }

    pub(crate) async fn revoke_phone_use(&self, task: &TaskId) {
        let session = self.phone_use.sessions.lock().await.get(task).cloned();
        if let Some(session) = session {
            for endpoint in session.endpoints.lock().await.values() {
                endpoint.revoke();
            }
        }
    }

    pub(crate) async fn remove_phone_use(&self, task: &TaskId) {
        self.phone_use.sessions.lock().await.remove(task);
    }
}

impl Host {
    async fn session(&self, task: &TaskId) -> Arc<Session> {
        self.sessions
            .lock()
            .await
            .entry(task.clone())
            .or_default()
            .clone()
    }

    fn driver(&self, target: Option<&TargetId>) -> Result<Arc<Driver>, String> {
        match target {
            Some(id) => self
                .remote
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(id)
                .cloned()
                .ok_or_else(|| {
                    "Connect to the project's execution target to use its devices.".into()
                }),
            None => Ok(self.local.clone()),
        }
    }
}

impl Session {
    async fn execute(
        &self,
        driver: &Arc<Driver>,
        root: &Path,
        call: Call,
        agent: bool,
    ) -> Result<Value, String> {
        if matches!(call, Call::SetupIos) {
            driver.ios.setup(driver).await?;
            return Ok(Value::Null);
        }
        if matches!(call, Call::List) {
            let mut inventory = driver.list().await;
            let mut state = self.state.lock().await;
            // A stopped Android AVD acquires its adb serial only after it starts.
            if let Some(name) = state
                .device
                .as_ref()
                .and_then(|device| device.id.strip_prefix("avd:"))
                && let Some(device) = inventory["devices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|entry| entry["ready"] == true && entry["avd"] == name)
                && let Ok(reference) = serde_json::from_value::<DeviceRef>(
                    json!({"platform":"android","id":device["id"]}),
                )
            {
                state.selection(Some(reference));
            }
            inventory["session"] = state.status();
            return Ok(inventory);
        }

        let mut state = self.state.lock().await;
        if !agent
            && state.agent_enabled
            && !state.manual
            && matches!(call, Call::Act { .. } | Call::Stop | Call::Boot { .. })
        {
            return Err("Take control in the Device panel before sending input.".into());
        }
        match call {
            Call::Status => return Ok(state.status()),
            Call::Select { device } => {
                device.validate()?;
                state.selection(Some(device));
                if agent {
                    state.agent_open = state.agent_open.wrapping_add(1);
                }
                return Ok(state.status());
            }
            Call::Boot { device } => {
                device.validate()?;
                driver.boot(&device).await?;
                state.selection(Some(device));
                if agent {
                    state.agent_open = state.agent_open.wrapping_add(1);
                }
                return Ok(state.status());
            }
            Call::Close => {
                if let Some(device) = state
                    .device
                    .as_ref()
                    .filter(|device| device.platform == Platform::Ios)
                {
                    driver.ios.close(driver, &device.id).await;
                }
                state.selection(None);
                return Ok(state.status());
            }
            _ => {}
        }
        let device = state.device.clone().ok_or("Open a simulator first.")?;
        match call {
            Call::Stop => {
                driver.streams.reset(&device).await;
                driver.stop(&device).await?;
                state.selection(None);
            }
            Call::Frame { previous, preview } => {
                use sha2::{Digest, Sha256};
                let stream = if preview {
                    driver.streams.frame(driver, &device).await
                } else {
                    None
                };
                let (bytes, size, mime_type) = if let Some(frame) = stream {
                    (frame.bytes, frame.size, "image/jpeg")
                } else {
                    let bytes = driver.screenshot(&device).await?;
                    let size = dimensions(&bytes)?;
                    (Arc::new(bytes), size, "image/png")
                };
                state.size = Some(size);
                let version = format!("{:x}", Sha256::digest(bytes.as_slice()));
                let image = (previous.as_deref() != Some(&version))
                    .then(|| STANDARD.encode(bytes.as_slice()));
                return Ok(
                    json!({"image":image,"version":version,"width":size.0,"height":size.1,"device":device,"mimeType":mime_type}),
                );
            }
            Call::Inspect => {
                let text = match device.platform {
                    Platform::Ios => driver.ios.inspect(driver, device.ios_id()?).await?,
                    Platform::Android => {
                        let file = format!("/data/local/tmp/dogcodes-{}.xml", uuid::Uuid::new_v4());
                        driver
                            .shell(&device, &["uiautomator", "dump", &file])
                            .await?;
                        let xml = driver.shell(&device, &["cat", &file]).await;
                        let _ = driver.shell(&device, &["rm", "-f", &file]).await;
                        String::from_utf8_lossy(&xml?).into_owned()
                    }
                };
                return Ok(json!({"tree":text.chars().take(96_000).collect::<String>()}));
            }
            Call::Apps => {
                let bytes = match device.platform {
                    Platform::Ios => driver.simctl(&["listapps", device.ios_id()?]).await?,
                    Platform::Android => {
                        driver
                            .shell(&device, &["pm", "list", "packages", "-3"])
                            .await?
                    }
                };
                return Ok(
                    json!({"apps":String::from_utf8_lossy(&bytes).chars().take(64_000).collect::<String>()}),
                );
            }
            Call::Act {
                action,
                device: expected,
            } => {
                if expected.is_some_and(|expected| expected != device) {
                    return Err("The active simulator changed.".into());
                }
                let rotates = matches!(action, Action::Rotate { .. });
                apply(driver, root, &device, state.size, action).await?;
                if rotates {
                    state.size = None;
                    driver.streams.reset(&device).await;
                }
            }
            _ => return Err("Unknown device operation.".into()),
        }
        Ok(state.status())
    }
}

fn dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    let read =
        |offset| u32::from_be_bytes(bytes[offset..offset + 4].try_into().expect("PNG header"));
    let (width, height) = (read(16), read(20));
    if (1..=8192).contains(&width) && (1..=8192).contains(&height) {
        Ok((width, height))
    } else {
        Err("Unsupported simulator resolution.".into())
    }
}

async fn apply(
    driver: &Driver,
    root: &Path,
    device: &DeviceRef,
    size: Option<(u32, u32)>,
    action: Action,
) -> Result<(), String> {
    match action {
        Action::Gesture { start, end } => {
            if !start.valid() || !end.valid() {
                return Err("Touch coordinates must be in 0–1.".into());
            }
            let size = size.ok_or("Capture the screen before sending a gesture.")?;
            driver.gesture(device, start, end, size).await?;
        }
        Action::Key { key } => match device.platform {
            Platform::Ios => driver.ios.key(driver, device.ios_id()?, key).await?,
            Platform::Android => {
                driver
                    .shell(
                        device,
                        &[
                            "input",
                            "keyevent",
                            match key {
                                Key::Home => "KEYCODE_HOME",
                                Key::Back => "KEYCODE_BACK",
                                Key::Recents => "KEYCODE_APP_SWITCH",
                                Key::Lock => "KEYCODE_POWER",
                                Key::Enter => "KEYCODE_ENTER",
                            },
                        ],
                    )
                    .await?;
            }
        },
        Action::Text { text } => {
            if text.is_empty() || text.len() > 1024 || text.contains('\0') {
                return Err("Enter text up to 1024 bytes.".into());
            }
            match device.platform {
                Platform::Ios => driver.ios.text(driver, device.ios_id()?, &text).await?,
                Platform::Android => {
                    if !text.is_ascii() {
                        return Err("Android SDK keyboard input supports ASCII. Use the emulator's keyboard for other text.".into());
                    }
                    driver
                        .shell(device, &["input", "text", &text.replace(' ', "%s")])
                        .await?;
                }
            }
        }
        Action::Rotate { orientation } => driver.rotate(device, orientation).await?,
        Action::Appearance { appearance } => driver.appearance(device, appearance).await?,
        Action::Launch { ref app } | Action::Terminate { ref app } => {
            if app.is_empty()
                || app.len() > 255
                || !app
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                || app.starts_with('-')
            {
                return Err("Invalid application identifier.".into());
            }
            match (device.platform, &action) {
                (Platform::Ios, Action::Launch { .. }) => {
                    driver.simctl(&["launch", device.ios_id()?, app]).await?;
                }
                (Platform::Ios, _) => {
                    driver.simctl(&["terminate", device.ios_id()?, app]).await?;
                }
                (Platform::Android, Action::Launch { .. }) => {
                    driver
                        .shell(
                            device,
                            &[
                                "monkey",
                                "-p",
                                app,
                                "-c",
                                "android.intent.category.LAUNCHER",
                                "1",
                            ],
                        )
                        .await?;
                }
                (Platform::Android, _) => {
                    driver.shell(device, &["am", "force-stop", app]).await?;
                }
            }
        }
        Action::OpenUrl { url } => {
            if url.len() > 2048 || !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("Use an HTTP or HTTPS URL.".into());
            }
            match device.platform {
                Platform::Ios => {
                    driver.simctl(&["openurl", device.ios_id()?, &url]).await?;
                }
                Platform::Android => {
                    driver
                        .shell(
                            device,
                            &[
                                "am",
                                "start",
                                "-a",
                                "android.intent.action.VIEW",
                                "-d",
                                &url,
                            ],
                        )
                        .await?;
                }
            }
        }
        Action::Install { path } => {
            let relative = Path::new(&path);
            let extension = match device.platform {
                Platform::Ios => "app",
                Platform::Android => "apk",
            };
            if path.contains(['\\', ':'])
                || relative
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
                || relative
                    .extension()
                    .and_then(|extension| extension.to_str())
                    != Some(extension)
            {
                return Err(format!("Select a project-relative .{extension} build."));
            }
            driver.install(device, &root.join(relative)).await?;
        }
    }
    Ok(())
}

async fn cancelled(channel: &mut watch::Receiver<u64>) {
    let _ = channel.changed().await;
}

#[cfg(test)]
mod live_checks {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    #[ignore = "boots and drives dedicated iOS and Android test simulators"]
    async fn live_simulators() {
        let ios = std::env::var("DOGCODES_TEST_IOS_UDID").unwrap();
        let android = std::env::var("DOGCODES_TEST_ANDROID_AVD").unwrap();
        let driver = Arc::new(Driver::new(local_target()));
        let ios = DeviceRef {
            platform: Platform::Ios,
            id: ios,
        };
        let avd = DeviceRef {
            platform: Platform::Android,
            id: format!("avd:{android}"),
        };
        let root = Path::new(".");
        let i = Session::default();
        let a = Session::default();

        let (setup, start) = tokio::join!(
            i.execute(&driver, root, Call::SetupIos, false),
            a.execute(&driver, root, Call::Boot { device: avd }, false),
        );
        setup.unwrap();
        start.unwrap();

        async fn inspect(session: &Session, driver: &Arc<Driver>, root: &Path) {
            let screen = session
                .execute(
                    driver,
                    root,
                    Call::Frame {
                        previous: None,
                        preview: false,
                    },
                    false,
                )
                .await
                .unwrap();
            assert_eq!(screen["mimeType"], "image/png");
            assert!(screen["width"].as_u64().unwrap() > 0);
            let last = session
                .execute(
                    driver,
                    root,
                    Call::Frame {
                        previous: screen["version"].as_str().map(str::to_owned),
                        preview: false,
                    },
                    false,
                )
                .await
                .unwrap();
            assert_eq!(last["device"], screen["device"]);
        }

        i.execute(
            &driver,
            root,
            Call::Select {
                device: ios.clone(),
            },
            false,
        )
        .await
        .unwrap();
        inspect(&i, &driver, root).await;
        i.execute(
            &driver,
            root,
            Call::Act {
                action: Action::Key { key: Key::Home },
                device: Some(ios.clone()),
            },
            false,
        )
        .await
        .unwrap();
        i.execute(
            &driver,
            root,
            Call::Act {
                action: Action::Gesture {
                    start: Point { x: 0.8, y: 0.55 },
                    end: Point { x: 0.26, y: 0.55 },
                },
                device: Some(ios.clone()),
            },
            false,
        )
        .await
        .unwrap();
        let hierarchy = i
            .execute(&driver, root, Call::Inspect, false)
            .await
            .unwrap();
        assert!(hierarchy["tree"].as_str().unwrap().len() > 100);
        let jpeg = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let frame = i
                    .execute(
                        &driver,
                        root,
                        Call::Frame {
                            previous: None,
                            preview: true,
                        },
                        false,
                    )
                    .await
                    .unwrap();
                if frame["mimeType"] == "image/jpeg" {
                    break frame;
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        })
        .await
        .expect("iOS JPEG stream");
        assert!(jpeg["height"].as_u64().unwrap() > 0);

        let android_ref = tokio::time::timeout(Duration::from_secs(160), async {
            loop {
                let listing = a.execute(&driver, root, Call::List, false).await.unwrap();
                let device = &listing["session"]["selected"];
                if let Ok(reference) = serde_json::from_value::<DeviceRef>(device.clone())
                    && reference.id.starts_with("emulator-")
                    && driver
                        .shell(&reference, &["getprop", "sys.boot_completed"])
                        .await
                        .is_ok_and(|result| String::from_utf8_lossy(&result).trim() == "1")
                {
                    break reference;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        })
        .await
        .expect("Android boot");
        inspect(&a, &driver, root).await;
        a.execute(
            &driver,
            root,
            Call::Act {
                action: Action::Key { key: Key::Home },
                device: Some(android_ref.clone()),
            },
            false,
        )
        .await
        .unwrap();
        a.execute(
            &driver,
            root,
            Call::Act {
                action: Action::Gesture {
                    start: Point { x: 0.5, y: 0.8 },
                    end: Point { x: 0.5, y: 0.26 },
                },
                device: Some(android_ref),
            },
            false,
        )
        .await
        .unwrap();
        if std::env::var_os("DOGCODES_TEST_ANDROID_VIDEO").is_some() {
            let stream = tokio::time::timeout(Duration::from_secs(25), async {
                loop {
                    let frame = a
                        .execute(
                            &driver,
                            root,
                            Call::Frame {
                                previous: None,
                                preview: true,
                            },
                            false,
                        )
                        .await
                        .unwrap();
                    if frame["mimeType"] == "image/jpeg" {
                        break frame;
                    }
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
            })
            .await
            .expect("Android JPEG stream");
            assert!(stream["height"].as_u64().unwrap() > 0);
        }
        a.execute(&driver, root, Call::Stop, false).await.unwrap();
        i.execute(&driver, root, Call::Close, false).await.unwrap();
    }
}
