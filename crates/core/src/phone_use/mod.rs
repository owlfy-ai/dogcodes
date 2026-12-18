//! Conversation-scoped device state shared by the sidebar, paired clients and Agents.
pub(crate) mod acceptance;
mod access;
mod android_input;
mod driver;
mod elements;
mod ios;
mod ios_input;
mod mcp;
mod quality;
mod stream;
mod video;

use crate::Core;
use access::{Attachment, DeviceAccess};
use agent_domain::{TargetId, TaskId};
use agent_runtime::{SharedTarget, local_target};
use driver::Driver;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError, RwLock},
};
use tokio::sync::{Mutex, mpsc, watch};

pub(crate) use mcp::Lease;
pub(crate) static TOOL_NAMES: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
    mcp::catalog()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
});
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

    /// The adb serial of a running emulator or a connected phone.
    fn android_id(&self) -> Result<&str, String> {
        if driver::emulator_port(&self.id).is_none() && !driver::android_serial(&self.id) {
            return Err("Select a running Android device.".into());
        }
        Ok(&self.id)
    }

    /// A phone connected over USB or Wi-Fi rather than an emulator.
    fn physical(&self) -> bool {
        self.platform == Platform::Android && driver::emulator_port(&self.id).is_none()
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
    fn normalized(mut self) -> Result<Self, String> {
        self.validate()?;
        match self.platform {
            Platform::Ios => self.id.make_ascii_uppercase(),
            Platform::Android => {
                if let Some(port) = driver::emulator_port(&self.id) {
                    self.id = format!("emulator-{port}");
                }
            }
        }
        Ok(self)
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
    /// A connected phone, which is always running and cannot be started or stopped here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    physical: bool,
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
    /// Editing keys for the focused field.
    Backspace,
    Delete,
    Tab,
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TouchPhase {
    Begin,
    Move,
    End,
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
    /// One phase of a touch that follows the user's pointer on a local iOS simulator.
    Touch {
        phase: TouchPhase,
        point: Point,
    },
    /// An element from the session's latest screen inspection.
    Tap {
        element: String,
    },
    Fill {
        element: String,
        text: String,
    },
    LongPress {
        element: String,
        #[serde(default, rename = "durationMs")]
        duration_ms: Option<u32>,
    },
    Pinch {
        scale: f64,
    },
    PrepareInspector {
        app: String,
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
    TestIme {
        device: DeviceRef,
        enabled: bool,
    },
    Tools,
    SetupReader,
    Sources,
    /// Passive discovery must not restore or replace the active attachment.
    Discover {
        target: Option<TargetId>,
    },
    /// One UI operation so another reader cannot observe a half-switched host.
    OpenDevice {
        target: Option<TargetId>,
        device: DeviceRef,
        boot: bool,
    },
    Source {
        target: Option<TargetId>,
        follow: bool,
    },
    AllowAgent {
        enabled: bool,
    },
    Manual {
        enabled: bool,
        #[serde(default)]
        owner: Option<String>,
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
    test_ime: bool,
    size: Option<(u32, u32)>,
    snapshot: Option<(u64, elements::Snapshot)>,
    /// The app last launched here, which is likely the one in front.
    app: Option<String>,
    revision: u64,
    agent_open: u64,
}

impl State {
    fn reset_device(&mut self) {
        self.test_ime = false;
        self.size = None;
        self.snapshot = None;
        self.app = None;
        self.revision = self.revision.wrapping_add(1);
    }
}

#[derive(Default)]
enum DeviceSource {
    #[default]
    Project,
    Host(Option<TargetId>),
}

impl DeviceSource {
    fn resolve<'a>(&'a self, workspace: &'a crate::TaskWorkspace) -> Option<&'a TargetId> {
        match self {
            Self::Project => workspace.target_id.as_ref(),
            Self::Host(target) => target.as_ref(),
        }
    }
}

struct Session {
    source: tokio::sync::RwLock<DeviceSource>,
    id: uuid::Uuid,
    state: Mutex<State>,
    // Control requests must be able to interrupt a native input before waiting
    // for the session state lock held by that input.
    attachment: StdMutex<Option<Attachment>>,
    endpoints: Mutex<BTreeMap<String, mcp::Endpoint>>,
    permission: mcp::Permission,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            source: tokio::sync::RwLock::default(),
            id: uuid::Uuid::new_v4(),
            state: Mutex::default(),
            attachment: StdMutex::default(),
            endpoints: Mutex::default(),
            permission: mcp::Permission::default(),
        }
    }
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

    /// Dependency maintenance is scoped to a host, independent of the selected device.
    pub async fn phone_tools(&self, request: Value) -> Result<Value, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            target: Option<TargetId>,
            action: String,
        }
        let Request { target, action } =
            serde_json::from_value(request).map_err(|e| e.to_string())?;
        let driver = self.phone_use.driver(target.as_ref())?;
        match action.as_str() {
            "inspect" => {
                let (tools, ios) = tokio::join!(
                    driver.ios.tools(&driver),
                    driver.run("xcrun", &["--find", "simctl"])
                );
                Ok(json!({"versions":tools?, "ios":ios.is_ok()}))
            }
            "status" => Ok(ios::Hid::status(&driver).await),
            "input" | "reader" => {
                driver.ios.ensure(&driver, action == "reader").await?;
                Ok(Value::Null)
            }
            "updateReader" => {
                driver.ios.setup_reader(&driver).await?;
                Ok(Value::Null)
            }
            _ => Err("Unknown device tool.".into()),
        }
    }

    pub async fn phone_use(&self, task: &TaskId, request: Value) -> Result<Value, String> {
        self.phone_use_in(task, request, None).await
    }

    pub(crate) async fn phone_use_in(
        &self,
        task: &TaskId,
        mut request: Value,
        isolated: Option<crate::TaskWorkspace>,
    ) -> Result<Value, String> {
        let expected = request
            .as_object_mut()
            .and_then(|args| args.remove("expectedTarget"))
            .map(serde_json::from_value::<Option<TargetId>>)
            .transpose()
            .map_err(|e| e.to_string())?;
        let call: Call = serde_json::from_value(request).map_err(|err| err.to_string())?;
        if matches!(call, Call::Status) {
            let session = self.phone_use.sessions.lock().await.get(task).cloned();
            return Ok(match session {
                Some(session) => {
                    let state = session.state.lock().await;
                    session.status(&state)
                }
                None => {
                    json!({"selected":null,"agentEnabled":true,"agentActive":false,"manual":false,"controlBlocked":false,"revision":0,"agentOpen":0})
                }
            });
        }
        let workspace = if let Some(workspace) = isolated {
            workspace
        } else {
            self.repository
                .task_execution_state(task)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("Conversation unavailable.")?
                .workspace
        };
        let session = self.phone_use.session(task).await;
        if let Call::Discover { target } = call {
            let driver = self.phone_use.driver(target.as_ref())?;
            return tokio::time::timeout(std::time::Duration::from_secs(15), driver.list())
                .await
                .map_err(|_| "Device discovery timed out.".to_owned());
        }
        if let Call::OpenDevice {
            target,
            device,
            boot,
        } = call
        {
            let device = device.normalized()?;
            let mut source = session.source.write().await;
            let driver = self.phone_use.driver(target.as_ref())?;
            let changed = source.resolve(&workspace) != target.as_ref();
            if changed {
                if session
                    .attachment()
                    .as_ref()
                    .is_some_and(|a| a.access.owner() == Some(session.id))
                {
                    return Err("Release manual control before switching hosts.".into());
                }
                self.revoke_phone_use(task).await;
            }
            let action = if boot {
                Call::Boot { device }
            } else {
                Call::Select { device }
            };
            let project = target == workspace.target_id;
            // Select/boot binds only after success. A failed launch leaves the old
            // driver and attachment together, with the old turn revoked.
            let result = session
                .execute(
                    &driver,
                    Path::new(if project { workspace.path.as_str() } else { "" }),
                    action,
                    false,
                )
                .await?;
            *source = if project {
                DeviceSource::Project
            } else {
                DeviceSource::Host(target)
            };
            return Ok(result);
        }
        if let Call::Source { target, follow } = call {
            let mut source = session.source.write().await;
            if !follow {
                self.phone_use.driver(target.as_ref())?;
            }
            self.revoke_phone_use(task).await;
            let mut state = session.state.lock().await;
            session.unbind(&mut state, false)?;
            *source = if follow {
                DeviceSource::Project
            } else {
                DeviceSource::Host(target)
            };
            return Ok(session.status(&state));
        }
        let source = session.source.read().await;
        let target = source.resolve(&workspace);
        if matches!(call, Call::Sources) {
            let targets: Vec<_> = self
                .phone_use
                .remote
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .keys()
                .cloned()
                .collect();
            // Detached windows may see display names, never SSH connection settings.
            let mut names = BTreeMap::new();
            if !targets.is_empty()
                && let Ok(saved) = self.execution_targets().await
            {
                for host in saved.targets.targets {
                    if targets.contains(&host.target_id) {
                        names.insert(host.target_id, host.display_name);
                    }
                }
            }
            return Ok(json!({
                "targets":targets, "names":names, "current":target, "project":workspace.target_id,
                "follow":matches!(*source,DeviceSource::Project)
            }));
        }
        if expected.as_ref().is_some_and(|id| id.as_ref() != target) {
            return Err("The active device host changed.".into());
        }
        let adapter = match self.phone_use.driver(target) {
            Ok(driver) => driver,
            // An offline host cannot perform shutdown, but we can still detach locally.
            Err(_) if matches!(call, Call::Close { shutdown: false }) => {
                self.revoke_phone_use(task).await;
                let mut state = session.state.lock().await;
                session.unbind(&mut state, false)?;
                return Ok(session.status(&state));
            }
            Err(error) => return Err(error),
        };
        let root = if target == workspace.target_id.as_ref() {
            &workspace.path
        } else {
            ""
        };
        if let Call::Manual { enabled, owner } = call {
            session.manual(&adapter, enabled, owner).await?;
            let state = session.state.lock().await;
            return Ok(session.status(&state));
        }
        if let Call::AllowAgent { enabled } = call {
            session.permission.allow(enabled);
            let state = session.state.lock().await;
            return Ok(session.status(&state));
        }
        let listing = matches!(call, Call::List);
        let mut result = session
            .execute(&adapter, Path::new(root), call, false)
            .await?;
        if listing {
            result["target"] = json!(target);
        }
        Ok(result)
    }

    /// H.264 preview packets of the device this conversation shows; see `video`.
    pub async fn phone_video(
        &self,
        task: &TaskId,
        device: Value,
    ) -> Result<mpsc::Receiver<Result<Vec<u8>, String>>, String> {
        let device = serde_json::from_value::<DeviceRef>(device)
            .map_err(|e| e.to_string())?
            .normalized()?;
        let workspace = self
            .repository
            .task_execution_state(task)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("Conversation unavailable.")?
            .workspace;
        let session = self.phone_use.session(task).await;
        let driver = {
            let source = session.source.read().await;
            self.phone_use.driver(source.resolve(&workspace))?
        };
        // Like the JPEG preview, only the device bound to this conversation is shown.
        if session
            .bound_access(&driver)
            .is_none_or(|(bound, _)| bound != device)
        {
            return Err("The active simulator changed.".into());
        }
        Ok(video::start(driver, device))
    }

    pub(crate) async fn phone_lease(
        &self,
        task: &TaskId,
        executor: &agent_domain::ExecutorRef,
        workspace: &crate::TaskWorkspace,
    ) -> Option<Lease> {
        let program = self.history_query_program.as_deref()?;
        let session = self.phone_use.session(task).await;
        let source = session.source.read().await;
        let target = source.resolve(workspace);
        if !session.permission.allowed() {
            return None;
        }
        let driver = self.phone_use.driver(target).ok()?;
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
        Some(endpoint.lease(
            driver,
            if target == workspace.target_id.as_ref() {
                PathBuf::from(&workspace.path)
            } else {
                PathBuf::new()
            },
        ))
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
    fn attachment(&self) -> MutexGuard<'_, Option<Attachment>> {
        self.attachment
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes of who controls the attached device, and whether the user controls it now.
    fn control(&self) -> Option<(watch::Receiver<u64>, bool)> {
        self.attachment().as_ref().map(|attached| {
            let changes = attached.access.subscribe();
            (changes, attached.access.owner().is_some())
        })
    }

    fn selected(&self) -> Option<DeviceRef> {
        self.attachment()
            .as_ref()
            .map(|attached| attached.device.clone())
    }

    fn agent_active(&self) -> bool {
        self.permission.allowed()
            && self.endpoints.try_lock().map_or(true, |endpoints| {
                endpoints.values().any(mcp::Endpoint::in_use)
            })
    }

    fn status(&self, state: &State) -> Value {
        let attached = self.attachment();
        let owner = attached
            .as_ref()
            .and_then(|attached| attached.access.owner());
        json!({
            "previewReady":attached.as_ref().is_some_and(|a| {
                a.device.platform == Platform::Ios && a.driver.upgrade().is_some_and(|d| d.ios.running(&a.device.id))
            }),
            "testIme":state.test_ime,"selected":attached.as_ref().map(|attached| &attached.device),
            "agentEnabled":self.permission.allowed(),"agentActive":self.agent_active(),"manual":owner == Some(self.id),
            "controlBlocked":owner.is_some_and(|owner| owner != self.id),
            "revision":state.revision,"agentOpen":state.agent_open
        })
    }

    fn bound_access(&self, driver: &Arc<Driver>) -> Option<(DeviceRef, Arc<DeviceAccess>)> {
        self.attachment()
            .as_ref()
            .filter(|attached| attached.driver.ptr_eq(&Arc::downgrade(driver)))
            .map(|attached| (attached.device.clone(), attached.access.clone()))
    }

    fn unbind(&self, state: &mut State, agent: bool) -> Result<(), String> {
        let mut attachment = self.attachment();
        if agent
            && attachment
                .as_ref()
                .is_some_and(|attached| attached.access.owner() == Some(self.id))
        {
            return Err("The user is controlling this device.".into());
        }
        if attachment.take().is_some() {
            state.reset_device();
        }
        Ok(())
    }

    fn bind(
        &self,
        state: &mut State,
        driver: &Arc<Driver>,
        device: DeviceRef,
        access: Arc<DeviceAccess>,
        agent: bool,
    ) -> Result<(), String> {
        if self
            .bound_access(driver)
            .is_some_and(|(selected, _)| selected == device)
        {
            return Ok(());
        }
        self.unbind(state, agent)?;
        *self.attachment() = Some(Attachment::new(driver, device, access, self.id));
        state.reset_device();
        Ok(())
    }

    async fn restore_attachment(
        &self,
        state: &mut State,
        driver: &Arc<Driver>,
    ) -> Result<(), String> {
        if self.bound_access(driver).is_some() {
            return Ok(());
        }
        if let Some(device) = self.selected() {
            let access = driver.access(&device);
            let _operations = access.operations.lock().await;
            self.bind(state, driver, device, access.clone(), false)?;
        }
        Ok(())
    }

    async fn manual(
        &self,
        driver: &Arc<Driver>,
        enabled: bool,
        owner: Option<String>,
    ) -> Result<(), String> {
        if owner
            .as_ref()
            .is_some_and(|owner| owner.is_empty() || owner.len() > 128)
        {
            return Err("Invalid device control owner.".into());
        }
        if enabled && self.bound_access(driver).is_none() {
            let mut state = self.state.lock().await;
            self.restore_attachment(&mut state, driver).await?;
        }
        let access = {
            let guard = self.attachment();
            let Some(attached) = guard
                .as_ref()
                .filter(|attached| attached.driver.ptr_eq(&Arc::downgrade(driver)))
            else {
                return if enabled {
                    Err("Open a simulator first.".into())
                } else {
                    Ok(())
                };
            };
            attached.access.set_manual(self.id, enabled, owner)?;
            attached.access.clone()
        };
        // The ownership change wakes active writers before we wait for them.
        let _operations = access.operations.lock().await;
        Ok(())
    }

    async fn execute(
        &self,
        driver: &Arc<Driver>,
        root: &Path,
        call: Call,
        agent: bool,
    ) -> Result<Value, String> {
        if matches!(call, Call::SetupReader) && !agent {
            driver.ios.setup_reader(driver).await?;
            return Ok(Value::Null);
        }
        if matches!(call, Call::Tools) && !agent {
            return driver.ios.tools(driver).await;
        }
        if matches!(call, Call::SetupIos) {
            driver.ios.setup(driver).await?;
            return Ok(Value::Null);
        }
        if matches!(call, Call::List) {
            let mut inventory = driver.list().await;
            let mut state = self.state.lock().await;
            self.restore_attachment(&mut state, driver).await?;
            // A stopped Android AVD acquires its adb serial only after it starts.
            if let Some(selected) = self.selected()
                && let Some(name) = selected.id.strip_prefix("avd:")
                && let Some(device) = inventory["devices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|entry| entry["ready"] == true && entry["avd"] == name)
                && let Ok(reference) = serde_json::from_value::<DeviceRef>(
                    json!({"platform":"android","id":device["id"]}),
                )
            {
                let access = driver.access(&reference);
                let _operations = access.operations.lock().await;
                if let Some(attached) = self.attachment().as_mut() {
                    attached.rebind(driver, reference, access.clone())?;
                    state.reset_device();
                }
            }
            inventory["session"] = self.status(&state);
            return Ok(inventory);
        }

        // Native input can take seconds. Preview readers already know the bound
        // device and can share its stream while a writer holds the session lock.
        if let Call::Frame {
            previous,
            preview: true,
        } = &call
            && let Some((device, access)) = self.bound_access(driver)
        {
            let frame = driver.streams.frame(driver, &device).await?;
            let mut state = self.state.try_lock().ok();
            if !self
                .bound_access(driver)
                .is_some_and(|(selected, current)| {
                    selected == device && Arc::ptr_eq(&current, &access)
                })
            {
                return Err("The active simulator changed.".into());
            }
            if let Some(state) = state.as_mut() {
                state.size = Some(frame.size);
            }
            drop(state);
            return Ok(frame.response(&device, previous.as_deref()));
        }
        let mut state = self.state.lock().await;
        if agent
            && matches!(
                call,
                Call::Select { .. } | Call::Boot { .. } | Call::Close { .. }
            )
            && self
                .bound_access(driver)
                .is_some_and(|(_, access)| access.owner() == Some(self.id))
        {
            return Err("The user is controlling this device.".into());
        }
        match &call {
            Call::Status => return Ok(self.status(&state)),
            Call::Select { device } | Call::Boot { device } => {
                let boot = matches!(call, Call::Boot { .. });
                let device = device.clone().normalized()?;
                let access = driver.access(&device);
                if boot {
                    let mut control = access.authorize(self.id, agent, false)?;
                    tokio::select! {
                        biased;
                        () = cancelled(&mut control) => return Err("Device control changed.".into()),
                        result = async {
                            let _operations = access.operations.lock().await;
                            access.invalidate_snapshot();
                            driver.boot(&device).await?;
                            self.bind(&mut state, driver, device, access.clone(), agent)
                        } => result?,
                    }
                } else {
                    let _operations = access.operations.lock().await;
                    self.bind(&mut state, driver, device, access.clone(), agent)?;
                }
                if agent {
                    state.agent_open = state.agent_open.wrapping_add(1);
                }
                return Ok(self.status(&state));
            }
            Call::Close { shutdown: false } => {
                let bound = self.bound_access(driver);
                self.unbind(&mut state, agent)?;
                if let Some((device, access)) = bound {
                    access.cleanup_if_unused(driver, &device).await;
                }
                return Ok(self.status(&state));
            }
            _ => {}
        }
        self.restore_attachment(&mut state, driver).await?;
        let (device, access) = self.bound_access(driver).ok_or("Open a simulator first.")?;
        match call {
            Call::TestIme {
                device: expected,
                enabled,
            } if !agent && expected == device && device.physical() => {
                let _operations = access.operations.lock().await;
                access.authorize(self.id, false, self.agent_active() && enabled)?;
                state.test_ime = enabled;
                if !enabled {
                    driver.ios.close(driver, &device.id).await;
                }
            }
            Call::Stop | Call::Close { shutdown: true } => {
                let mut control =
                    access.authorize(self.id, agent, !agent && self.agent_active())?;
                tokio::select! {
                    biased;
                    () = cancelled(&mut control) => return Err("Device control changed.".into()),
                    result = async {
                        let _operations = access.operations.lock().await;
                        access.invalidate_snapshot();
                        driver.streams.reset(&device).await;
                        if device.platform == Platform::Android {
                            driver.android_input.close(&device.id).await;
                        }
                        driver.stop(&device).await
                    } => result?,
                }
                self.unbind(&mut state, false)?;
            }
            Call::Frame { previous, .. } => {
                let frame = stream::Frame::png(driver.screenshot(&device).await?)?;
                state.size = Some(frame.size);
                return Ok(frame.response(&device, previous.as_deref()));
            }
            Call::Inspect { app } => {
                let _operations = access.operations.lock().await;
                state.snapshot = None;
                if let Some(app) = &app {
                    application(app)?;
                }
                let mut note = None;
                let (mut snapshot, text) = match device.platform {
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
                                    _ => "Use prepareInspector to open an iOS app for its complete element tree.".to_owned(),
                                });
                                let tree = driver.ios.inspect(driver, id).await?;
                                (elements::ios(&tree), tree.to_string())
                            }
                        }
                    }
                    Platform::Android => {
                        let xml = driver.android_xml(&device).await?;
                        (elements::android(&xml), xml)
                    }
                };
                snapshot.stamp();
                let mut summary = snapshot.summary();
                // The input helper reads a full tree on the home screen, but many apps
                // report almost nothing through it.
                let limited =
                    note.is_some() || snapshot.truncated_fields || snapshot.screen == (0, 0);
                if let Some(note) = note.filter(|_| snapshot.elements.len() < 3) {
                    summary.push_str(&note);
                    summary.push_str(" Otherwise use device_screenshot and gesture coordinates.\n");
                }
                let result = json!({
                    "device": device, "limited": limited, "summary": summary,
                    "elements": snapshot.elements,
                    "omitted": snapshot.omitted,
                    "tree": text.chars().take(96_000).collect::<String>(),
                });
                state.snapshot = Some((access.revision(), snapshot));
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
                if expected
                    .map(DeviceRef::normalized)
                    .transpose()?
                    .is_some_and(|expected| expected != device)
                {
                    return Err("The active simulator changed.".into());
                }
                let rotates = matches!(action, Action::Rotate { .. });
                // Remember the app in front for complete iOS element snapshots.
                let front = match &action {
                    Action::Launch { app } | Action::PrepareInspector { app } => {
                        Some(Some(app.clone()))
                    }
                    Action::Terminate { app } if state.app.as_ref() == Some(app) => Some(None),
                    Action::Key { key: Key::Home } => Some(None),
                    _ => None,
                };
                let mut control =
                    access.authorize(self.id, agent, !agent && self.agent_active())?;
                tokio::select! {
                    biased;
                    () = cancelled(&mut control) => return Err("Device control changed.".into()),
                    result = async {
                        let _operations = access.operations.lock().await;
                        if let Action::Tap { element } | Action::LongPress { element, .. } | Action::Fill { element, .. } = &action {
                            let (revision, screen) = state.snapshot.as_ref()
                                .ok_or("Inspect the screen before tapping an element.")?;
                            if *revision != access.revision() {
                                return Err("The device changed. Inspect it again before tapping.".into());
                            }
                            let target = screen.find(element).ok_or("Element reference is stale. Inspect the screen again.")?;
                            if target.disabled { return Err("This element is disabled.".into()); }
                            let (point, size) = (target.center(), screen.screen);
                            state.snapshot = None;
                            access.invalidate_snapshot();
                            let (x,y) = point.pixels(size);
                            match action {
                                Action::LongPress { duration_ms, .. } => {
                                    let duration = duration_ms.unwrap_or(800);
                                    if !(200..=5000).contains(&duration) { return Err("Hold duration must be 200–5000 ms.".into()); }
                                    driver.ios.interact(driver, &device, &["longpress", &x.to_string(), &y.to_string(), &duration.to_string()]).await
                                }
                                Action::Fill { text, .. } => {
                                    if device.physical() && !state.test_ime { return Err("Enable the test keyboard for this phone first.".into()); }
                                    if text.len() > 4096 || text.contains('\0') { return Err("Enter up to 4096 bytes of text.".into()); }
                                    driver.ios.interact(driver, &device, &["fill", &x.to_string(), &y.to_string(), "--", &text]).await
                                }
                                _ => driver.gesture(&device, point, point, size, 300).await,
                            }
                        } else {
                            // A native command can still change the screen if it fails later.
                            state.snapshot = None;
                            access.invalidate_snapshot();
                            if device.physical() && !state.test_ime && matches!(&action,Action::Text{text} if !text.is_ascii()){return Err("Enable the test keyboard for this phone first.".into());}
                            apply(driver, root, &device, driver.videos.size(&device).or(state.size), action, agent).await
                        }
                    } => result?,
                }
                if let Some(front) = front {
                    state.app = front;
                }
                if rotates {
                    state.size = None;
                    state.snapshot = None;
                    driver.streams.reset(&device).await;
                    driver.videos.restart(&device);
                }
            }
            _ => return Err("Unknown device operation.".into()),
        }
        Ok(self.status(&state))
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
    agent: bool,
) -> Result<(), String> {
    match action {
        Action::PrepareInspector { app } => {
            application(&app)?;
            if device.platform != Platform::Ios {
                return Err("Android can inspect the foreground screen directly.".into());
            }
            driver
                .ios
                .prepare_inspector(driver, device.ios_id()?, &app)
                .await?;
        }
        Action::Gesture { start, end } => {
            if !start.valid() || !end.valid() {
                return Err("Touch coordinates must be in 0–1.".into());
            }
            let size = size.ok_or("Capture the screen before sending a gesture.")?;
            // Pointer gestures arrive on release. Keep automation timing stable,
            // but avoid replaying a full 300ms drag for each wheel or touch event.
            driver
                .gesture(device, start, end, size, if agent { 300 } else { 160 })
                .await?;
        }
        Action::Touch { phase, point } => {
            if agent {
                return Err("Agents send whole gestures.".into());
            }
            if !point.valid() {
                return Err("Touch coordinates must be in 0–1.".into());
            }
            driver.touch(device, phase, point, size).await?;
        }
        Action::Key { key } => match device.platform {
            Platform::Ios => driver.ios.key(driver, device.ios_id()?, key).await?,
            Platform::Android => driver.android_key(device, key).await?,
        },
        Action::Text { text } => {
            if text.is_empty() || text.len() > 1024 || text.contains('\0') {
                return Err("Enter text up to 1024 bytes.".into());
            }
            match device.platform {
                Platform::Ios => driver.ios.text(driver, device.ios_id()?, &text).await?,
                Platform::Android => {
                    if !text.is_ascii() {
                        return driver
                            .ios
                            .interact(driver, device, &["type", "--", &text])
                            .await;
                    }
                    driver.android_text(device, &text).await?;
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
            if root.as_os_str().is_empty() {
                return Err("Install requires the project host.".into());
            }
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
            driver.install(device, &driver.join(root, &path)).await?;
        }
        Action::Pinch { scale } => {
            if !(0.1..=10.0).contains(&scale) {
                return Err("Pinch scale must be 0.1–10.".into());
            }
            driver
                .ios
                .interact(driver, device, &["gesture", "pinch", &scale.to_string()])
                .await?;
        }
        Action::Tap { .. } | Action::Fill { .. } | Action::LongPress { .. } => {
            return Err("Inspect the screen before tapping an element.".into());
        }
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
mod tests {
    use super::*;

    async fn select(session: &Session, driver: &Arc<Driver>, device: DeviceRef) -> Value {
        session
            .execute(driver, Path::new("."), Call::Select { device }, false)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn physical_keyboard_is_opt_in_and_cleared_on_switch() {
        let driver = Arc::new(Driver::new(local_target()));
        let session = Session::default();
        let device = DeviceRef {
            platform: Platform::Android,
            id: "test-device-12345".into(),
        };
        select(&session, &driver, device.clone()).await;
        let action = Call::Act {
            action: Action::Text {
                text: "测试".into(),
            },
            device: Some(device.clone()),
        };
        let root = Path::new(".");
        assert!(
            session
                .execute(&driver, root, action, true)
                .await
                .unwrap_err()
                .contains("test keyboard")
        );
        let enable = || Call::TestIme {
            device: device.clone(),
            enabled: true,
        };
        assert!(
            session
                .execute(&driver, root, enable(), true)
                .await
                .is_err()
        );
        assert_eq!(
            session
                .execute(&driver, root, enable(), false)
                .await
                .unwrap()["testIme"],
            true
        );
        let other = DeviceRef {
            platform: Platform::Android,
            id: "test-device-999".into(),
        };
        assert_eq!(select(&session, &driver, other).await["testIme"], false);
        assert!(
            session
                .execute(&driver, root, enable(), false)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn rebind_keeps_manual_client_and_rejects_conflicting_owner() {
        let driver = Arc::new(Driver::new(local_target()));
        let session = Session::default();
        let avd = DeviceRef {
            platform: Platform::Android,
            id: "avd:Pixel".into(),
        };
        let live = DeviceRef {
            platform: Platform::Android,
            id: "emulator-5580".into(),
        };
        select(&session, &driver, avd.clone()).await;
        session
            .manual(&driver, true, Some("view".into()))
            .await
            .unwrap();
        let access = driver.access(&live);
        let rival = Session::default();
        select(&rival, &driver, live.clone()).await;
        rival.manual(&driver, true, None).await.unwrap();
        assert!(
            session
                .attachment()
                .as_mut()
                .unwrap()
                .rebind(&driver, live.clone(), access.clone())
                .is_err()
        );
        assert_eq!(session.selected(), Some(avd));
        rival.manual(&driver, false, None).await.unwrap();
        session
            .attachment()
            .as_mut()
            .unwrap()
            .rebind(&driver, live, access.clone())
            .unwrap();
        session
            .manual(&driver, false, Some("other".into()))
            .await
            .unwrap();
        assert_eq!(access.owner(), Some(session.id));
        session
            .manual(&driver, false, Some("view".into()))
            .await
            .unwrap();
        assert_eq!(access.owner(), None);
    }

    #[tokio::test]
    async fn takeover_blocks_writes_across_conversations_and_inspect_cannot_open_apps() {
        let driver = Arc::new(Driver::new(local_target()));
        let viewer = Session::default();
        let owner = Session::default();
        let mut device = DeviceRef {
            platform: Platform::Ios,
            id: "01234567-abcd-4321-8765-0123456789ab".into(),
        };
        select(&viewer, &driver, device.clone()).await;
        device.id.make_ascii_uppercase();
        select(&owner, &driver, device.clone()).await;
        let access = driver.access(&device);
        let waiting_writer = access.authorize(viewer.id, true, false).unwrap();
        owner
            .manual(&driver, true, Some("desktop-view".into()))
            .await
            .unwrap();
        assert!(waiting_writer.has_changed().unwrap());
        assert!(access.authorize(viewer.id, false, false).is_err());
        assert!(access.authorize(owner.id, false, true).is_ok());
        let root = Path::new(".");
        let status = viewer
            .execute(&driver, root, Call::Status, true)
            .await
            .unwrap();
        assert_eq!(status["controlBlocked"], true);
        assert_eq!(status["manual"], false);

        let app = || "com.example.App".to_owned();
        for (call, error) in [
            (
                Call::Act {
                    action: Action::PrepareInspector { app: app() },
                    device: None,
                },
                "The user is controlling this device.",
            ),
            // No helper has been started, so Inspect must fail without starting
            // either helper or launching the app provided by the agent.
            (
                Call::Inspect { app: Some(app()) },
                "Open the simulator preview or prepare the app inspector first.",
            ),
        ] {
            assert_eq!(
                viewer.execute(&driver, root, call, true).await.unwrap_err(),
                error
            );
        }
        viewer
            .execute(&driver, root, Call::Close { shutdown: false }, true)
            .await
            .unwrap();
        assert_eq!(access.owner(), Some(owner.id));
        owner
            .manual(&driver, false, Some("old-view".into()))
            .await
            .unwrap();
        assert_eq!(access.owner(), Some(owner.id));
        owner
            .manual(&driver, false, Some("desktop-view".into()))
            .await
            .unwrap();
        assert_eq!(access.owner(), None);
        select(&viewer, &driver, device).await;
        assert!(access.authorize(viewer.id, true, false).is_ok());
    }

    #[tokio::test]
    async fn element_refs_expire_after_a_new_snapshot_or_an_action_in_another_conversation() {
        let driver = Arc::new(Driver::new(local_target()));
        let viewer = Session::default();
        let other = Session::default();
        let device = DeviceRef {
            platform: Platform::Android,
            id: "emulator-5554".into(),
        };
        select(&viewer, &driver, device.clone()).await;
        select(&other, &driver, device.clone()).await;
        let access = driver.access(&device);
        let capture = || {
            let mut snapshot =
                elements::android(r#"<node class="Button" text="Open" bounds="[0,0][20,20]" />"#);
            snapshot.stamp();
            snapshot
        };
        let first = capture().elements[0].reference.clone();
        let latest = capture();
        let current = latest.elements[0].reference.clone();
        assert_ne!(first, current);
        viewer.state.lock().await.snapshot = Some((access.revision(), latest));
        let root = Path::new(".");
        let tap = |element| Call::Act {
            action: Action::Tap { element },
            device: None,
        };
        assert_eq!(
            viewer
                .execute(&driver, root, tap(first), true)
                .await
                .unwrap_err(),
            "Element reference is stale. Inspect the screen again."
        );
        // Even failed mutations invalidate cached coordinates. A subprocess
        // might have changed the screen before reporting a failure.
        let invalid = Call::Act {
            action: Action::Launch { app: String::new() },
            device: None,
        };
        assert!(other.execute(&driver, root, invalid, false).await.is_err());
        assert_eq!(
            viewer
                .execute(&driver, root, tap(current), true)
                .await
                .unwrap_err(),
            "The device changed. Inspect it again before tapping."
        );
    }
}

#[cfg(test)]
mod live_checks {
    use super::*;
    use std::time::Duration;

    // Passive probe: no input, images or device content in the test output.
    #[tokio::test]
    #[ignore = "requires an authorized Android device"]
    async fn passive_android_preview() {
        let device = DeviceRef {
            platform: Platform::Android,
            id: std::env::var("DOGCODES_TEST_ANDROID_SERIAL").unwrap(),
        };
        device.validate().unwrap();
        let driver = Arc::new(Driver::new(local_target()));
        let started = std::time::Instant::now();
        let mut previous = None;
        let mut samples = 0;
        let mut first = None;
        let mut bytes = 0;
        while started.elapsed() < Duration::from_secs(6) {
            let frame = driver.streams.frame(&driver, &device).await.unwrap();
            let result = frame.response(&device, None);
            let now = started.elapsed();
            if first.is_none() {
                first = Some(now);
            }
            assert_eq!(result["mimeType"], "image/jpeg");
            if previous.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &frame)) {
                samples += 1;
                bytes += result["image"].as_str().unwrap().len();
                previous = Some(frame);
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        driver.streams.reset(&device).await;
        assert!(samples > 1);
        eprintln!(
            "First frame {first:?}, {samples} captures in {:?}, average base64 bytes {}",
            started.elapsed(),
            bytes / samples
        );
    }

    /// Prints first-frame time, action-to-frame latency and sustained preview fps
    /// for `DOGCODES_TEST_PERF_DEVICE` (`ios:<udid>` or `android:<serial>`), booted.
    #[tokio::test]
    #[ignore = "drives a booted test simulator and prints preview timings"]
    async fn preview_timings() {
        use std::time::Instant;
        let spec = std::env::var("DOGCODES_TEST_PERF_DEVICE").unwrap();
        let (platform, id) = spec.split_once(':').unwrap();
        let platform = if platform == "ios" {
            Platform::Ios
        } else {
            Platform::Android
        };
        let driver = Arc::new(Driver::new(local_target()));
        let session = Session::default();
        let root = Path::new(".");
        let device = DeviceRef {
            platform,
            id: id.into(),
        };
        let started = Instant::now();
        session
            .execute(&driver, root, Call::Select { device }, false)
            .await
            .unwrap();
        let selected = started.elapsed();
        let frame = |previous: Option<String>| {
            let (session, driver) = (&session, &driver);
            async move {
                session
                    .execute(
                        driver,
                        root,
                        Call::Frame {
                            previous,
                            preview: true,
                        },
                        false,
                    )
                    .await
                    .unwrap()
            }
        };
        let first = frame(None).await;
        let first_any = started.elapsed();
        let mut version = first["version"].as_str().unwrap().to_owned();
        let mut first_stream = None;
        while first_stream.is_none() && started.elapsed() < Duration::from_secs(20) {
            let next = frame(Some(version.clone())).await;
            version = next["version"].as_str().unwrap().to_owned();
            if next["live"] == true {
                first_stream = Some(started.elapsed());
            } else {
                tokio::time::sleep(Duration::from_millis(83)).await;
            }
        }
        // Each action changes the screen; poll at 20 ms until the preview shows a new frame.
        let mut latencies = vec![];
        for round in 0..6 {
            let action = if round % 2 == 0 {
                Action::Appearance {
                    appearance: if round % 4 == 0 {
                        Appearance::Dark
                    } else {
                        Appearance::Light
                    },
                }
            } else {
                Action::Key { key: Key::Home }
            };
            if round % 2 == 1 {
                // Home on the home screen does nothing visible: open Settings first.
                let app = if platform == Platform::Ios {
                    "com.apple.Preferences"
                } else {
                    "com.android.settings"
                };
                act(&session, &driver, Action::Launch { app: app.into() })
                    .await
                    .unwrap();
                tokio::time::sleep(Duration::from_secs(2)).await;
                version = frame(None).await["version"].as_str().unwrap().to_owned();
            }
            let sent = Instant::now();
            act(&session, &driver, action).await.unwrap();
            loop {
                let next = frame(Some(version.clone())).await;
                if !next["image"].is_null() {
                    latencies.push(sent.elapsed());
                    break;
                }
                assert!(sent.elapsed() < Duration::from_secs(10), "no new frame");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            version = frame(None).await["version"].as_str().unwrap().to_owned();
        }
        // Sustained: scroll Settings for 5 s while reading at the preview's 33 ms cadence.
        let app = if platform == Platform::Ios {
            "com.apple.Preferences"
        } else {
            "com.android.settings"
        };
        act(&session, &driver, Action::Launch { app: app.into() })
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        // Same conversation must keep presenting frames while it sends gestures.
        let (stop, mut stopped) = tokio::sync::watch::channel(false);
        let scroller = {
            let (session, driver) = (&session, &driver);
            async move {
                let mut up = true;
                while !*stopped.borrow_and_update() {
                    let (a, b) = (Point { x: 0.5, y: 0.75 }, Point { x: 0.5, y: 0.3 });
                    let (start, end) = if up { (a, b) } else { (b, a) };
                    act(session, driver, Action::Gesture { start, end })
                        .await
                        .unwrap();
                    up = !up;
                }
            }
        };
        let reader = async {
            let (window, began) = (Duration::from_secs(5), Instant::now());
            let (mut fresh, mut reads) = (0u32, 0u32);
            while began.elapsed() < window {
                let tick = tokio::time::Instant::now();
                let next = frame(Some(version.clone())).await;
                reads += 1;
                if !next["image"].is_null() {
                    fresh += 1;
                    version = next["version"].as_str().unwrap().to_owned();
                }
                tokio::time::sleep_until(tick + Duration::from_millis(33)).await;
            }
            let _ = stop.send(true);
            (f64::from(fresh) / window.as_secs_f64(), reads)
        };
        let ((fps, reads), ()) = tokio::join!(reader, scroller);
        let _ = act(
            &session,
            &driver,
            Action::Appearance {
                appearance: Appearance::Light,
            },
        )
        .await;
        let _ = act(&session, &driver, Action::Key { key: Key::Home }).await;
        latencies.sort();
        eprintln!(
            "PERF {spec}: select {selected:?}, first frame {first_any:?} ({}), first stream frame {first_stream:?}, \
             action->frame min {:?} median {:?} max {:?}, sustained {fps:.1} new frames/s over {reads} reads",
            first["mimeType"],
            latencies[0],
            latencies[latencies.len() / 2],
            latencies[latencies.len() - 1],
        );
        session
            .execute(&driver, root, Call::Close { shutdown: false }, false)
            .await
            .unwrap();
    }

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
        // Preparing the inspector opens the app and gives it an element reader.
        act(&ios, &driver, Action::Terminate { app: app() })
            .await
            .ok();
        act(&ios, &driver, Action::PrepareInspector { app: app() })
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
                    element: "e9999@1".into()
                }
            )
            .await
            .unwrap_err()
            .contains("Element reference is stale")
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
