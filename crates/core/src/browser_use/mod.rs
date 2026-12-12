//! A conversation-owned Chromium page shared by its local Agent and the desktop.
mod annotations;
mod chromium;
mod profiles;
mod tools;

use crate::Core;
use agent_domain::{ExecutorRef, TargetId, TaskId};
use agent_runtime::SharedTarget;
use chromium::Browser;
use driver_api::AppMcp;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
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

const MAX_PAGES: usize = 4;
type BrowserTargets = Arc<RwLock<BTreeMap<TargetId, SharedTarget>>>;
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
    policy: Option<Arc<Mutex<BTreeMap<String, bool>>>>,
    project: tokio::sync::OnceCell<String>,
    page: Mutex<Page>,
    remote: Option<(TargetId, BrowserTargets)>,
    endpoints: Mutex<BTreeMap<String, Endpoint>>,
    retired: AtomicBool,
}

#[derive(Default)]
struct Page {
    id: String,
    title: String,
    tabs: BTreeMap<String, Box<Page>>,
    browser: Option<Browser>,
    profile: Option<(String, PathBuf)>,
    frame: Option<(std::time::Instant, String)>,
    manual: bool,
    references: BTreeSet<u64>,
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
    Frame,
    Resize {
        width: u64,
        height: u64,
        #[serde(default)]
        mobile: bool,
        appearance: Option<String>,
    },
    Profiles,
    Profile {
        name: Option<String>,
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
    },
    History {
        direction: HistoryDirection,
    },
    Snapshot,
    Screenshot,
    Click {
        #[serde(rename = "ref")]
        reference: Option<u64>,
        x: Option<f64>,
        y: Option<f64>,
    },
    Type {
        text: String,
    },
    Key {
        key: String,
    },
    Scroll {
        x: Option<f64>,
        y: Option<f64>,
        delta: f64,
    },
    Takeover,
    Release,
    Close,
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
        let target = workspace.target_id.as_ref();
        let project = project_key(project_id);
        if !self
            .browser_use
            .policy
            .lock()
            .await
            .get(&project)
            .copied()
            .unwrap_or(false)
        {
            return Ok(None);
        }
        let available = match target {
            Some(id) => self.browser_use.remote_chromium(id).await,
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

    pub async fn browser_use(&self, task_id: &TaskId, mut call: Value) -> Result<Value, String> {
        let expected = call
            .as_object_mut()
            .and_then(|o| o.remove("expectedTab"))
            .map(serde_json::from_value::<String>)
            .transpose()
            .map_err(|e| e.to_string())?;
        let action: Action = serde_json::from_value(call).map_err(|error| error.to_string())?;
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
            let state = self
                .repository
                .task_execution_state(task_id)
                .await
                .map_err(|error| error.to_string())?
                .ok_or("Conversation unavailable.")?;
            let key = project_key(&state.task.project_id);
            let task = self
                .browser_use
                .task(&mut tasks, task_id, state.workspace.target_id);
            let _ = task.project.set(key);
            task
        } else if let Some(task) = tasks.get(task_id) {
            task.clone()
        } else if matches!(action, Action::Status | Action::Frame | Action::Close) {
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
                json!({"global":rules.get("global").copied().unwrap_or(true),"project":rules.get(project).copied().unwrap_or(false),"profile":profile.and_then(|p|rules.get(&p).copied()).unwrap_or(false)}),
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
        task.execute_on(action, None, &self.browser_use.slots, expected.as_deref())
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
    async fn close_all(&mut self) {
        for (_, mut tab) in std::mem::take(&mut self.tabs) {
            tab.close().await;
        }
        self.close().await;
    }

    fn activate(&mut self, mut next: Box<Self>) {
        self.references.clear();
        next.tabs = std::mem::take(&mut self.tabs);
        std::mem::swap(self, next.as_mut());
        self.tabs.insert(next.id.clone(), next);
    }

    fn tab_state(&self) -> Value {
        json!({"id":self.id,"title":self.title,"profile":self.profile.as_ref().map(|v|&v.0)})
    }

    async fn close(&mut self) {
        if let Some(browser) = self.browser.take() {
            browser.close().await;
        }
        self.title.clear();
        self.manual = false;
        self.frame = None;
        self.references.clear();
    }

    async fn state(&mut self, image: bool) -> Result<Value, String> {
        if self
            .browser
            .as_ref()
            .is_some_and(|browser| !browser.connected())
        {
            self.close().await;
        }
        if self.id.is_empty() {
            self.id = uuid::Uuid::new_v4().to_string();
        }
        let tabs: Vec<_> = self.tabs.values().map(|p| p.tab_state()).collect();
        let profile = self.profile.as_ref().map(|(name, _)| name);
        let Some(browser) = &mut self.browser else {
            let mut state = closed_state();
            state["profile"] = json!(profile);
            state["tab"] = json!(self.id);
            state["tabs"] = json!(tabs);
            return Ok(state);
        };
        let metadata = browser.metadata().await?;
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
            "width":width,"height":height,"profile":profile,
        });
        if image {
            if let Ok(history) = browser.call("Page.getNavigationHistory", json!({})).await {
                let index = history["currentIndex"].as_u64().unwrap_or(0);
                let length = history["entries"].as_array().map_or(0, Vec::len);
                result["canGoBack"] = json!(index > 0);
                result["canGoForward"] = json!(index + 1 < length as u64);
            }
            let frame = match &self.frame {
                Some((captured, frame)) if captured.elapsed() < Duration::from_millis(80) => frame,
                _ => {
                    let frame = browser.screenshot().await?;
                    &self.frame.insert((std::time::Instant::now(), frame)).1
                }
            };
            result["image"] = json!(frame);
        }
        Ok(result)
    }

    async fn ensure_browser(
        &mut self,
        slots: &Arc<Semaphore>,
        target: Option<SharedTarget>,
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
            self.browser = Some(match target {
                Some(target) => Browser::start_remote(target, permit).await?,
                None => {
                    Browser::start(permit, self.profile.as_ref().map(|(_, path)| path.clone()))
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
    ) -> Result<bool, String> {
        let url = url::Url::parse(url.trim()).map_err(|_| "Enter a complete http or https URL.")?;
        if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
            return Err("Only http and https pages can be opened.".into());
        }
        self.ensure_browser(slots, target).await?;
        self.frame = None;
        self.references.clear();
        let browser = self.browser.as_mut().ok_or("Open a page first.")?;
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
    async fn allowed(&self, profile: Option<&(String, PathBuf)>) -> bool {
        let Some(policy) = &self.policy else {
            return true;
        };
        let rules = policy.lock().await;
        rules.get("global").copied().unwrap_or(true)
            && self
                .project
                .get()
                .and_then(|p| rules.get(p))
                .copied()
                .unwrap_or(false)
            && profile.is_none_or(|(name, _)| rules.get(&format!("profile:{name}")) == Some(&true))
    }

    /// Agent leases and manual input share the page lock. Takeover acknowledges only
    /// after earlier actions finish, and later Agent mutations observe the new owner.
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
        let mut page = self.page.lock().await;
        if expected.is_some_and(|id| page.id != id) {
            return Err("Active browser tab changed.".into());
        }
        if self.retired.load(Ordering::Acquire) {
            return Err("This conversation was closed.".into());
        }
        if agent.is_some() && !self.allowed(page.profile.as_ref()).await {
            return Err("Browser access is disabled.".into());
        }
        if agent.is_some_and(|active| !active.load(Ordering::Acquire)) {
            return Err("Browser tools are available only during this Agent's active turn.".into());
        }
        match action {
            Action::Status => return page.state(false).await,
            Action::NewTab if agent.is_none() => {
                if page.tabs.len() >= MAX_PAGES - 1 {
                    return Err("Close a tab first.".into());
                }
                if page.id.is_empty() {
                    page.id = uuid::Uuid::new_v4().to_string();
                }
                page.activate(Box::default());
                return page.state(false).await;
            }
            Action::SwitchTab { id } if agent.is_none() => {
                if id != page.id {
                    let next = page.tabs.remove(&id).ok_or("Tab closed.")?;
                    page.activate(next);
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
            } if agent.is_none() => {
                if let Some(browser) = &mut page.browser
                    && browser
                        .resize(width, height, mobile, appearance.as_deref().unwrap_or(""))
                        .await?
                {
                    page.frame = None;
                    page.references.clear();
                }
                return Ok(json!({"ok":true}));
            }
            Action::Frame if agent.is_none() => return page.state(true).await,
            Action::Takeover | Action::Release if agent.is_none() => {
                if page.browser.is_none() {
                    return Err("Open a page first.".into());
                }
                page.manual = matches!(action, Action::Takeover);
                page.references.clear();
                return page.state(false).await;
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
                if page.browser.is_some() && !page.manual {
                    return Err("Take control before importing browser cookies.".into());
                }
                page.ensure_browser(slots, None).await?;
                page.manual = true;
                let browser = page.browser.as_mut().ok_or("Browser unavailable.")?;
                let count = cookies.len();
                browser
                    .call("Network.setCookies", json!({"cookies":cookies}))
                    .await?;
                let mut state = page.state(false).await?;
                state["imported"] = json!(count);
                return Ok(state);
            }
            Action::Frame
            | Action::NewTab
            | Action::SwitchTab { .. }
            | Action::CloseTab { .. }
            | Action::Access { .. }
            | Action::Resize { .. }
            | Action::Takeover
            | Action::Release
            | Action::Profiles
            | Action::Profile { .. }
            | Action::Annotate { .. }
            | Action::ImportCookies { .. } => {
                return Err("Action is reserved for the desktop.".into());
            }
            Action::Snapshot | Action::Screenshot => {}
            _ if agent.is_some() && page.manual => {
                return Err("The user has browser control. Wait until they return control.".into());
            }
            Action::Navigate { .. }
                if agent.is_none()
                    && !page.manual
                    && page.browser.as_ref().is_some_and(Browser::connected) =>
            {
                return Err("Take control of the browser first.".into());
            }
            Action::Click { .. }
            | Action::Type { .. }
            | Action::Key { .. }
            | Action::Scroll { .. }
                if agent.is_none() && !page.manual =>
            {
                return Err("Take control of the browser first.".into());
            }
            _ => {}
        }
        match action {
            Action::Navigate { url } => {
                let target = self.remote.as_ref().map(|(id, targets)| {
                    targets.read().expect("browser targets").get(id).cloned()
                        .ok_or("Connect to the conversation's remote host before opening a browser.")
                }).transpose()?;
                let ready = page.navigate(url, slots, target).await?;
                if agent.is_none() {
                    page.manual = true;
                }
                let mut result = page.state(false).await?;
                result["loading"] = json!(!ready);
                Ok(result)
            }
            Action::History { direction } => {
                if !page.manual || agent.is_some() {
                    return Err("Take control of the browser first.".into());
                }
                page.references.clear();
                page.frame = None;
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
                page.frame = None;
                let Page {
                    browser,
                    references,
                    ..
                } = &mut *page;
                tools::apply(
                    browser.as_mut().ok_or("Open a page first.")?,
                    references,
                    action,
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
    async fn tab_switch_rejects_stale_input_and_rechecks_policy() {
        let rules = Arc::new(Mutex::new(BTreeMap::new()));
        let task = TaskBrowser {
            policy: Some(rules.clone()),
            ..Default::default()
        };
        task.project.set("project".into()).unwrap();
        let slots = Arc::new(Semaphore::new(2));
        let active = AtomicBool::new(true);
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

    #[tokio::test]
    #[ignore = "requires locally installed Chromium, talks only to a local test page"]
    async fn chromium_page_is_shared_by_agent_and_desktop() {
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
                let html = r#"<!doctype html><title>Browser fixture</title>
                    <input aria-label="Message" style="position:absolute;left:30px;top:80px">
                    <button style="position:absolute;left:30px;top:150px"
                    onclick="this.textContent = 'Sent: ' + document.querySelector('input').value">Send message</button>"#;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{html}",
                    html.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });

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
        let frame = task.execute(Action::Frame, None, &slots).await.unwrap();
        assert!(frame["image"].as_str().unwrap().starts_with("/9j/"));
        assert_eq!(frame["title"], "Browser fixture");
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
        task.execute(
            Action::Click {
                reference: None,
                x: Some(50.0 / f64::from(WIDTH)),
                y: Some(90.0 / f64::from(HEIGHT)),
            },
            None,
            &slots,
        )
        .await
        .unwrap();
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
