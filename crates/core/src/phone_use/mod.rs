//! Conversation-scoped device state shared by the sidebar, paired clients and Agents.
mod driver;
mod elements;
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
    /// The OS release, such as `iOS 27.0`, when the listing names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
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

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextSize {
    Small,
    Default,
    Large,
    ExtraLarge,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    Camera,
    Microphone,
    Photos,
    Contacts,
    Calendar,
    Reminders,
    Location,
    Notifications,
    Motion,
    MediaLibrary,
    Faceid,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Grant,
    Revoke,
    Reset,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Setting {
    ReduceMotion,
    IncreaseContrast,
    ReduceTransparency,
    ShowBorders,
    VoiceOver,
    Network,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "type", deny_unknown_fields)]
pub enum Action {
    Gesture {
        start: Point,
        end: Point,
    },
    /// An element from the session's latest screen inspection.
    Tap {
        element: String,
    },
    Text {
        text: String,
    },
    Key {
        key: Key,
    },
    Rotate {
        orientation: Orientation,
    },
    Appearance {
        appearance: Appearance,
    },
    Launch {
        app: String,
    },
    Terminate {
        app: String,
    },
    OpenUrl {
        url: String,
    },
    Install {
        path: String,
    },
    TextSize {
        size: TextSize,
    },
    Location {
        latitude: f64,
        longitude: f64,
    },
    ClearLocation,
    Permission {
        app: String,
        permission: Permission,
        decision: Decision,
    },
    Push {
        app: String,
        payload: Value,
    },
    Setting {
        setting: Setting,
        enabled: bool,
    },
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
    Close {
        #[serde(default)]
        shutdown: bool,
    },
    Frame {
        #[serde(default)]
        previous: Option<String>,
        #[serde(default)]
        preview: bool,
    },
    Inspect {
        /// The iOS app in front, for its complete element tree.
        #[serde(default)]
        app: Option<String>,
    },
    Apps,
    Settings,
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
    server: tokio::sync::OnceCell<Arc<mcp::Server>>,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            local: Arc::new(Driver::new(local_target())),
            remote: RwLock::default(),
            sessions: Mutex::default(),
            server: tokio::sync::OnceCell::new(),
        }
    }
}

#[derive(Default)]
struct State {
    device: Option<DeviceRef>,
    agent_enabled: bool,
    manual: bool,
    size: Option<(u32, u32)>,
    snapshot: Option<elements::Snapshot>,
    /// The app last launched here, which is likely the one in front.
    app: Option<String>,
    revision: u64,
    agent_open: u64,
}

impl State {
    fn selection(&mut self, device: Option<DeviceRef>) {
        if self.device != device {
            self.device = device;
            self.size = None;
            self.snapshot = None;
            self.app = None;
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
        let server = self
            .phone_use
            .server
            .get_or_try_init(mcp::Server::start)
            .await
            .ok()?;
        let mut endpoints = session.endpoints.lock().await;
        let key = serde_json::to_string(executor).ok()?;
        let endpoint = match endpoints.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                entry.insert(mcp::Endpoint::register(server, program, &session).ok()?)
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
            && matches!(
                call,
                Call::Act { .. } | Call::Stop | Call::Boot { .. } | Call::Close { shutdown: true }
            )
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
            Call::Close { shutdown } => {
                if let Some(device) = state.device.clone() {
                    if shutdown {
                        driver.streams.reset(&device).await;
                        driver.stop(&device).await?;
                    } else if device.platform == Platform::Ios {
                        driver.ios.close(driver, &device.id).await;
                    }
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
            Call::Inspect { app } => {
                if let Some(app) = &app {
                    application(app)?;
                }
                let mut note = None;
                let (snapshot, text) = match device.platform {
                    Platform::Ios => {
                        let id = device.ios_id()?;
                        let app = app.or_else(|| state.app.clone());
                        let read = match &app {
                            Some(app) => Some(driver.ios.snapshot(driver, id, app).await),
                            None => None,
                        };
                        match read {
                            Some(Ok(data)) => (elements::ios_reader(&data), data.to_string()),
                            fallback => {
                                note = Some(match fallback {
                                    Some(Err(error)) => format!(
                                        "The app's element reader failed ({error}). Listed what the simulator reports instead."
                                    ),
                                    _ => "Pass the app's bundle ID as app for its complete element tree.".to_owned(),
                                });
                                let tree = driver.ios.inspect(driver, id).await?;
                                (elements::ios(&tree), tree.to_string())
                            }
                        }
                    }
                    Platform::Android => {
                        let file = format!("/data/local/tmp/dogcodes-{}.xml", uuid::Uuid::new_v4());
                        driver
                            .shell(&device, &["uiautomator", "dump", &file])
                            .await?;
                        let xml = driver.shell(&device, &["cat", &file]).await;
                        let _ = driver.shell(&device, &["rm", "-f", &file]).await;
                        let xml = String::from_utf8_lossy(&xml?).into_owned();
                        (elements::android(&xml), xml)
                    }
                };
                let mut summary = snapshot.summary();
                // The input helper reads a full tree on the home screen, but many apps
                // report almost nothing through it.
                if let Some(note) = note.filter(|_| snapshot.elements.len() < 3) {
                    summary.push_str(&note);
                    summary.push_str(" Otherwise use device_screenshot and gesture coordinates.\n");
                }
                let result = json!({
                    "summary": summary,
                    "elements": snapshot.elements,
                    "omitted": snapshot.omitted,
                    "tree": text.chars().take(96_000).collect::<String>(),
                });
                state.snapshot = Some(snapshot);
                return Ok(result);
            }
            Call::Settings => return driver.settings(&device).await,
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
                // Remember the app in front for complete iOS element snapshots.
                let front = match &action {
                    Action::Launch { app } => Some(Some(app.clone())),
                    Action::Terminate { app } if state.app.as_ref() == Some(app) => Some(None),
                    Action::Key { key: Key::Home } => Some(None),
                    _ => None,
                };
                if let Action::Tap { element } = &action {
                    let snapshot = state
                        .snapshot
                        .as_ref()
                        .ok_or("Inspect the screen before tapping an element.")?;
                    let target = snapshot.find(element).ok_or_else(|| {
                        format!("No element {element} in the latest screen inspection.")
                    })?;
                    let point = target.center();
                    driver
                        .gesture(&device, point, point, snapshot.screen)
                        .await?;
                } else {
                    apply(driver, root, &device, state.size, action).await?;
                }
                if let Some(front) = front {
                    state.app = front;
                }
                if rotates {
                    state.size = None;
                    state.snapshot = None;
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
            application(app)?;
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
        Action::Tap { .. } => return Err("Inspect the screen before tapping an element.".into()),
        Action::TextSize { size } => driver.text_size(device, size).await?,
        Action::Location {
            latitude,
            longitude,
        } => {
            if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
                return Err("Use a latitude in -90–90 and a longitude in -180–180.".into());
            }
            driver.location(device, Some((latitude, longitude))).await?;
        }
        Action::ClearLocation => driver.location(device, None).await?,
        Action::Permission {
            app,
            permission,
            decision,
        } => {
            application(&app)?;
            driver
                .permission(device, &app, permission, decision)
                .await?;
        }
        Action::Push { app, payload } => {
            application(&app)?;
            let payload = match payload {
                Value::String(text) if !text.trim().is_empty() => json!({"aps":{"alert":text}}),
                payload @ Value::Object(_) => payload,
                _ => return Err("Send a message or an APNs payload object.".into()),
            };
            let payload = payload.to_string();
            // The APNs limit for a regular notification.
            if payload.len() > 4096 {
                return Err("Notification payloads are limited to 4 KB.".into());
            }
            driver.push(device, &app, &payload).await?;
        }
        Action::Setting { setting, enabled } => driver.setting(device, setting, enabled).await?,
    }
    Ok(())
}

fn application(app: &str) -> Result<(), String> {
    if app.is_empty()
        || app.len() > 255
        || !app
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || app.starts_with('-')
    {
        return Err("Invalid application identifier.".into());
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
            .execute(&driver, root, Call::Inspect { app: None }, false)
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
        i.execute(&driver, root, Call::Close { shutdown: false }, false)
            .await
            .unwrap();
    }

    async fn act(session: &Session, driver: &Arc<Driver>, action: Action) -> Result<Value, String> {
        session
            .execute(
                driver,
                Path::new("."),
                Call::Act {
                    action,
                    device: None,
                },
                false,
            )
            .await
    }

    async fn output(driver: &Driver, program: &str, args: &[&str]) -> String {
        String::from_utf8_lossy(&driver.run(program, args).await.unwrap())
            .trim()
            .to_owned()
    }

    /// Inspects until an element with this label appears, and returns its ref.
    async fn element(session: &Session, driver: &Arc<Driver>, label: &str) -> String {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let screen = session
                    .execute(driver, Path::new("."), Call::Inspect { app: None }, false)
                    .await
                    .unwrap();
                if let Some(found) = screen["elements"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|element| element["label"] == label)
                {
                    break found["ref"].as_str().unwrap().to_owned();
                }
                tokio::time::sleep(Duration::from_millis(700)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{label} on screen"))
    }

    /// Element taps and test settings on simulators that are already running.
    #[tokio::test]
    #[ignore = "drives a booted iOS simulator and a running Android emulator"]
    async fn live_elements_and_settings() {
        let driver = Arc::new(Driver::new(local_target()));
        let root = Path::new(".");

        let udid = std::env::var("DOGCODES_TEST_IOS_UDID").unwrap();
        let ios = Session::default();
        let device = DeviceRef {
            platform: Platform::Ios,
            id: udid.clone(),
        };
        ios.execute(&driver, root, Call::Select { device }, false)
            .await
            .unwrap();
        let app = || "com.apple.Preferences".to_owned();
        // Inside an app the element reader supplies the tree; the launch names the app.
        act(&ios, &driver, Action::Terminate { app: app() })
            .await
            .ok();
        act(&ios, &driver, Action::Launch { app: app() })
            .await
            .unwrap();
        let general = element(&ios, &driver, "General").await;
        act(&ios, &driver, Action::Tap { element: general })
            .await
            .unwrap();
        element(&ios, &driver, "About").await;
        act(&ios, &driver, Action::Terminate { app: app() })
            .await
            .unwrap();
        // A second Home press shows the first page, where the Maps widget is.
        for _ in 0..2 {
            act(&ios, &driver, Action::Key { key: Key::Home })
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let maps = element(&ios, &driver, "Maps").await;
        act(&ios, &driver, Action::Tap { element: maps })
            .await
            .unwrap();
        // Maps is in front once the home screen's widgets are gone.
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let screen = ios
                    .execute(&driver, root, Call::Inspect { app: None }, false)
                    .await
                    .unwrap();
                if !screen["elements"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|element| element["label"] == "Calendar")
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(700)).await;
            }
        })
        .await
        .expect("tapping the Maps element opens Maps");
        assert!(
            act(
                &ios,
                &driver,
                Action::Tap {
                    element: "e9999".into()
                }
            )
            .await
            .unwrap_err()
            .contains("No element e9999")
        );

        act(
            &ios,
            &driver,
            Action::TextSize {
                size: TextSize::ExtraLarge,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            output(&driver, "xcrun", &["simctl", "ui", &udid, "content_size"]).await,
            "accessibility-large"
        );
        act(
            &ios,
            &driver,
            Action::TextSize {
                size: TextSize::Default,
            },
        )
        .await
        .unwrap();
        for (setting, read) in [
            (Setting::IncreaseContrast, None),
            (Setting::ReduceMotion, Some("reduce-motion")),
            (Setting::VoiceOver, Some("voiceover")),
        ] {
            act(
                &ios,
                &driver,
                Action::Setting {
                    setting,
                    enabled: true,
                },
            )
            .await
            .unwrap();
            if let Some(option) = read {
                let entry = ios::Hid::entry_path(&driver).unwrap();
                let entry = entry.to_str().unwrap();
                assert_eq!(
                    output(&driver, "node", &[entry, "ui", option, "-d", &udid]).await,
                    "on"
                );
            } else {
                assert_eq!(
                    output(
                        &driver,
                        "xcrun",
                        &["simctl", "ui", &udid, "increase_contrast"]
                    )
                    .await,
                    "enabled"
                );
            }
            act(
                &ios,
                &driver,
                Action::Setting {
                    setting,
                    enabled: false,
                },
            )
            .await
            .unwrap();
        }
        assert!(
            act(
                &ios,
                &driver,
                Action::Setting {
                    setting: Setting::Network,
                    enabled: false
                }
            )
            .await
            .is_err()
        );
        act(
            &ios,
            &driver,
            Action::Location {
                latitude: 37.3349,
                longitude: -122.009,
            },
        )
        .await
        .unwrap();
        act(&ios, &driver, Action::ClearLocation).await.unwrap();
        assert!(
            act(
                &ios,
                &driver,
                Action::Location {
                    latitude: 91.0,
                    longitude: 0.0
                }
            )
            .await
            .is_err()
        );
        for permission in [
            Permission::Location,
            Permission::Photos,
            Permission::Notifications,
        ] {
            act(
                &ios,
                &driver,
                Action::Permission {
                    app: "com.apple.Maps".into(),
                    permission,
                    decision: Decision::Grant,
                },
            )
            .await
            .unwrap();
            act(
                &ios,
                &driver,
                Action::Permission {
                    app: "com.apple.Maps".into(),
                    permission,
                    decision: Decision::Reset,
                },
            )
            .await
            .unwrap();
        }
        act(
            &ios,
            &driver,
            Action::Push {
                app: app(),
                payload: json!("DogCodes test notification"),
            },
        )
        .await
        .unwrap();
        act(
            &ios,
            &driver,
            Action::Push {
                app: app(),
                payload: json!({"aps":{"alert":{"title":"T","body":"B"}}}),
            },
        )
        .await
        .unwrap();
        assert!(
            act(
                &ios,
                &driver,
                Action::Push {
                    app: app(),
                    payload: json!(3)
                }
            )
            .await
            .is_err()
        );
        let settings = ios
            .execute(&driver, root, Call::Settings, false)
            .await
            .unwrap();
        assert_eq!(settings["textSize"], "default");
        assert_eq!(settings["reduceMotion"], false);
        assert_eq!(settings["voiceOver"], false);
        act(&ios, &driver, Action::Key { key: Key::Home })
            .await
            .unwrap();
        ios.execute(&driver, root, Call::Close { shutdown: false }, false)
            .await
            .unwrap();

        let serial = std::env::var("DOGCODES_TEST_ANDROID_SERIAL").unwrap();
        let android = Session::default();
        let device = DeviceRef {
            platform: Platform::Android,
            id: serial.clone(),
        };
        android
            .execute(
                &driver,
                root,
                Call::Select {
                    device: device.clone(),
                },
                false,
            )
            .await
            .unwrap();
        let settings = || "com.android.settings".to_owned();
        act(&android, &driver, Action::Terminate { app: settings() })
            .await
            .unwrap();
        act(&android, &driver, Action::Launch { app: settings() })
            .await
            .unwrap();
        let network = element(&android, &driver, "Network & internet").await;
        act(&android, &driver, Action::Tap { element: network })
            .await
            .unwrap();
        element(&android, &driver, "Internet").await;
        let get = |namespace: &'static str, key: &'static str| {
            let (driver, device) = (driver.clone(), device.clone());
            async move {
                String::from_utf8_lossy(
                    &driver
                        .shell(&device, &["settings", "get", namespace, key])
                        .await
                        .unwrap(),
                )
                .trim()
                .to_owned()
            }
        };
        act(
            &android,
            &driver,
            Action::TextSize {
                size: TextSize::Large,
            },
        )
        .await
        .unwrap();
        assert_eq!(get("system", "font_scale").await, "1.15");
        act(
            &android,
            &driver,
            Action::TextSize {
                size: TextSize::Default,
            },
        )
        .await
        .unwrap();
        assert_eq!(get("system", "font_scale").await, "1.0");
        act(
            &android,
            &driver,
            Action::Setting {
                setting: Setting::ReduceMotion,
                enabled: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(get("global", "animator_duration_scale").await, "0");
        act(
            &android,
            &driver,
            Action::Setting {
                setting: Setting::ReduceMotion,
                enabled: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(get("global", "animator_duration_scale").await, "1");
        act(
            &android,
            &driver,
            Action::Setting {
                setting: Setting::Network,
                enabled: false,
            },
        )
        .await
        .unwrap();
        act(
            &android,
            &driver,
            Action::Setting {
                setting: Setting::Network,
                enabled: true,
            },
        )
        .await
        .unwrap();
        assert!(
            act(
                &android,
                &driver,
                Action::Setting {
                    setting: Setting::VoiceOver,
                    enabled: true
                }
            )
            .await
            .is_err()
        );
        act(
            &android,
            &driver,
            Action::Location {
                latitude: 25.033,
                longitude: 121.5654,
            },
        )
        .await
        .unwrap();
        assert!(act(&android, &driver, Action::ClearLocation).await.is_err());
        for decision in [Decision::Grant, Decision::Revoke] {
            act(
                &android,
                &driver,
                Action::Permission {
                    app: "com.android.chrome".into(),
                    permission: Permission::Camera,
                    decision,
                },
            )
            .await
            .unwrap();
        }
        assert!(
            act(
                &android,
                &driver,
                Action::Push {
                    app: settings(),
                    payload: json!("x")
                }
            )
            .await
            .is_err()
        );
        let settings = android
            .execute(&driver, root, Call::Settings, false)
            .await
            .unwrap();
        assert_eq!(settings["textSize"], "default");
        assert_eq!(settings["reduceMotion"], false);
        assert_eq!(settings["network"], true);
        act(&android, &driver, Action::Key { key: Key::Home })
            .await
            .unwrap();
        android
            .execute(&driver, root, Call::Close { shutdown: false }, false)
            .await
            .unwrap();
    }
}
