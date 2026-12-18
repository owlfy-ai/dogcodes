//! A conversation-owned Chromium page shared by its local Agent and the desktop.
pub(crate) mod acceptance;
mod activity;
mod annotations;
mod chromium;
mod diagnostics;
mod live_picker;
mod profiles;
pub mod runtime;
mod snapshot;
pub(crate) mod ssh_preview;
mod tools;

use crate::Core;
use agent_domain::{ExecutorRef, TargetId, TaskId};
use agent_runtime::SharedTarget;
use chromium::Browser;
use driver_api::AppMcp;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::{Mutex, Semaphore},
};

pub(crate) const MAX_PAGES: usize = 4;
type BrowserTargets = Arc<RwLock<BTreeMap<TargetId, SharedTarget>>>;
pub(crate) static TOOL_NAMES: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
    tools::catalog()["tools"]
        .as_array()
        .unwrap()
        .clone()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
});
pub(crate) const MCP_NAME: &str = "dogcodes_browser";

pub(crate) struct Host {
    policy: Arc<Mutex<BTreeMap<String, bool>>>,
    program: Option<PathBuf>,
    profiles: Option<PathBuf>,
    targets: BrowserTargets,
    tasks: Mutex<BTreeMap<TaskId, Arc<TaskBrowser>>>,
    slots: Arc<Semaphore>,
    /// One loopback listener for every conversation, started on first use.
    server: tokio::sync::OnceCell<Arc<Server>>,
    /// Whether each connected execution target has Chromium, and when it was checked.
    remote_chromium: StdMutex<BTreeMap<TargetId, (bool, std::time::Instant)>>,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            policy: Arc::default(),
            program: None,
            profiles: None,
            targets: BrowserTargets::default(),
            tasks: Mutex::default(),
            slots: Arc::new(Semaphore::new(MAX_PAGES)),
            server: tokio::sync::OnceCell::new(),
            remote_chromium: StdMutex::default(),
        }
    }
}

#[derive(Default)]
struct TaskBrowser {
    preview: tokio::sync::OnceCell<ssh_preview::Preview>,
    runtime: Option<runtime::BrowserRuntime>,
    policy: Option<Arc<Mutex<BTreeMap<String, bool>>>>,
    project: tokio::sync::OnceCell<String>,
    page: Mutex<Page>,
    remote: Option<(TargetId, BrowserTargets)>,
    endpoints: Mutex<BTreeMap<String, Endpoint>>,
    retired: AtomicBool,
}

#[derive(Default)]
struct Page {
    generation: u64,
    picker: Option<live_picker::Picker>,
    id: String,
    title: String,
    last_url: Option<String>,
    icon: Option<String>,
    icon_url: Option<String>,
    tabs: BTreeMap<String, Box<Page>>,
    browser: Option<Browser>,
    profile: Option<(String, PathBuf)>,
    preview_active: bool,
    record_request: Option<bool>,
    recording: bool,
    manual: bool,
    references: snapshot::Snapshot,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Status,
    Access {
        scope: Option<String>,
        enabled: Option<bool>,
    },
    NewTab,
    SwitchTab {
        id: String,
    },
    CloseTab {
        id: String,
    },
    NativeLayout {
        rect: [i32; 4],
        owner: u32,
        parent: Option<u64>,
    },
    Frame {
        since: Option<u64>,
    },
    Resize {
        width: u64,
        height: u64,
        #[serde(default)]
        mobile: bool,
        appearance: Option<String>,
        scale: Option<f64>,
    },
    Profiles,
    Dependencies,
    Profile {
        name: Option<String>,
    },
    SidebarEditing {
        active: bool,
    },
    PickerStart {
        id: String,
        labels: live_picker::Labels,
    },
    PickerRead {
        id: String,
    },
    PickerStop {
        id: String,
    },
    InspectFrame,
    InspectPoint {
        start: annotations::Point,
    },
    Annotate {
        start: annotations::Point,
        end: Option<annotations::Point>,
    },
    ImportCookies {
        profile: String,
        cookies: Vec<Value>,
    },
    Navigate {
        url: String,
        #[serde(default)]
        embedded: bool,
    },
    History {
        direction: HistoryDirection,
    },
    Snapshot {
        offset: Option<usize>,
    },
    Screenshot,
    Console,
    Network,
    Dialog {
        accept: Option<bool>,
        text: Option<String>,
    },
    Evaluate {
        expression: String,
    },
    Probe {
        selector: Option<String>,
        text: Option<String>,
        #[serde(default)]
        hidden: bool,
    },
    Hover {
        #[serde(rename = "ref")]
        reference: u64,
    },
    Drag {
        from: u64,
        to: u64,
    },
    Fill {
        #[serde(rename = "ref")]
        reference: u64,
        text: String,
    },
    Select {
        #[serde(rename = "ref")]
        reference: u64,
        value: String,
    },
    Upload {
        #[serde(rename = "ref")]
        reference: u64,
        name: String,
        content: String,
        mime: Option<String>,
    },
    Tabs {
        action: Option<String>,
        id: Option<String>,
    },
    Record {
        enabled: Option<bool>,
    },
    Recording {
        enabled: bool,
    },
    Click {
        #[serde(rename = "ref")]
        reference: Option<u64>,
        button: Option<String>,
        count: Option<u8>,
        x: Option<f64>,
        y: Option<f64>,
    },
    Type {
        text: String,
    },
    Selection,
    Find {
        text: String,
        #[serde(default)]
        backwards: bool,
    },
    Pointer {
        phase: PointerPhase,
        x: f64,
        y: f64,
        button: u8,
        buttons: u8,
        count: u8,
        modifiers: u8,
    },
    Key {
        key: String,
        #[serde(default)]
        modifiers: u8,
    },
    Scroll {
        #[serde(rename = "ref")]
        reference: Option<u64>,
        x: Option<f64>,
        y: Option<f64>,
        delta: f64,
        #[serde(default, rename = "deltaX")]
        delta_x: f64,
    },
    Takeover,
    Release,
    Close,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PointerPhase {
    Down,
    Move,
    Up,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum HistoryDirection {
    Back,
    Forward,
    Reload,
}

pub(crate) struct Lease {
    pub(crate) descriptor: AppMcp,
    active: Arc<AtomicBool>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

impl Host {
    pub(crate) fn configured(&self, local: bool) -> bool {
        self.program.is_some() && (!local || self.desktop_runtime_ready())
    }

    // Desktop hosts register their CEF runtime under browser-profiles.
    // Standalone Core clients without a desktop still use their own Chromium.
    fn desktop_runtime_ready(&self) -> bool {
        self.profiles
            .as_deref()
            .is_none_or(|root| runtime::BrowserRuntime::new(root).native().is_some())
    }
}

impl Core {
    #[must_use]
    pub fn with_browser_program(mut self, program: PathBuf) -> Self {
        self.browser_use.program = Some(program);
        self
    }

    #[must_use]
    pub fn with_browser_profiles(mut self, directory: PathBuf) -> Self {
        if let Ok(bytes) = std::fs::read(directory.join("access.json")) {
            self.browser_use.policy = Arc::new(Mutex::new(
                serde_json::from_slice(&bytes).unwrap_or_default(),
            ));
        }
        self.browser_use.profiles = Some(directory);
        self
    }

    /// # Panics
    ///
    /// If a thread panicked while holding the browser target registry.
    pub fn register_browser_target(&self, id: TargetId, target: SharedTarget) {
        self.browser_use
            .targets
            .write()
            .expect("browser targets")
            .insert(id, target);
    }

    /// # Panics
    ///
    /// If a thread panicked while holding the browser target registry.
    pub fn unregister_browser_target(&self, id: &TargetId) {
        self.browser_use
            .targets
            .write()
            .expect("browser targets")
            .remove(id);
        // Chromium may be installed before the target connects again.
        self.browser_use
            .remote_chromium
            .lock()
            .expect("remote chromium")
            .remove(id);
    }

    pub(crate) async fn browser_lease(
        &self,
        task_id: &TaskId,
        executor: &ExecutorRef,
        workspace: &crate::TaskWorkspace,
        project_id: &agent_domain::ProjectId,
    ) -> Result<Option<Lease>, String> {
        let Some(program) = &self.browser_use.program else {
            return Ok(None);
        };
        let local = self
            .browser_use
            .tasks
            .lock()
            .await
            .get(task_id)
            .and_then(|t| t.preview.get())
            .is_some_and(|p| Some(&p.target) == workspace.target_id.as_ref());
        let target = workspace.target_id.as_ref().filter(|_| !local);
        let project = project_key(project_id);
        if !self
            .browser_use
            .policy
            .lock()
            .await
            .get(&project)
            .copied()
            .unwrap_or(true)
        {
            return Ok(None);
        }
        let available = match target {
            Some(id) => self.browser_use.remote_chromium(id).await,
            None if self.browser_use.profiles.is_some() => self.browser_use.desktop_runtime_ready(),
            None => chromium::executable().is_some(),
        };
        if !available {
            return Ok(None);
        }
        let server = self.browser_use.server().await?;
        let mut tasks = self.browser_use.tasks.lock().await;
        let task = self.browser_use.task(&mut tasks, task_id, target.cloned());
        drop(tasks);
        let _ = task.project.set(project);
        if !task.allowed(task.page.lock().await.profile.as_ref()).await {
            return Ok(None);
        }
        let key = serde_json::to_string(executor).map_err(|error| error.to_string())?;
        let mut endpoints = task.endpoints.lock().await;
        if task.retired.load(Ordering::Acquire) {
            return Err("This conversation was closed.".into());
        }
        let endpoint = match endpoints.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(Endpoint::register(&server, program, &task)?),
        };
        Ok(Some(endpoint.lease()?))
    }

    pub async fn browser_use(&self, task_id: &TaskId, call: Value) -> Result<Value, String> {
        if call["type"] == "device_source" {
            let state = self
                .repository
                .task_execution_state(task_id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("Conversation unavailable.")?;
            let target = state.workspace.target_id.ok_or("Only for SSH projects.")?;
            if let Some(local) = call["local"].as_bool() {
                if state.task.active_primary_run.is_some() {
                    return Err("Wait until the current turn ends.".into());
                }
                self.browser_use.remove(task_id).await;
                if local {
                    let mut tasks = self.browser_use.tasks.lock().await;
                    let task = self.browser_use.task(&mut tasks, task_id, None);
                    let _ = task.project.set(project_key(&state.task.project_id));
                    let _ = task.preview.set(ssh_preview::Preview::new(
                        target,
                        self.browser_use.targets.clone(),
                    ));
                }
            }
            return Ok(json!(
                self.browser_use
                    .tasks
                    .lock()
                    .await
                    .get(task_id)
                    .is_some_and(|t| t.preview.get().is_some())
            ));
        }
        self.browser_use_in(task_id, call, None).await
    }

    pub(crate) async fn browser_use_in(
        &self,
        task_id: &TaskId,
        mut call: Value,
        isolated: Option<&agent_domain::ProjectId>,
    ) -> Result<Value, String> {
        let expected = call
            .as_object_mut()
            .and_then(|o| o.remove("expectedTab"))
            .map(serde_json::from_value::<String>)
            .transpose()
            .map_err(|e| e.to_string())?;
        let paired =
            call.as_object_mut().and_then(|o| o.remove("paired")) == Some(Value::Bool(true));
        let action: Action = serde_json::from_value(call).map_err(|error| error.to_string())?;
        if matches!(action, Action::Dependencies) {
            let state = self
                .repository
                .task_execution_state(task_id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("Conversation unavailable.")?;
            if let Some(id) = state.workspace.target_id
                && self
                    .browser_use
                    .tasks
                    .lock()
                    .await
                    .get(task_id)
                    .is_none_or(|t| t.preview.get().is_none())
            {
                let target = self
                    .browser_use
                    .targets
                    .read()
                    .map_err(|_| "Browser targets unavailable.")?
                    .get(&id)
                    .cloned()
                    .ok_or("Connect to the browser host first.")?;
                let result = Browser::remote_details(target).await?;
                self.browser_use
                    .remote_chromium
                    .lock()
                    .map_err(|_| "Remote browser cache unavailable.")?
                    .remove(&id);
                return Ok(result);
            }
            let root = self
                .browser_use
                .profiles
                .as_deref()
                .ok_or("Browser profiles unavailable.")?;
            let runtime = runtime::BrowserRuntime::new(root);
            let mut status = runtime.status();
            if runtime.native().is_some() {
                status["available"] = json!(true);
            }
            return Ok(status);
        }
        if matches!(action, Action::Profiles) {
            let root = self
                .browser_use
                .profiles
                .as_deref()
                .ok_or("Browser profiles unavailable.")?;
            return Ok(json!({"profiles": profiles::list(root).await?}));
        }
        let mut tasks = self.browser_use.tasks.lock().await;
        let task = if matches!(
            action,
            Action::Navigate { .. }
                | Action::Profile { .. }
                | Action::Access { .. }
                | Action::NewTab
        ) {
            let (key, target) = if let Some(id) = isolated {
                (project_key(id), None)
            } else {
                let state = self
                    .repository
                    .task_execution_state(task_id)
                    .await
                    .map_err(|error| error.to_string())?
                    .ok_or("Conversation unavailable.")?;
                (
                    project_key(&state.task.project_id),
                    state.workspace.target_id,
                )
            };
            let target = target.filter(|id| {
                tasks
                    .get(task_id)
                    .and_then(|t| t.preview.get())
                    .is_none_or(|p| p.target != *id)
            });
            let task = self.browser_use.task(&mut tasks, task_id, target);
            let _ = task.project.set(key);
            task
        } else if let Some(task) = tasks.get(task_id) {
            task.clone()
        } else if matches!(
            action,
            Action::Status | Action::Frame { .. } | Action::Close
        ) {
            return Ok(closed_state());
        } else {
            return Err("Open a page first.".into());
        };
        drop(tasks);
        if let Action::Access { scope, enabled } = action {
            let page = task.page.lock().await;
            if expected.as_ref().is_some_and(|id| id != &page.id) {
                return Err("Active tab changed.".into());
            }
            let project = task.project.get().ok_or("Missing workspace.")?;
            let profile = page
                .profile
                .as_ref()
                .map(|(name, _)| format!("profile:{name}"));
            let mut rules = self.browser_use.policy.lock().await;
            if let (Some(scope), Some(enabled)) = (scope, enabled) {
                let key = match scope.as_str() {
                    "global" => "global",
                    "project" => project,
                    "profile" => profile.as_deref().ok_or("Select a named profile first.")?,
                    _ => return Err("Invalid scope.".into()),
                };
                let mut next = rules.clone();
                next.insert(key.to_owned(), enabled);
                let root = self
                    .browser_use
                    .profiles
                    .as_ref()
                    .ok_or("Missing profile directory.")?;
                profiles::create_directory(root).await?;
                let temp = root.join("access.tmp");
                tokio::fs::write(&temp, json!(next).to_string())
                    .await
                    .map_err(|e| e.to_string())?;
                tokio::fs::rename(temp, root.join("access.json"))
                    .await
                    .map_err(|e| e.to_string())?;
                *rules = next;
            }
            return Ok(
                json!({"global":rules.get("global").copied().unwrap_or(true),"project":rules.get(project).copied().unwrap_or(true),"profile":profile.is_some_and(|p|rules.get(&p).copied().unwrap_or(true))}),
            );
        }
        if let Action::Profile { name } = action {
            if task.remote.is_some() {
                return Err(
                    "The remote host uses an isolated profile for this conversation.".into(),
                );
            }
            let mut page = task.page.lock().await;
            if expected.as_ref().is_some_and(|id| id != &page.id) {
                return Err("Active tab changed.".into());
            }
            if page.browser.is_some() {
                return Err("Close the browser page before switching profiles.".into());
            }
            page.last_url = None;
            page.profile = match name {
                Some(name) => {
                    let root = self
                        .browser_use
                        .profiles
                        .as_deref()
                        .ok_or("Browser profiles unavailable.")?;
                    let path = profiles::named_path(root, &name)?;
                    profiles::create_directory(&path).await?;
                    Some((name, path))
                }
                None => None,
            };
            return page.state(false).await;
        }
        task.execute_from(
            action,
            None,
            &self.browser_use.slots,
            expected.as_deref(),
            paired,
        )
        .await
    }
}

impl Host {
    /// Agents on a host without Chromium get no browser tools to fail with.
    async fn remote_chromium(&self, id: &TargetId) -> bool {
        const RECHECK_MISSING: Duration = Duration::from_mins(1);
        let Some(target) = self
            .targets
            .read()
            .expect("browser targets")
            .get(id)
            .cloned()
        else {
            return false;
        };
        if let Some((available, checked)) = self
            .remote_chromium
            .lock()
            .expect("remote chromium")
            .get(id)
            .copied()
            && (available || checked.elapsed() < RECHECK_MISSING)
        {
            return available;
        }
        let available = Browser::available_on(target).await;
        // A target that disconnected meanwhile keeps no stale answer.
        if self
            .targets
            .read()
            .expect("browser targets")
            .contains_key(id)
        {
            self.remote_chromium
                .lock()
                .expect("remote chromium")
                .insert(id.clone(), (available, std::time::Instant::now()));
        }
        available
    }

    async fn server(&self) -> Result<Arc<Server>, String> {
        self.server
            .get_or_try_init(|| Server::start(self.slots.clone()))
            .await
            .cloned()
    }

    fn task(
        &self,
        tasks: &mut BTreeMap<TaskId, Arc<TaskBrowser>>,
        task_id: &TaskId,
        target: Option<TargetId>,
    ) -> Arc<TaskBrowser> {
        if let Some(previous) = tasks.get(task_id)
            && previous.remote.as_ref().map(|(id, _)| id) != target.as_ref()
        {
            let previous = previous.clone();
            previous.retired.store(true, Ordering::Release);
            tokio::spawn(async move {
                previous.endpoints.lock().await.clear();
                previous.page.lock().await.close_all().await;
            });
            tasks.remove(task_id);
        }
        tasks
            .entry(task_id.clone())
            .or_insert_with(|| {
                Arc::new(TaskBrowser {
                    policy: Some(self.policy.clone()),
                    runtime: self.profiles.as_deref().map(runtime::BrowserRuntime::new),
                    remote: target.map(|id| (id, self.targets.clone())),
                    ..TaskBrowser::default()
                })
            })
            .clone()
    }

    pub(crate) async fn revoke(&self, task_id: &TaskId) {
        let task = self.tasks.lock().await.get(task_id).cloned();
        if let Some(task) = task {
            for endpoint in task.endpoints.lock().await.values() {
                endpoint.revoke();
            }
        }
    }

    pub(crate) async fn remove(&self, task_id: &TaskId) {
        let task = self.tasks.lock().await.remove(task_id);
        if let Some(task) = task {
            task.retired.store(true, Ordering::Release);
            task.endpoints.lock().await.clear();
            task.page.lock().await.close_all().await;
        }
    }
}

fn closed_state() -> Value {
    json!({"open":false,"manual":false,"profile":null})
}

fn project_key(project: &agent_domain::ProjectId) -> String {
    format!("project:{}", json!(project))
}

impl Page {
    fn reset_recording(&mut self) {
        self.record_request = None;
        self.recording = false;
    }

    async fn close_all(&mut self) {
        for (_, mut tab) in std::mem::take(&mut self.tabs) {
            tab.close().await;
        }
        self.close().await;
    }

    async fn stop_picker(&mut self) {
        if let (Some(picker), Some(browser)) = (self.picker.take(), self.browser.as_mut()) {
            picker.stop(browser).await;
        }
    }

    async fn hide_native(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.stop_picker().await;
        if let Some(browser) = &mut self.browser
            && browser.embedded()
        {
            let _ = browser
                .call("DogCodes.layout", json!({"rect":[0,0,0,0],"owner":0}))
                .await;
        }
    }

    async fn activate(&mut self, mut next: Box<Self>) {
        self.hide_native().await;
        self.reset_recording();
        self.references.clear();
        next.tabs = std::mem::take(&mut self.tabs);
        std::mem::swap(self, next.as_mut());
        self.tabs.insert(next.id.clone(), next);
    }

    fn tab_state(&self) -> Value {
        json!({"id":self.id,"title":self.title,"icon":self.icon,"profile":self.profile.as_ref().map(|v|&v.0)})
    }

    async fn close(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.picker = None;
        if let Some(browser) = self.browser.take() {
            browser.close().await;
        }
        self.title.clear();
        self.icon = None;
        self.icon_url = None;
        self.last_url = None;
        self.reset_recording();
        self.manual = false;
        self.preview_active = false;
        self.references.clear();
    }

    async fn state(&mut self, image: bool) -> Result<Value, String> {
        self.preview_state(image, None).await
    }

    async fn preview_state(&mut self, image: bool, since: Option<u64>) -> Result<Value, String> {
        if let Some(browser) = self.browser.as_ref().filter(|browser| !browser.connected()) {
            // Preserve the destination only for unexpected local CEF exits.
            // Never replay a request or reopen a deliberately closed page.
            let retry = if browser.embedded() {
                self.last_url.take()
            } else {
                None
            };
            self.close().await;
            self.last_url = retry;
        }
        if self.id.is_empty() {
            self.id = uuid::Uuid::new_v4().to_string();
        }
        let tabs: Vec<_> = self.tabs.values().map(|p| p.tab_state()).collect();
        let profile = self.profile.as_ref().map(|(name, _)| name);
        let Some(browser) = &mut self.browser else {
            let mut state = closed_state();
            if let Some(url) = &self.last_url {
                state["disconnected"] = json!(true);
                state["url"] = json!(url);
            }
            state["profile"] = json!(profile);
            state["tab"] = json!(self.id);
            state["tabs"] = json!(tabs);
            return Ok(state);
        };
        if let Some(dialog) = browser.events().dialog.as_ref() {
            return Ok(
                json!({"open":true,"embedded":browser.embedded(),"tab":self.id,"tabs":tabs,"manual":self.manual,"title":self.title,"dialog":{"message":dialog["message"],"type":dialog["type"]}}),
            );
        }
        if let Some(url) = browser.pending_url()? {
            self.title = url.chars().take(80).collect();
            return Ok(
                json!({"open":true,"embedded":true,"tab":self.id,"tabs":tabs,"manual":self.manual,
                "url":url,"title":self.title,"profile":profile,"loading":true}),
            );
        }
        if image {
            browser.prepare_preview(!self.preview_active).await?;
            self.preview_active = true;
        }
        let metadata = if image {
            browser.preview_metadata().await?
        } else {
            browser.metadata().await?
        };
        if browser.embedded()
            && let Some(url) = metadata["url"].as_str()
            && (url.starts_with("https://") || url.starts_with("http://"))
        {
            self.last_url = Some(url.to_owned());
        }
        self.title = metadata["title"]
            .as_str()
            .filter(|t| !t.is_empty())
            .or_else(|| metadata["url"].as_str())
            .unwrap_or_default()
            .chars()
            .take(80)
            .collect();
        let (width, height) = browser.size();
        let mut result = json!({
            "tab":self.id,"tabs":tabs,"open":true,"manual":self.manual,"url":metadata["url"],"title":metadata["title"],
            "width":width,"height":height,"profile":profile,"embedded":browser.embedded(),
        });
        if metadata["readyState"] == "complete" {
            let url = metadata["icon"].as_str();
            if url != self.icon_url.as_deref() {
                self.icon_url = url.map(str::to_owned);
                self.icon = match url {
                    Some(url) => browser.cached_icon(url).await,
                    None => None,
                };
            }
        }
        result["icon"] = json!(self.icon);
        result["recordRequest"] = json!(self.record_request);
        if image {
            browser.preview(&mut result, since).await?;
        } else if browser.embedded() {
            browser.history_availability(&mut result).await;
        }
        Ok(result)
    }

    async fn ensure_browser(
        &mut self,
        slots: &Arc<Semaphore>,
        target: Option<SharedTarget>,
        runtime: Option<&runtime::BrowserRuntime>,
        require_embedded: bool,
    ) -> Result<(), String> {
        if self
            .browser
            .as_ref()
            .is_none_or(|browser| !browser.connected())
        {
            self.close().await;
            let permit = slots
                .clone()
                .try_acquire_owned()
                .map_err(|_| "Close another conversation browser before opening a new one.")?;
            if target.is_none() {
                if let Some((path, parent)) = runtime.and_then(runtime::BrowserRuntime::native) {
                    let token = Arc::new(permit);
                    match Browser::start_embedded(
                        token.clone(),
                        self.profile.as_ref().map(|(_, path)| path.clone()),
                        path,
                        parent,
                    )
                    .await
                    {
                        Ok(browser) => {
                            self.browser = Some(browser);
                            return Ok(());
                        }
                        Err(reason) if require_embedded => {
                            return Err(format!("Chromium startup failed. {reason}"));
                        }
                        Err(_) => {}
                    }
                    let slot = Arc::try_unwrap(token).map_err(|_| "Browser slot busy")?;
                    self.browser = Some(
                        Browser::start_local(
                            slot,
                            self.profile.as_ref().map(|(_, path)| path.clone()),
                            runtime,
                        )
                        .await?,
                    );
                    return Ok(());
                }
                if require_embedded {
                    return Err("Chromium is not installed yet.".into());
                }
            }
            self.browser = Some(match target {
                Some(target) => Browser::start_remote(target, permit).await?,
                None => {
                    Browser::start_local(
                        permit,
                        self.profile.as_ref().map(|(_, path)| path.clone()),
                        runtime,
                    )
                    .await?
                }
            });
        }
        Ok(())
    }

    async fn navigate(
        &mut self,
        url: String,
        slots: &Arc<Semaphore>,
        target: Option<SharedTarget>,
        runtime: Option<&runtime::BrowserRuntime>,
        require_embedded: bool,
        interactive: bool,
    ) -> Result<bool, String> {
        let url = url::Url::parse(url.trim()).map_err(|_| "Enter a complete http or https URL.")?;
        if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
            return Err("Only http and https pages can be opened.".into());
        }
        self.ensure_browser(slots, target, runtime, require_embedded)
            .await?;
        if require_embedded && !self.browser.as_ref().is_some_and(Browser::embedded) {
            return Err("Open a new Chromium tab.".into());
        }
        self.preview_active = false;
        self.references.clear();
        let browser = self.browser.as_mut().ok_or("Open a page first.")?;
        if interactive && browser.embedded() {
            browser.begin_navigation(url.as_str()).await?;
            self.last_url = Some(url.to_string());
            return Ok(false);
        }
        let result = browser
            .call("Page.navigate", json!({"url":url.as_str()}))
            .await?;
        if let Some(error) = result["errorText"].as_str() {
            return Err(format!("Navigation failed: {error}"));
        }
        match result["loaderId"].as_str() {
            Some(loader) => Ok(browser.wait_for_document(loader).await),
            None => Ok(true),
        }
    }
}

impl TaskBrowser {
    fn requires_cef(&self) -> bool {
        self.remote.is_none() && self.runtime.is_some()
    }

    async fn allowed(&self, profile: Option<&(String, PathBuf)>) -> bool {
        let Some(policy) = &self.policy else {
            return true;
        };
        let rules = policy.lock().await;
        rules.get("global").copied().unwrap_or(true)
            && self
                .project
                .get()
                .is_some_and(|p| rules.get(p).copied().unwrap_or(true))
            && profile.is_none_or(|(name, _)| {
                rules
                    .get(&format!("profile:{name}"))
                    .copied()
                    .unwrap_or(true)
            })
    }

    /// Remote viewers use explicit takeover. Native tabs arbitrate each Agent
    /// mutation, releasing the lock while the user is interacting.
    async fn execute(
        &self,
        action: Action,
        agent: Option<&AtomicBool>,
        slots: &Arc<Semaphore>,
    ) -> Result<Value, String> {
        let mut result = self.execute_on(action, agent, slots, None).await?;
        if agent.is_some()
            && let Some(data) = result.as_object_mut()
        {
            data.remove("tabs");
            data.remove("icon");
            data.remove("tab");
        }
        Ok(result)
    }

    async fn execute_on(
        &self,
        action: Action,
        agent: Option<&AtomicBool>,
        slots: &Arc<Semaphore>,
        expected: Option<&str>,
    ) -> Result<Value, String> {
        self.execute_from(action, agent, slots, expected, false)
            .await
    }

    async fn execute_from(
        &self,
        action: Action,
        agent: Option<&AtomicBool>,
        slots: &Arc<Semaphore>,
        expected: Option<&str>,
        paired: bool,
    ) -> Result<Value, String> {
        let mut page = self.page.lock().await;
        let agent_requires_cef = agent.is_some() && self.requires_cef();
        let original = page.id.clone();
        let generation = page.generation;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let writing = !matches!(
            &action,
            Action::Status
                | Action::Snapshot { .. }
                | Action::Screenshot
                | Action::Probe { .. }
                | Action::Console
                | Action::Network
                | Action::Evaluate { .. }
                | Action::Dialog { accept: None, .. }
                | Action::Record { enabled: None }
        );
        loop {
            if page.generation != generation
                || page.id != original
                || expected.is_some_and(|id| page.id != id)
            {
                // A tab switch ends the picker. Its last in-flight poll must
                // neither inspect the next tab nor surface a spurious error.
                if agent.is_none() && matches!(action, Action::PickerRead { .. }) {
                    return Ok(json!({"closed":true}));
                }
                return Err("Active browser tab changed.".into());
            }
            if self.retired.load(Ordering::Acquire) {
                return Err("This conversation was closed.".into());
            }
            if agent.is_some() && !self.allowed(page.profile.as_ref()).await {
                return Err("Browser access is disabled.".into());
            }
            if agent.is_some_and(|active| !active.load(Ordering::Acquire)) {
                return Err(
                    "Browser tools are available only during this Agent's active turn.".into(),
                );
            }
            if agent_requires_cef
                && page.browser.as_ref().is_some_and(|b| !b.embedded())
                && !matches!(action, Action::Status | Action::Tabs { .. })
            {
                return Err(
                    "Open a new built-in CEF tab with browser_tabs before continuing.".into(),
                );
            }
            if agent.is_none()
                || !writing
                || page.manual
                || !page.browser.as_ref().is_some_and(Browser::embedded)
            {
                break;
            }
            if page.picker.is_none()
                && !page.browser.as_mut().expect("checked above").user_busy()?
            {
                break;
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(
                    "User is interacting with this tab. Refresh the snapshot before retrying."
                        .into(),
                );
            }
            drop(page);
            tokio::time::sleep(Duration::from_millis(60)).await;
            page = self.page.lock().await;
        }
        let shared = !paired && page.browser.as_ref().is_some_and(Browser::embedded);
        let can_input = page.manual || shared;
        if agent.is_none()
            && shared
            && let Some(browser) = page.browser.as_mut()
        {
            let kind = match &action {
                Action::Pointer {
                    phase: PointerPhase::Down,
                    ..
                } => "down",
                Action::Pointer {
                    phase: PointerPhase::Up,
                    ..
                } => "up",
                Action::Scroll { .. } => "wheel",
                Action::Key { .. } => "key",
                Action::Type { .. } => "edit",
                Action::Click { .. }
                | Action::History { .. }
                | Action::Navigate { .. }
                | Action::Find { .. }
                | Action::Dialog { .. } => "click",
                _ => "",
            };
            browser.activity().signal(kind);
        }
        match action {
            Action::Status => return page.state(false).await,
            Action::Record { .. }
            | Action::Tabs { .. }
            | Action::Dialog { .. }
            | Action::Resize { .. }
                if agent.is_some() && page.manual =>
            {
                return Err("The user has browser control.".into());
            }
            Action::Recording { enabled } if agent.is_none() => {
                page.recording = enabled;
                page.record_request = None;
                return Ok(json!({"ok":true}));
            }
            Action::Record { enabled } if agent.is_some() && !page.manual => {
                if page.browser.is_none() {
                    return Err("Open a page first.".into());
                }
                if let Some(value) = enabled {
                    page.record_request = (page.recording != value).then_some(value);
                }
                return Ok(json!({"recording":page.recording,"pending":page.record_request}));
            }
            Action::Tabs { action, id } if agent.is_some() && !page.manual => {
                let op = action.as_deref().unwrap_or("list");
                match op {
                    "new" => {
                        if page.tabs.len() >= MAX_PAGES - 1 {
                            return Err("Close a tab first.".into());
                        }
                        if page.id.is_empty() {
                            page.id = uuid::Uuid::new_v4().to_string();
                        }
                        page.activate(Box::default()).await;
                        page.id = uuid::Uuid::new_v4().to_string();
                    }
                    "switch" | "close" => {
                        let id = id.ok_or("Provide a tab id.")?;
                        if id == page.id {
                            if op == "close" {
                                page.close().await;
                                let candidates: Vec<_> = page
                                    .tabs
                                    .iter()
                                    .filter(|(_, tab)| !tab.manual)
                                    .map(|(key, tab)| (key.clone(), tab.profile.clone()))
                                    .collect();
                                for (key, profile) in candidates {
                                    if self.allowed(profile.as_ref()).await
                                        && let Some(mut next) = page.tabs.remove(&key)
                                    {
                                        next.tabs = std::mem::take(&mut page.tabs);
                                        *page = *next;
                                        break;
                                    }
                                }
                            }
                        } else {
                            let profile = page
                                .tabs
                                .get(&id)
                                .filter(|p| !p.manual)
                                .ok_or("Tab unavailable.")?
                                .profile
                                .clone();
                            if !self.allowed(profile.as_ref()).await {
                                return Err("Tab unavailable.".into());
                            }
                            let mut target = page.tabs.remove(&id).ok_or("Tab unavailable.")?;
                            if op == "close" {
                                target.close().await;
                            } else {
                                page.activate(target).await;
                            }
                        }
                    }
                    "list" => {}
                    _ => return Err("Unknown tab action.".into()),
                }
                if page.id.is_empty() {
                    page.id = uuid::Uuid::new_v4().to_string();
                }
                let mut items = vec![json!({"id":page.id,"title":page.title})];
                let candidates: Vec<_> = page
                    .tabs
                    .values()
                    .filter(|tab| !tab.manual)
                    .map(|tab| (tab.profile.clone(), json!({"id":tab.id,"title":tab.title})))
                    .collect();
                for (profile, item) in candidates {
                    if self.allowed(profile.as_ref()).await {
                        items.push(item);
                    }
                }
                return Ok(json!({"active":page.id,"items":items}));
            }
            Action::Dialog { accept, text }
                if (agent.is_none() && can_input) || (agent.is_some() && !page.manual) =>
            {
                let browser = page.browser.as_mut().ok_or("Open a page first.")?;
                if let Some(accept) = accept {
                    return browser.handle_dialog(accept, text).await;
                }
                let dialog = browser.events().dialog.clone().unwrap_or_default();
                return Ok(
                    json!({"pending":!dialog.is_null(),"type":dialog["type"],"message":dialog["message"]}),
                );
            }
            Action::NewTab if agent.is_none() => {
                if page.tabs.len() >= MAX_PAGES - 1 {
                    return Err("Close a tab first.".into());
                }
                if page.id.is_empty() {
                    page.id = uuid::Uuid::new_v4().to_string();
                }
                page.activate(Box::default()).await;
                return page.state(false).await;
            }
            Action::SwitchTab { id } if agent.is_none() => {
                if id != page.id {
                    let next = page.tabs.remove(&id).ok_or("Tab closed.")?;
                    page.activate(next).await;
                }
                return page.state(false).await;
            }
            Action::CloseTab { id } if agent.is_none() => {
                if id == page.id {
                    page.close().await;
                    if let Some((_, mut next)) = page.tabs.pop_first() {
                        next.tabs = std::mem::take(&mut page.tabs);
                        *page = *next;
                    }
                } else if let Some(mut other) = page.tabs.remove(&id) {
                    other.close().await;
                }
                return page.state(false).await;
            }
            Action::Resize {
                width,
                height,
                mobile,
                appearance,
                scale,
            } if agent.is_none() || !page.manual => {
                if page.browser.is_none() {
                    return Err("Open a page first.".into());
                }
                if let Some(browser) = &mut page.browser
                    && browser
                        .resize(
                            width,
                            height,
                            mobile,
                            appearance.as_deref().unwrap_or(""),
                            scale.unwrap_or(1.0),
                        )
                        .await?
                {
                    page.preview_active = false;
                    page.references.clear();
                }
                return Ok(json!({"ok":true}));
            }
            Action::NativeLayout {
                rect,
                owner,
                parent,
            } if agent.is_none() => {
                if !can_input && rect[2] > 0 && rect[3] > 0 {
                    return Err("The Agent has browser control.".into());
                }
                if let Some(browser) = &mut page.browser
                    && browser.embedded()
                {
                    let [x, y, w, h] = rect;
                    if !(-65536..=65536).contains(&x)
                        || !(-65536..=65536).contains(&y)
                        || !(0..=16384).contains(&w)
                        || !(0..=16384).contains(&h)
                    {
                        return Err("Invalid layout".into());
                    }
                    return browser
                        .call(
                            "DogCodes.layout",
                            json!({"rect":rect,"owner":owner,"parent":parent}),
                        )
                        .await;
                }
                return Ok(json!({}));
            }
            Action::Frame { since } if agent.is_none() => {
                return page.preview_state(true, since).await;
            }
            Action::Takeover | Action::Release if agent.is_none() => {
                if page.browser.is_none() {
                    return Err("Open a page first.".into());
                }
                if let Some(browser) = page.browser.as_mut() {
                    if browser.events().dialog.is_none() {
                        let _ = browser.call("Page.getFrameTree", json!({})).await;
                    }
                    browser.clear_logs();
                }
                if matches!(action, Action::Release) {
                    page.stop_picker().await;
                }
                page.manual = matches!(action, Action::Takeover);
                page.record_request = None;
                page.references.clear();
                return page.state(false).await;
            }
            Action::SidebarEditing { active } if agent.is_none() && shared => {
                if let Some(browser) = page.browser.as_mut() {
                    browser
                        .activity()
                        .signal(if active { "editor" } else { "done" });
                }
                return Ok(json!({}));
            }
            Action::PickerStart { id, labels } if agent.is_none() && can_input => {
                page.stop_picker().await;
                let browser = page
                    .browser
                    .as_mut()
                    .filter(|b| b.embedded())
                    .ok_or("Native browser unavailable.")?;
                page.picker = Some(live_picker::Picker::start(browser, id, labels).await?);
                return Ok(json!({}));
            }
            Action::PickerRead { id } if agent.is_none() && can_input => {
                let Page {
                    picker, browser, ..
                } = &mut *page;
                let Some(active) = picker.as_ref().filter(|p| p.id == id) else {
                    return Ok(json!({"closed":true}));
                };
                let result = active
                    .read(browser.as_mut().ok_or("Open a page first.")?)
                    .await;
                if !matches!(&result, Ok(value) if value.is_null()) {
                    page.stop_picker().await;
                }
                return result;
            }
            Action::PickerStop { id } if agent.is_none() => {
                if page.picker.as_ref().is_some_and(|p| p.id == id) {
                    page.stop_picker().await;
                }
                return Ok(json!({}));
            }
            Action::InspectFrame if agent.is_none() => {
                let browser = page.browser.as_mut().ok_or("Open a page first.")?;
                let result = browser
                    .call(
                        "Page.captureScreenshot",
                        json!({"format":"png","captureBeyondViewport":false}),
                    )
                    .await?;
                return Ok(result["data"].clone());
            }
            Action::InspectPoint { start } if agent.is_none() => {
                return annotations::inspect(
                    page.browser.as_mut().ok_or("Open a page first.")?,
                    start,
                    None,
                    true,
                )
                .await;
            }
            Action::Annotate { start, end } if agent.is_none() => {
                return annotations::capture(
                    page.browser.as_mut().ok_or("Open a page first.")?,
                    start,
                    end,
                )
                .await;
            }
            Action::ImportCookies { cookies, profile } if agent.is_none() => {
                if page.profile.as_ref().is_none_or(|p| p.0 != profile) {
                    return Err("Choose a named profile before importing browser cookies.".into());
                }
                if page.browser.is_some() && !can_input {
                    return Err("Take control before importing browser cookies.".into());
                }
                page.ensure_browser(slots, None, self.runtime.as_ref(), false)
                    .await?;
                page.manual = !page.browser.as_ref().is_some_and(Browser::embedded);
                let browser = page.browser.as_mut().ok_or("Browser unavailable.")?;
                let count = cookies.len();
                browser
                    .call("Network.setCookies", json!({"cookies":cookies}))
                    .await?;
                let mut state = page.state(false).await?;
                state["imported"] = json!(count);
                return Ok(state);
            }
            Action::Frame { .. }
            | Action::NativeLayout { .. }
            | Action::NewTab
            | Action::SwitchTab { .. }
            | Action::CloseTab { .. }
            | Action::Access { .. }
            | Action::Resize { .. }
            | Action::Takeover
            | Action::Release
            | Action::Profiles
            | Action::Profile { .. }
            | Action::InspectPoint { .. }
            | Action::SidebarEditing { .. }
            | Action::PickerStart { .. }
            | Action::PickerRead { .. }
            | Action::PickerStop { .. }
            | Action::InspectFrame
            | Action::Annotate { .. }
            | Action::ImportCookies { .. } => {
                return Err("Action is reserved for the desktop.".into());
            }
            Action::Snapshot { .. } | Action::Screenshot => {}
            _ if agent.is_some() && page.manual => {
                return Err("The user has browser control. Wait until they return control.".into());
            }
            Action::Navigate { .. }
                if agent.is_none()
                    && !can_input
                    && page.browser.as_ref().is_some_and(Browser::connected) =>
            {
                return Err("Take control of the browser first.".into());
            }
            Action::Click { .. }
            | Action::Type { .. }
            | Action::Pointer { .. }
            | Action::Find { .. }
            | Action::Selection
            | Action::Key { .. }
            | Action::Scroll { .. }
                if agent.is_none() && !can_input =>
            {
                return Err("Take control of the browser first.".into());
            }
            _ => {}
        }
        match action {
            Action::Navigate { url, embedded } => {
                let url = if let Some(preview) = self.preview.get() {
                    preview.map(url).await?
                } else {
                    url
                };
                page.generation = page.generation.wrapping_add(1);
                page.stop_picker().await;
                let target = self.remote.as_ref().map(|(id, targets)| {
                    targets.read().expect("browser targets").get(id).cloned()
                        .ok_or("Connect to the conversation's remote host before opening a browser.")
                }).transpose()?;
                let ready = page
                    .navigate(
                        url,
                        slots,
                        target,
                        self.runtime.as_ref(),
                        embedded || agent_requires_cef,
                        embedded && agent.is_none() && !paired,
                    )
                    .await?;
                if agent.is_none() {
                    page.manual = paired
                        || page.manual
                        || !page.browser.as_ref().is_some_and(Browser::embedded);
                    if let Some(browser) = page.browser.as_mut().filter(|b| b.embedded()) {
                        browser.activity().signal("click");
                    }
                }
                let mut result = page.state(false).await?;
                result["loading"] = json!(!ready);
                Ok(result)
            }
            Action::History { direction } => {
                if !can_input || agent.is_some() {
                    return Err("Take control of the browser first.".into());
                }
                page.generation = page.generation.wrapping_add(1);
                page.stop_picker().await;
                page.references.clear();
                page.preview_active = false;
                let browser = page.browser.as_mut().ok_or("Open a page first.")?;
                if matches!(direction, HistoryDirection::Reload) {
                    browser.call("Page.reload", json!({})).await?;
                } else {
                    let history = browser.call("Page.getNavigationHistory", json!({})).await?;
                    let index = history["currentIndex"].as_i64().unwrap_or(0);
                    let target = if matches!(direction, HistoryDirection::Back) {
                        index - 1
                    } else {
                        index + 1
                    };
                    let entry = usize::try_from(target)
                        .ok()
                        .and_then(|index| history["entries"].get(index))
                        .and_then(|entry| entry["id"].as_i64())
                        .ok_or("No page in that direction.")?;
                    browser
                        .call("Page.navigateToHistoryEntry", json!({"entryId":entry}))
                        .await?;
                }
                page.state(false).await
            }
            Action::Close => {
                page.close().await;
                page.state(false).await
            }
            action => {
                let Page {
                    browser,
                    references,
                    ..
                } = &mut *page;
                tools::apply(
                    browser.as_mut().ok_or("Open a page first.")?,
                    references,
                    action,
                    agent,
                )
                .await
            }
        }
    }
}

type Turn = Arc<StdMutex<Arc<AtomicBool>>>;
type Routes = Arc<StdMutex<BTreeMap<String, Route>>>;
const MAX_CONNECTIONS: usize = 32;

struct Route {
    task: std::sync::Weak<TaskBrowser>,
    turn: Turn,
}

/// The loopback endpoint every conversation's browser MCP proxy connects to.
/// A request names its conversation by the token in that proxy's arguments.
struct Server {
    address: std::net::SocketAddr,
    directory: tempfile::TempDir,
    routes: Routes,
    worker: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl Server {
    async fn start(slots: Arc<Semaphore>) -> Result<Arc<Self>, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|error| error.to_string())?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        let directory = tempfile::Builder::new()
            .prefix("dogcodes-browser-mcp-")
            .tempdir()
            .map_err(|error| error.to_string())?;
        let routes = Routes::default();
        let accepted = routes.clone();
        let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let worker = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                // A slow request must not hold up other conversations.
                let Ok(permit) = connections.clone().try_acquire_owned() else {
                    continue;
                };
                let (routes, slots) = (accepted.clone(), slots.clone());
                tokio::spawn(async move {
                    serve(socket, &routes, &slots).await;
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

async fn serve(mut socket: tokio::net::TcpStream, routes: &Routes, slots: &Arc<Semaphore>) {
    let mut line = String::new();
    let read = tokio::time::timeout(
        Duration::from_secs(2),
        BufReader::new((&mut socket).take(65537)).read_line(&mut line),
    )
    .await;
    let reply = if matches!(read, Ok(Ok(1..=65536))) {
        let input = serde_json::from_str::<Value>(&line).unwrap_or(Value::Null);
        let route = input["token"].as_str().and_then(|token| {
            let routes = routes.lock().expect("browser routes");
            let route = routes.get(token)?;
            Some((
                route.task.upgrade()?,
                route.turn.lock().expect("browser turn lease").clone(),
            ))
        });
        match route {
            Some((task, lease)) => tools::reply(&task, &lease, slots, &input["request"]).await,
            None => json!({"error":"Browser endpoint unavailable."}),
        }
    } else {
        json!({"error":"Invalid browser request."})
    };
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        socket.write_all(format!("{reply}\n").as_bytes()),
    )
    .await;
}

/// One conversation and executor's route on the shared server. Its token and
/// arguments stay the same across turns, so an agent session can be reused.
struct Endpoint {
    descriptor: AppMcp,
    active: Turn,
    token: String,
    routes: Routes,
    directory: PathBuf,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.revoke();
        self.routes
            .lock()
            .expect("browser routes")
            .remove(&self.token);
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

impl Endpoint {
    fn lease(&self) -> Result<Lease, String> {
        let mut turn = self.active.lock().expect("browser turn lease");
        if turn.load(Ordering::Acquire) {
            return Err("There is already an active browser turn for this conversation.".into());
        }
        let active = Arc::new(AtomicBool::new(true));
        *turn = active.clone();
        Ok(Lease {
            descriptor: self.descriptor.clone(),
            active,
        })
    }

    fn revoke(&self) {
        self.active
            .lock()
            .expect("browser turn lease")
            .store(false, Ordering::Release);
    }

    fn register(server: &Server, program: &Path, task: &Arc<TaskBrowser>) -> Result<Self, String> {
        let token = uuid::Uuid::new_v4().to_string();
        // Its own folder: a driver may write the session's MCP configuration there.
        let directory = server.directory.path().join(&token);
        std::fs::create_dir(&directory).map_err(|error| error.to_string())?;
        let descriptor = AppMcp {
            name: MCP_NAME.into(),
            command: program.to_string_lossy().into_owned(),
            args: vec![
                "--browser-mcp".into(),
                server.address.to_string(),
                token.clone(),
            ],
            directory: directory.to_string_lossy().into_owned(),
        };
        let active = Turn::new(StdMutex::new(Arc::new(AtomicBool::new(false))));
        server.routes.lock().expect("browser routes").insert(
            token.clone(),
            Route {
                task: Arc::downgrade(task),
                turn: active.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use chromium::{HEIGHT, WIDTH};

    async fn mcp(descriptor: &AppMcp, name: &str, arguments: Value) -> Value {
        let mut socket = tokio::net::TcpStream::connect(&descriptor.args[1])
            .await
            .unwrap();
        let request = json!({"token":descriptor.args[2],"request":{
            "method":"tools/call","params":{"name":name,"arguments":arguments}
        }});
        socket
            .write_all(format!("{request}\n").as_bytes())
            .await
            .unwrap();
        let mut reply = String::new();
        BufReader::new(socket).read_line(&mut reply).await.unwrap();
        serde_json::from_str::<Value>(&reply).unwrap()["result"].clone()
    }

    fn content(result: &Value) -> Value {
        assert_ne!(result["isError"], true, "{result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn desktop_mcp_navigation_requires_cef_even_without_an_embedded_flag() {
        let profiles = tempfile::tempdir().unwrap();
        let host = Host {
            profiles: Some(profiles.path().into()),
            program: Some(std::env::current_exe().unwrap()),
            ..Host::default()
        };
        assert!(!host.configured(true));
        assert!(host.configured(false));
        let task = TaskBrowser {
            runtime: Some(runtime::BrowserRuntime::new(profiles.path())),
            ..Default::default()
        };
        let request = json!({"method":"tools/call","params":{
            "name":"browser_navigate","arguments":{"url":"http://127.0.0.1/"}
        }});
        let reply = tools::reply(&task, &AtomicBool::new(true), &host.slots, &request).await;
        assert_eq!(reply["result"]["isError"], true);
        assert!(
            reply["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("not installed")
        );
        assert!(task.page.lock().await.browser.is_none());
    }

    #[tokio::test]
    async fn tab_switch_rejects_stale_input_and_rechecks_policy() {
        let rules = Arc::new(Mutex::new(BTreeMap::new()));
        let task = TaskBrowser {
            policy: Some(rules.clone()),
            ..Default::default()
        };
        task.project.set("project".into()).unwrap();
        let slots = Arc::new(Semaphore::new(2));
        let active = AtomicBool::new(true);
        task.execute(Action::Status, Some(&active), &slots)
            .await
            .unwrap();
        rules.lock().await.insert("project".into(), false);
        assert!(
            task.execute(Action::Status, Some(&active), &slots)
                .await
                .is_err()
        );
        rules.lock().await.insert("project".into(), true);
        let first = task.execute(Action::Status, None, &slots).await.unwrap();
        let id = first["tab"].as_str().unwrap();
        let second = task.execute(Action::NewTab, None, &slots).await.unwrap();
        assert_eq!(second["tabs"][0]["id"], id);
        assert!(
            task.execute_on(Action::Close, None, &slots, Some(id))
                .await
                .is_err()
        );
        task.execute(Action::SwitchTab { id: id.into() }, None, &slots)
            .await
            .unwrap();
        assert_eq!(
            task.execute(Action::Status, Some(&active), &slots)
                .await
                .unwrap(),
            closed_state()
        );
        task.page.lock().await.profile = Some(("work".into(), PathBuf::new()));
        task.execute(Action::Status, Some(&active), &slots)
            .await
            .unwrap();
        rules.lock().await.insert("profile:work".into(), false);
        assert!(
            task.execute(Action::Status, Some(&active), &slots)
                .await
                .is_err()
        );
        rules.lock().await.insert("profile:work".into(), true);
        task.execute(Action::Status, Some(&active), &slots)
            .await
            .unwrap();
        rules.lock().await.insert("global".into(), false);
        assert!(
            task.execute(Action::Status, Some(&active), &slots)
                .await
                .is_err()
        );
        let after = task
            .execute(Action::CloseTab { id: id.into() }, None, &slots)
            .await
            .unwrap();
        assert_eq!(after["tab"], second["tab"]);
    }

    #[tokio::test]
    async fn inactive_browser_endpoint_rejects_agent_actions() {
        let task = Arc::new(TaskBrowser::default());
        let slots = Arc::new(Semaphore::new(1));
        let server = Server::start(slots).await.unwrap();
        let program = std::env::current_exe().unwrap();
        let endpoint = Endpoint::register(&server, &program, &task).unwrap();
        let other =
            Endpoint::register(&server, &program, &Arc::new(TaskBrowser::default())).unwrap();
        assert_eq!(endpoint.descriptor.args[1], other.descriptor.args[1]);
        assert_ne!(endpoint.descriptor.args[2], other.descriptor.args[2]);
        assert_ne!(endpoint.descriptor.directory, other.descriptor.directory);
        let lease = endpoint.lease().unwrap();
        let result = mcp(&lease.descriptor, "browser_status", json!({})).await;
        assert_eq!(content(&result), closed_state());
        let descriptor = lease.descriptor.clone();
        drop(lease);
        let result = mcp(&descriptor, "browser_status", json!({})).await;
        assert_eq!(result["isError"], true);
        // A dropped endpoint's token no longer reaches anything.
        let directory = PathBuf::from(&descriptor.directory);
        drop(endpoint);
        assert!(!directory.exists());
        let mut socket = tokio::net::TcpStream::connect(&descriptor.args[1])
            .await
            .unwrap();
        let request = json!({"token":descriptor.args[2],"request":{"method":"ping"}});
        socket
            .write_all(format!("{request}\n").as_bytes())
            .await
            .unwrap();
        let mut reply = String::new();
        BufReader::new(socket).read_line(&mut reply).await.unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&reply).unwrap()["error"],
            "Browser endpoint unavailable."
        );
    }

    async fn serve_page(html: impl Into<String>) -> (String, tokio::task::JoinHandle<()>) {
        let html = html.into();
        let host = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", host.local_addr().unwrap());
        let server = tokio::spawn(async move {
            while let Ok((mut socket, _)) = host.accept().await {
                let mut request = String::new();
                if BufReader::new(&mut socket)
                    .read_line(&mut request)
                    .await
                    .is_err()
                {
                    continue;
                }
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{html}",
                    html.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });

        (url, server)
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "requires DOGCODES_TEST_CEF_PROFILES from an isolated CEF acceptance run"]
    async fn embedded_disconnect_keeps_retry_url_until_explicit_close() {
        let root = PathBuf::from(std::env::var_os("DOGCODES_TEST_CEF_PROFILES").unwrap());
        let task = TaskBrowser {
            runtime: Some(runtime::BrowserRuntime::new(&root)),
            ..Default::default()
        };
        let slots = Arc::new(Semaphore::new(1));
        let (url, server) = serve_page("<title>Reconnect</title>").await;
        let navigate = || Action::Navigate {
            url: url.clone(),
            embedded: true,
        };
        let first = task.execute(navigate(), None, &slots).await.unwrap();
        {
            let mut page = task.page.lock().await;
            let browser = page.browser.as_mut().unwrap();
            let _ = browser.call("Browser.close", json!({})).await;
            assert!(!browser.connected());
        }
        let lost = task.execute(Action::Status, None, &slots).await.unwrap();
        assert_eq!(lost["disconnected"], true);
        assert_eq!(lost["url"], format!("{url}/"));
        let retried = task.execute(navigate(), None, &slots).await.unwrap();
        assert_eq!(retried["tab"], first["tab"]);
        assert_eq!(retried["open"], true);
        task.execute(Action::Close, None, &slots).await.unwrap();
        let closed = task.execute(Action::Status, None, &slots).await.unwrap();
        assert!(closed.get("disconnected").is_none());
        assert!(closed.get("url").is_none());
        server.abort();
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "requires DOGCODES_TEST_CEF_PROFILES from an isolated CEF acceptance run"]
    async fn embedded_agent_yields_and_resumes() {
        let root = PathBuf::from(std::env::var_os("DOGCODES_TEST_CEF_PROFILES").unwrap());
        let task = TaskBrowser {
            runtime: Some(runtime::BrowserRuntime::new(&root)),
            ..Default::default()
        };
        let slots = Arc::new(Semaphore::new(1));
        let agent = AtomicBool::new(true);
        let (url, server) = serve_page(r"<title>0</title><input autofocus><script>document.onclick=()=>document.title=String(+document.title+1)</script>").await;
        let request = json!({"method":"tools/call","params":{
            "name":"browser_navigate","arguments":{"url":url}
        }});
        let reply = tools::reply(&task, &agent, &slots, &request).await;
        let status = content(&reply["result"]);
        assert_eq!(status["embedded"], true);
        assert_eq!(status["manual"], false);
        let click = || Action::Click {
            reference: None,
            button: None,
            count: None,
            x: Some(0.5),
            y: Some(0.5),
        };
        let start = std::time::Instant::now();
        task.execute(
            Action::Click {
                reference: None,
                button: None,
                count: None,
                x: Some(0.05),
                y: Some(0.025),
            },
            Some(&agent),
            &slots,
        )
        .await
        .unwrap();
        task.execute(
            Action::Type {
                text: "test".into(),
            },
            Some(&agent),
            &slots,
        )
        .await
        .unwrap();
        task.execute(
            Action::Key {
                key: "Backspace".into(),
                modifiers: 0,
            },
            Some(&agent),
            &slots,
        )
        .await
        .unwrap();
        task.execute(
            Action::Scroll {
                reference: None,
                x: None,
                y: None,
                delta: 120.,
                delta_x: 0.,
            },
            Some(&agent),
            &slots,
        )
        .await
        .unwrap();
        let value = task
            .execute(
                Action::Evaluate {
                    expression: "document.querySelector('input').value".into(),
                },
                Some(&agent),
                &slots,
            )
            .await
            .unwrap();
        assert_eq!(value["value"], "tes");
        for _ in 0..3 {
            task.execute(click(), Some(&agent), &slots).await.unwrap();
        }
        assert!(
            start.elapsed() < Duration::from_millis(700),
            "Agent input triggered an idle delay"
        );
        assert!(
            task.execute_from(click(), None, &slots, None, true)
                .await
                .is_err()
        );
        {
            let mut page = task.page.lock().await;
            let browser = page.browser.as_mut().unwrap();
            assert!(!browser.user_busy().unwrap());
            browser.test_external_click().await;
            assert!(
                browser.user_busy().unwrap(),
                "Native input binding missed a trusted click"
            );
        }
        let start = std::time::Instant::now();
        task.execute(click(), Some(&agent), &slots).await.unwrap();
        assert!(start.elapsed() >= Duration::from_millis(650));
        assert_eq!(
            task.execute(Action::Status, None, &slots).await.unwrap()["title"],
            "6"
        );
        task.execute(Action::SidebarEditing { active: true }, None, &slots)
            .await
            .unwrap();
        let (result, ()) = tokio::join!(task.execute(click(), Some(&agent), &slots), async {
            tokio::time::sleep(Duration::from_millis(120)).await;
            task.execute(Action::NewTab, None, &slots).await.unwrap();
        });
        assert!(result.unwrap_err().contains("tab changed"));
        task.page.lock().await.close_all().await;
        server.abort();
    }

    #[tokio::test]
    #[ignore = "requires Chromium and uses isolated loopback pages"]
    async fn chromium_extended_tools() {
        let (child,frame_server)=serve_page(r#"<button onclick="parent.postMessage('child','*')">Foreign</button><input aria-label="Remote input" oninput="parent.postMessage(this.value,'*')">"#).await;
        let child = child.replace("127.0.0.1", "localhost");
        let html = format!(
            r#"<!doctype html><title>tools</title>
          <input aria-label="Name" value="before">
          <select aria-label="Pick"><option value="1">A</option><option value="2">B</option></select>
          <input type="file" aria-label="File" onchange="document.title=this.files[0].name">
          <button onmouseover="document.title='hovered'">Hover</button>
          <button onclick="document.title=confirm('Proceed?')?'yes':'no'">Ask</button>
          <button onmouseup="document.title='dragged'">Drop</button>
          <br><iframe style="margin:45px" src="{child}"></iframe>
          <script>onmessage=e=>document.title=e.data; console.warn("fixture-log");fetch('/?token=private');</script>"#
        );
        let (url, server) = serve_page(html).await;
        let task = Arc::new(TaskBrowser::default());
        let slots = Arc::new(Semaphore::new(2));
        let endpoints = Server::start(slots.clone()).await.unwrap();
        let endpoint =
            Endpoint::register(&endpoints, &std::env::current_exe().unwrap(), &task).unwrap();
        let lease = endpoint.lease().unwrap();
        let d = &lease.descriptor;
        content(&mcp(d, "browser_navigate", json!({"url":url})).await);
        content(
            &mcp(
                d,
                "browser_wait_for",
                json!({"text":"Hover","selector":"button"}),
            )
            .await,
        );
        assert_eq!(
            mcp(
                d,
                "browser_wait_for",
                json!({"selector":"#absent","timeoutMs":50})
            )
            .await["isError"],
            true
        );
        assert!(
            content(&mcp(d, "browser_console", json!({})).await)
                .to_string()
                .contains("fixture-log")
        );
        let network = content(&mcp(d, "browser_network", json!({})).await);
        assert!(!network.to_string().contains("private") && network.to_string().contains("GET"));
        let snapshot = content(&mcp(d, "browser_snapshot", json!({})).await);
        let el = |name: &str| {
            snapshot["elements"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["name"] == name && v["role"] != "StaticText")
                .unwrap_or_else(|| panic!("Missing {name}: {snapshot}"))["ref"]
                .clone()
        };
        content(&mcp(d, "browser_fill", json!({"ref":el("Name"),"text":"new"})).await);
        content(&mcp(d, "browser_select", json!({"ref":el("Pick"),"value":"2"})).await);
        assert_eq!(
            content(
                &mcp(
                    d,
                    "browser_evaluate",
                    json!({"expression":"document.querySelector('input').value"})
                )
                .await
            )["value"],
            "new"
        );
        assert_eq!(
            content(
                &mcp(
                    d,
                    "browser_evaluate",
                    json!({"expression":"document.querySelector('select').value"})
                )
                .await
            )["value"],
            "2"
        );
        content(
            &mcp(
                d,
                "browser_upload",
                json!({"ref":el("File"),"name":"ok.txt","content":"b2s="}),
            )
            .await,
        );
        assert_eq!(
            content(&mcp(d, "browser_status", json!({})).await)["title"],
            "ok.txt"
        );
        content(&mcp(d, "browser_hover", json!({"ref":el("Hover")})).await);
        assert_eq!(
            content(&mcp(d, "browser_status", json!({})).await)["title"],
            "hovered"
        );
        content(
            &mcp(
                d,
                "browser_drag",
                json!({"from":el("Hover"),"to":el("Drop")}),
            )
            .await,
        );
        assert_eq!(
            content(&mcp(d, "browser_status", json!({})).await)["title"],
            "dragged"
        );
        let _ = mcp(d, "browser_click", json!({"ref":el("Ask")})).await;
        assert_eq!(
            content(&mcp(d, "browser_dialog", json!({})).await)["message"],
            "Proceed?"
        );
        content(&mcp(d, "browser_dialog", json!({"accept":true})).await);
        assert_eq!(
            content(&mcp(d, "browser_status", json!({})).await)["title"],
            "yes"
        );
        assert!(
            !task
                .page
                .lock()
                .await
                .browser
                .as_ref()
                .unwrap()
                .events()
                .frames
                .is_empty(),
            "expected an out-of-process iframe"
        );
        content(&mcp(d, "browser_click", json!({"ref":el("Foreign")})).await);
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(
            content(&mcp(d, "browser_status", json!({})).await)["title"],
            "child"
        );
        content(
            &mcp(
                d,
                "browser_fill",
                json!({"ref":el("Remote input"),"text":"remote"}),
            )
            .await,
        );
        content(&mcp(d, "browser_type", json!({"text":"!"})).await);
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(
            content(&mcp(d, "browser_status", json!({})).await)["title"],
            "remote!"
        );
        content(&mcp(d, "browser_resize", json!({"width":900,"height":600})).await);
        let first = content(&mcp(d, "browser_tabs", json!({})).await)["active"].clone();
        let other =
            content(&mcp(d, "browser_tabs", json!({"action":"new"})).await)["active"].clone();
        assert_ne!(first, other);
        content(&mcp(d, "browser_tabs", json!({"action":"switch","id":first})).await);
        content(&mcp(d, "browser_tabs", json!({"action":"close","id":other})).await);
        assert_eq!(
            content(&mcp(d, "browser_record", json!({"enabled":true})).await)["pending"],
            true
        );
        task.execute(Action::Takeover, None, &slots).await.unwrap();
        for name in [
            "browser_tabs",
            "browser_record",
            "browser_network",
            "browser_resize",
        ] {
            assert_eq!(mcp(d, name, json!({})).await["isError"], true);
        }
        task.execute(Action::Close, None, &slots).await.unwrap();
        server.abort();
        frame_server.abort();
    }

    #[tokio::test]
    #[ignore = "requires locally installed Chromium, talks only to a local test page"]
    async fn chromium_actionability_and_stream() {
        let html = r#"<!doctype html><title>Browser fixture</title>
                    <style>button{width:130px;height:45px}#cover{position:absolute;left:8px;top:8px;z-index:4}
                    #dot{position:fixed;pointer-events:none;bottom:0;width:40px;height:40px;background:red;animation:slide 1s infinite alternate linear}
                    @keyframes slide{from{left:0}to{left:70%}}</style>
                    <div style="height:60px"></div>
                    <button style="position:absolute;left:8px;top:8px">Target</button>
                    <button id="cover" onclick="document.title='wrong'">Cover</button>
                    <button disabled>Disabled</button><input type=checkbox checked aria-label="Check">
                    <button onclick="document.title='normal'">Normal</button>
                    <iframe srcdoc="<button onclick='parent.document.title=&quot;inner&quot;'>Inner</button>"></iframe>
                    <div id="dot"></div><div id="shadow"></div><script>
                    document.querySelector('#shadow').attachShadow({mode:'open'}).innerHTML='<button onclick="document.title=123">Shadow</button>';
                    for(let i=0;i<300;i++){let b=document.createElement('button');b.textContent='row'+i;document.body.append(b)}</script>"#;
        let (url, server) = serve_page(html).await;
        let task = Arc::new(TaskBrowser::default());
        let slots = Arc::new(Semaphore::new(1));
        let endpoints = Server::start(slots.clone()).await.unwrap();
        let endpoint =
            Endpoint::register(&endpoints, &std::env::current_exe().unwrap(), &task).unwrap();
        let lease = endpoint.lease().unwrap();
        let descriptor = lease.descriptor.clone();
        assert_eq!(
            content(&mcp(&descriptor, "browser_navigate", json!({"url":url})).await)["open"],
            true
        );
        let snapshot = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let snapshot = content(&mcp(&descriptor, "browser_snapshot", json!({})).await);
                if snapshot["title"] == "Browser fixture" {
                    break snapshot;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(snapshot["truncated"], true);
        let mut rows = snapshot["elements"].as_array().unwrap().clone();
        let mut next = snapshot;
        while let Some(offset) = next["nextOffset"].as_u64() {
            next = content(&mcp(&descriptor, "browser_snapshot", json!({"offset":offset})).await);
            rows.extend_from_slice(next["elements"].as_array().unwrap());
        }
        let el = |name: &str| {
            rows.iter()
                .find(|v| v["name"] == name && v["role"] != "StaticText")
                .unwrap_or_else(|| panic!("Missing {name}"))
        };
        assert!(el("row299")["ref"].is_number());
        assert!(el("Inner")["frameRef"].is_number());
        assert!(el("Normal")["bounds"].is_array());
        assert_eq!(el("Check")["checked"], "true");
        assert_eq!(el("Disabled")["disabled"], true);
        for name in ["Target", "Disabled"] {
            let response = mcp(&descriptor, "browser_click", json!({"ref":el(name)["ref"]})).await;
            assert_eq!(response["isError"], true, "{name}: {response}");
            assert_eq!(
                content(&mcp(&descriptor, "browser_status", json!({})).await)["title"],
                "Browser fixture"
            );
        }
        assert_eq!(
            mcp(&descriptor, "browser_type", json!({"text":"missing focus"})).await["isError"],
            true
        );
        for (name, title) in [("Normal", "normal"), ("Shadow", "123"), ("Inner", "inner")] {
            content(&mcp(&descriptor, "browser_click", json!({"ref":el(name)["ref"]})).await);
            assert_eq!(
                content(&mcp(&descriptor, "browser_status", json!({})).await)["title"],
                title
            );
        }
        content(&mcp(&descriptor, "browser_snapshot", json!({})).await);
        assert_eq!(
            mcp(
                &descriptor,
                "browser_click",
                json!({"ref":el("Normal")["ref"]})
            )
            .await["isError"],
            true
        );
        let now = std::time::Instant::now();
        let mut images = std::collections::BTreeSet::new();
        let mut since = None;
        for _ in 0..100 {
            let f = task
                .execute(Action::Frame { since }, None, &slots)
                .await
                .unwrap();
            if since == f["sequence"].as_u64() {
                assert!(f.get("image").is_none());
            } else {
                images.insert(f["image"].as_str().unwrap().to_owned());
            }
            since = f["sequence"].as_u64();
            tokio::time::sleep(Duration::from_millis(12)).await;
        }
        eprintln!("{} distinct in {:?}", images.len(), now.elapsed());
        assert!(images.len() > 10);
        task.execute(Action::Close, None, &slots).await.unwrap();
        server.abort();
    }

    #[tokio::test]
    #[ignore = "requires locally installed Chromium, talks only to a local test page"]
    async fn chromium_page_is_shared_by_agent_and_desktop() {
        let html = r#"<!doctype html><title>Browser fixture</title>
                    <input aria-label="Message" style="position:absolute;left:30px;top:80px">
                    <button style="position:absolute;left:30px;top:150px"
                    onclick="this.textContent = 'Sent: ' + document.querySelector('input').value">Send message</button>"#;
        let (url, server) = serve_page(html).await;
        let task = Arc::new(TaskBrowser::default());
        let slots = Arc::new(Semaphore::new(1));
        let endpoints = Server::start(slots.clone()).await.unwrap();
        let endpoint =
            Endpoint::register(&endpoints, &std::env::current_exe().unwrap(), &task).unwrap();
        let lease = endpoint.lease().unwrap();
        let descriptor = lease.descriptor.clone();
        assert_eq!(
            content(&mcp(&descriptor, "browser_navigate", json!({"url":url})).await)["open"],
            true
        );
        let snapshot = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let snapshot = content(&mcp(&descriptor, "browser_snapshot", json!({})).await);
                if snapshot["title"] == "Browser fixture" {
                    break snapshot;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .unwrap();
        let button = snapshot["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|element| element["role"] == "button" && element["name"] == "Send message")
            .unwrap()["ref"]
            .clone();
        let frame = task
            .execute(Action::Frame { since: None }, None, &slots)
            .await
            .unwrap();
        assert!(frame["image"].as_str().unwrap().starts_with("/9j/"));
        assert_eq!(frame["title"], "Browser fixture");
        let mut since = frame["sequence"].as_u64();
        let mut unchanged = 0;
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(25)).await;
            let next = task
                .execute(Action::Frame { since }, None, &slots)
                .await
                .unwrap();
            if next.get("image").is_none() {
                unchanged += 1;
                assert_eq!(next["sequence"].as_u64(), since);
            }
            since = next["sequence"].as_u64();
        }
        assert!(unchanged >= 5, "Static frames should skip the JPEG payload");
        let selection = task
            .execute(
                Action::Annotate {
                    start: annotations::Point {
                        x: 42.0 / f64::from(WIDTH),
                        y: 155.0 / f64::from(HEIGHT),
                    },
                    end: None,
                },
                None,
                &slots,
            )
            .await
            .unwrap();
        assert!(selection["selector"].as_str().unwrap().contains("button"));
        assert!(selection["html"].as_str().unwrap().contains("Send message"));
        assert_eq!(selection["styles"]["position"], "absolute");
        assert!(selection["image"].as_str().unwrap().starts_with("/9j/"));
        let region = task
            .execute(
                Action::Annotate {
                    start: annotations::Point { x: 0.0, y: 0.0 },
                    end: Some(annotations::Point { x: 0.3, y: 0.3 }),
                },
                None,
                &slots,
            )
            .await
            .unwrap();
        assert_eq!(region["region"]["width"].as_f64(), Some(330.0));

        task.execute(Action::Takeover, None, &slots).await.unwrap();
        let blocked = mcp(&descriptor, "browser_click", json!({"ref":button})).await;
        assert_eq!(blocked["isError"], true);
        assert!(
            blocked["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("user has browser control")
        );
        for (phase, buttons) in [("move", 0), ("down", 1), ("up", 0)] {
            let pointer = serde_json::from_value(json!({
                "type":"pointer","phase":phase,"button":0,"buttons":buttons,"count":1,"modifiers":0,
                "x":50.0/f64::from(WIDTH),"y":90.0/f64::from(HEIGHT)
            }))
            .unwrap();
            task.execute(pointer, None, &slots).await.unwrap();
        }
        task.execute(
            Action::Type {
                text: "shared".into(),
            },
            None,
            &slots,
        )
        .await
        .unwrap();
        task.execute(Action::Release, None, &slots).await.unwrap();
        let snapshot = content(&mcp(&descriptor, "browser_snapshot", json!({})).await);
        let button = snapshot["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|element| element["role"] == "button" && element["name"] == "Send message")
            .unwrap()["ref"]
            .clone();
        content(&mcp(&descriptor, "browser_click", json!({"ref":button})).await);
        let snapshot = content(&mcp(&descriptor, "browser_snapshot", json!({})).await);
        assert!(
            snapshot["elements"]
                .as_array()
                .unwrap()
                .iter()
                .any(|element| element["name"] == "Sent: shared")
        );

        drop(lease);
        assert_eq!(
            task.execute(Action::Status, None, &slots).await.unwrap()["open"],
            true
        );
        task.execute(Action::Close, None, &slots).await.unwrap();
        assert_eq!(slots.available_permits(), 1);
        server.abort();
    }

    #[cfg(unix)]
    #[test]
    fn host_probe_reports_only_an_executable_browser() {
        let probe = |browser: &str| {
            std::process::Command::new("/bin/sh")
                .args(["-c", include_str!("chromium-host.sh"), "sh", "probe"])
                .env("DOGCODES_CHROMIUM_PATH", browser)
                .status()
                .unwrap()
                .code()
        };
        assert_eq!(probe("/bin/sh"), Some(0));
        assert_eq!(probe("/nonexistent/chromium"), Some(127));
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires installed Chromium for the execution-target pipe"]
    async fn execution_target_reports_installed_chromium() {
        assert!(Browser::available_on(agent_runtime::local_target()).await);
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires installed Chromium for the execution-target pipe"]
    async fn execution_target_chromium_shares_frames_through_stdio() {
        let slots = Arc::new(Semaphore::new(1));
        let mut browser = Browser::start_remote(
            agent_runtime::local_target(),
            slots.clone().try_acquire_owned().unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(browser.metadata().await.unwrap()["url"], "about:blank");
        assert!(browser.screenshot().await.unwrap().starts_with("/9j/"));
        browser.close().await;
    }

    #[tokio::test]
    #[ignore = "requires installed Chromium; uses only a synthetic cookie"]
    async fn named_profile_keeps_cookies_across_restarts() {
        let root = tempfile::tempdir().unwrap();
        let profile = profiles::named_path(root.path(), "test-profile").unwrap();
        let slots = Arc::new(Semaphore::new(2));
        let mut browser = Browser::start(
            slots.clone().try_acquire_owned().unwrap(),
            Some(profile.clone()),
        )
        .await
        .unwrap();
        assert!(
            Browser::start(
                slots.clone().try_acquire_owned().unwrap(),
                Some(profile.clone())
            )
            .await
            .is_err()
        );
        browser
            .call(
                "Network.setCookies",
                json!({"cookies":[{
                    "name":"browser_fixture","value":"synthetic","url":"https://example.invalid",
                    "expires":chrono::Utc::now().timestamp() + 3600,
                }]}),
            )
            .await
            .unwrap();
        browser.close().await;

        let mut reopened = Browser::start(slots.try_acquire_owned().unwrap(), Some(profile))
            .await
            .unwrap();
        let cookies = reopened
            .call(
                "Network.getCookies",
                json!({"urls":["https://example.invalid"]}),
            )
            .await
            .unwrap();
        assert_eq!(cookies["cookies"][0]["value"], "synthetic");
        reopened.close().await;
    }
}
