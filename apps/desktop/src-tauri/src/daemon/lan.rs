//! Desktop-to-desktop LAN sharing. Starts with the main window unless explicitly disabled.
//! Personal access and optional SSH sharing are directional. Pending confirmations live in memory only.
mod access;
mod attachments;
mod bridge;
mod catalog;
mod chat;
mod computers;
mod discovery;
mod identity;
mod mention;
mod preview;
mod runtime;
mod wan;
mod wire;

use super::Core;
use catalog::Project;
use identity::Identity;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    net::TcpListener,
    sync::Mutex,
    task::{JoinHandle, JoinSet},
};
use wire::{Reply, Request};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Error {
    Identity,
    Storage,
    Network,
    Invalid,
    Denied,
    Expired,
    Disabled,
    Busy,
    Conflict,
    AgentUnavailable,
    Rejected,
}
type Result<T> = std::result::Result<T, Error>;
fn decode_key(s: &str) -> Result<[u8; 32]> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(s, &mut bytes).map_err(|_| Error::Invalid)?;
    Ok(bytes)
}
fn label(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()
        && s.chars().count() <= 48
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
    .then(|| s.to_owned())
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct Config {
    identity: String,
    #[serde(default)]
    internet_host: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    disabled: bool,
    // Limited pairings must never be upgraded to personal access.
    #[serde(default, rename = "personalLinks")]
    links: BTreeMap<String, Link>,
    #[serde(default, rename = "personalGrants")]
    grants: BTreeMap<String, Grant>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Link {
    #[serde(default)]
    internet: Option<String>,
    name: String,
    address: SocketAddrV4,
    id: String,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
struct Grant {
    #[serde(default)]
    synced: bool,
    #[serde(default)]
    internet: Option<String>,
    name: String,
    approved: BTreeMap<String, Project>,
    id: String,
}
impl Grant {
    fn can_operate(&self, project: &Project) -> bool {
        project.target.is_none() || self.approved.get(&project.id) == Some(project)
    }
}
struct Pending {
    name: String,
    peer: String,
    // Only outbound invitations have a return route.
    address: Option<SocketAddrV4>,
    expires: Instant,
}
struct State {
    access: access::Access,
    config: Config,
    pair_error: Option<Error>,
    pending: BTreeMap<String, Pending>,
}
struct Shared {
    internet: wan::Internet,
    pool: wire::Pool,
    control: std::sync::Weak<super::ServiceControl>,
    project_gate: Arc<tokio::sync::RwLock<()>>,
    core: Arc<Core>,
    directory: PathBuf,
    name: String,
    identity: Identity,
    state: Mutex<State>,
}
impl Shared {
    async fn pending(
        &self,
        id: String,
        peer: String,
        name: String,
        address: Option<SocketAddrV4>,
    ) -> Result<()> {
        let name = label(&name).ok_or(Error::Invalid)?;
        let mut state = self.state.lock().await;
        let now = Instant::now();
        if address.is_some() {
            state.pair_error = None;
        }
        state.pending.retain(|_, p| {
            p.expires > now && (p.peer != peer || p.address.is_some() != address.is_some())
        });
        if state.pending.len() >= 8 {
            return Err(Error::Busy);
        }
        state.pending.insert(
            id,
            Pending {
                name,
                peer,
                address,
                expires: now + Duration::from_mins(2),
            },
        );
        Ok(())
    }

    async fn check(&self, peer: &str, id: &str) -> Reply {
        let state = self.state.lock().await;
        if state.config.grants.get(peer).is_some_and(|g| g.id == id) {
            Reply::Accepted
        } else if state
            .pending
            .get(id)
            .is_some_and(|p| p.peer == peer && p.address.is_none() && p.expires > Instant::now())
        {
            Reply::Waiting
        } else {
            Reply::Denied
        }
    }

    async fn read(&self, peer: &str, request: Request) -> Result<Reply> {
        let (Request::Catalog { link, .. }
        | Request::Transfer { link, .. }
        | Request::Composer { link, .. }
        | Request::Quota { link, .. }
        | Request::Models { link, .. }
        | Request::History { link, .. }
        | Request::Read { link, .. }
        | Request::Conversation { link, .. }) = &request
        else {
            return Err(Error::Denied);
        };
        let state = self.state.lock().await;
        let grant = state
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == *link)
            .cloned()
            .ok_or(Error::Denied)?;
        drop(state);
        let response = match request {
            Request::Composer { mut query, .. } => {
                let _gate = self.project_gate.read().await;
                let snapshot = catalog::snapshot(&self.core).await?;
                if !catalog::projects(&snapshot).any(|p| {
                    p.id == query.project && p.version == query.version && grant.can_operate(&p)
                }) {
                    return Err(Error::Denied);
                }
                if let Some(task) = &query.task {
                    chat::checked_task(&snapshot, &grant, &query.project, task)?;
                }
                if let crate::workspace_service::composer::Action::Commands { executor } =
                    &mut query.action
                {
                    // Resolve the public provider exactly as a subsequent LAN turn does.
                    *executor = chat::executors(&self.core, &snapshot, &query.project)
                        .await?
                        .into_iter()
                        .find(|e| e.provider_id == executor.provider_id)
                        .ok_or(Error::Denied)?;
                }
                let c = self.control.upgrade().ok_or(Error::Disabled)?;
                Reply::Composer(
                    crate::remote_workspace::composer(&self.core, &c.targets, query, false)
                        .await
                        .map_err(|_| Error::Denied)?,
                )
            }
            Request::Transfer {
                project,
                version,
                transfer,
                ..
            } => self.transfer(&grant, &project, version, transfer).await?,
            Request::Quota {
                project,
                task,
                provider,
                ..
            } => chat::quota(&self.core, &grant, &project, task.as_deref(), &provider).await?,
            Request::Models {
                project, provider, ..
            } => chat::models(&self.core, &grant, &project, &provider).await?,
            Request::History { offset, .. } => catalog::history(&self.core, &grant, offset).await?,
            Request::Catalog { offset, .. } => {
                catalog::list(&self.core, &grant, &self.name, offset).await?
            }
            Request::Read { project, .. } => catalog::read(&self.core, &grant, &project).await?,
            Request::Conversation {
                project,
                task,
                before,
                ..
            } => chat::conversation(&self.core, &grant, &project, &task, before.as_deref()).await?,
            _ => return Err(Error::Denied),
        };
        // Recheck the grant after asynchronous reads in case access was revoked.
        if self.state.lock().await.config.grants.get(peer) != Some(&grant) {
            return Err(Error::Denied);
        }
        Ok(response)
    }

    // A request already represents the initiating user's consent. Only save a
    // link after the pinned host confirms this exact pairing transcript.
    async fn await_approval(self: Arc<Self>, id: String, peer: String, address: SocketAddrV4) {
        let request = Request::Check { link: id.clone() };
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if self
                .state
                .lock()
                .await
                .pending
                .get(&id)
                .is_none_or(|p| p.expires <= Instant::now())
            {
                return;
            }
            let reply = match wire::exchange(&self.identity, address, Some(&peer), &request).await {
                Ok((_, _, Reply::Waiting)) | Err(Error::Network) => continue,
                Ok((_, _, reply)) => reply,
                Err(_) => Reply::Denied,
            };
            let mut state = self.state.lock().await;
            let Some(pending) = state.pending.get(&id) else {
                return;
            };
            if pending.expires <= Instant::now() {
                return;
            }
            if matches!(reply, Reply::Accepted) {
                let mut config = state.config.clone();
                config.links.insert(
                    peer.clone(),
                    Link {
                        internet: None,
                        name: pending.name.clone(),
                        address,
                        id: id.clone(),
                    },
                );
                if identity::save(&self.directory, &config).is_err() {
                    state.pair_error = Some(Error::Storage);
                } else {
                    self.internet.changed(&state.config, &config);
                    state.config = config;
                }
            } else {
                state.pair_error = Some(Error::Rejected);
            }
            state.pending.remove(&id);
            return;
        }
    }

    fn close_owned(&self, ids: Vec<(String, String)>) {
        if let Some(c) = self.control.upgrade() {
            for (id, epoch) in ids {
                let c = c.clone();
                tokio::spawn(async move {
                    let _ = c.terminals.close(&id, &epoch).await;
                });
            }
        }
    }

    async fn change(&self, call: Call) -> Result<()> {
        let mut state = self.state.lock().await;
        let mut config = state.config.clone();
        let reset = match &call {
            Call::Revoke { key } => Some((key.clone(), None)),
            Call::RevokeProject { key, project, .. } => Some((key.clone(), Some(project.clone()))),
            Call::Approve { id, .. } => state.pending.get(id).map(|p| (p.peer.clone(), None)),
            _ => None,
        };
        let mut confirmed = None;
        match call {
            Call::ReleaseDevices { key, revision } => {
                if config.grants.get(&key).is_none_or(|g| g.id != revision) {
                    return Err(Error::Denied);
                }
                state.access.release(&key);
                return Ok(());
            }
            Call::Approve { id } => {
                let p = state
                    .pending
                    .get(&id)
                    .filter(|p| p.expires > Instant::now())
                    .ok_or(Error::Expired)?;
                if p.address.is_some() {
                    return Err(Error::Invalid);
                }
                let grant = Grant {
                    synced: false,
                    internet: None,
                    name: p.name.clone(),
                    approved: BTreeMap::new(),
                    id: id.clone(),
                };
                config.grants.insert(p.peer.clone(), grant);
                confirmed = Some(id);
            }
            Call::ShareSsh {
                key,
                revision,
                project,
                version,
                target,
            } => {
                let grant = config
                    .grants
                    .get_mut(&key)
                    .filter(|g| g.id == revision)
                    .ok_or(Error::Denied)?;
                let snapshot = catalog::snapshot(&self.core).await?;
                let p = catalog::projects(&snapshot)
                    .find(|p| {
                        p.id == project
                            && p.version == version
                            && p.target.as_ref() == Some(&target)
                    })
                    .ok_or(Error::Denied)?;
                grant.approved.insert(project, p);
            }
            Call::RevokeProject {
                key,
                revision,
                project,
            } => {
                let grant = config
                    .grants
                    .get_mut(&key)
                    .filter(|g| g.id == revision)
                    .ok_or(Error::Denied)?;
                grant.approved.remove(&project).ok_or(Error::Denied)?;
            }
            Call::Reject { id } => {
                state.pending.remove(&id);
                return Ok(());
            }
            Call::Revoke { key } => {
                config.grants.remove(&key);
            }
            Call::Forget { key } => {
                config.links.remove(&key);
            }
            _ => return Err(Error::Invalid),
        }
        identity::save(&self.directory, &config)?;
        state
            .access
            .local
            .retain(|l| config.links.contains_key(&l.key));
        self.internet.changed(&state.config, &config);
        state.config = config;
        if let Some((peer, project)) = reset {
            self.close_owned(state.access.revoke(&peer, project.as_deref()));
        }
        if let Some(id) = confirmed {
            state.pending.remove(&id);
        }
        Ok(())
    }
}

struct Runtime {
    shared: Arc<Shared>,
    listener: JoinHandle<()>,
    approvals: JoinSet<()>,
    discovery: Option<discovery::Discovery>,
    port: u16,
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

impl Runtime {
    async fn start(shared: Arc<Shared>, bind: Ipv4Addr) -> Result<Self> {
        // Keep manual connections useful across restarts even without multicast.
        let preferred = shared.state.lock().await.config.port;
        let socket = match TcpListener::bind((bind, preferred)).await {
            Ok(socket) => socket,
            Err(_) if preferred != 0 => TcpListener::bind((bind, 0)).await?,
            Err(e) => return Err(e.into()),
        };
        let port = socket.local_addr()?.port();
        {
            let mut state = shared.state.lock().await;
            if preferred != port || state.config.name != shared.name || state.config.disabled {
                state.config.disabled = false;
                state.config.port = port;
                state.config.name.clone_from(&shared.name);
                identity::save(&shared.directory, &state.config)?;
            }
        }
        let discovery = if bind.is_loopback() {
            None
        } else {
            discovery::Discovery::start(&shared.name, port, shared.identity.public).ok()
        };
        let host = shared.clone();
        let listener = tokio::spawn(async move {
            let mut jobs = JoinSet::new();
            loop {
                tokio::select! {
                    _=jobs.join_next(), if !jobs.is_empty()=>{},
                    accepted=socket.accept(), if jobs.len()<32=>{
                        let Ok((stream,SocketAddr::V4(addr)))=accepted else{
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue
                        };
                        if discovery::local(addr) && matches!(stream.local_addr(),Ok(SocketAddr::V4(dest)) if discovery::local(dest)) {
                            jobs.spawn(wire::serve(host.clone(),stream));
                        }
                    }
                }
            }
        });
        shared.core.attach_computers(shared.clone());
        let mut approvals = JoinSet::new();
        approvals.spawn(wan::supervise(shared.clone()));
        Ok(Self {
            shared,
            listener,
            approvals,
            discovery,
            port,
        })
    }

    async fn status(&self) -> Result<Value> {
        let mut nearby = self
            .discovery
            .as_ref()
            .map(discovery::Discovery::nearby)
            .unwrap_or_default();
        let addresses = discovery::addresses()
            .into_iter()
            .map(|ip| SocketAddrV4::new(ip, self.port))
            .collect::<Vec<_>>();
        let mut state = self.shared.state.lock().await;
        let now = Instant::now();
        state.pending.retain(|_, p| p.expires > now);
        let pending = state
            .pending
            .iter()
            .map(|(id, p)| {
                json!({
                    "id": id, "name": p.name, "inbound": p.address.is_none(), "address": p.address,
                    "seconds": (p.expires-now).as_secs(), "code": id[..12].to_ascii_uppercase()
                })
            })
            .collect::<Vec<_>>();
        let paths = self.shared.pool.paths().await;
        let links = state
            .config
            .links
            .iter()
            .map(|(key, link)| {
                // A linked host already has a project row. Keep the discovery
                // cache intact for routing and only trim the pairing candidates.
                let before = nearby.len();
                if let Ok(k) = decode_key(key) {
                    nearby.retain(|n| !n.matches(&k));
                }
                let visible = nearby.len() != before;
                json!({"key": key, "name": link.name, "nearby": visible, "internet":link.internet.is_some(),"path":paths.get(key), "revision":link.id})
            })
            .collect::<Vec<_>>();
        let grants = state.config
            .grants
            .iter()
            .map(|(key, g)| {
                json!({
                    "key": key, "name": g.name, "revision": g.id,"internet":g.internet.is_some(),"listening":self.shared.internet.listening(),"synced":g.synced,"sharing":state.access.sharing(key),
                    "approved": g.approved.values().collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        let pair_error = state.pair_error.map(|e| format!("{e:?}"));
        Ok(json!({
            "enabled": true, "name": self.shared.name, "addresses": addresses,
            "discovery": self.discovery.is_some(), "nearby": nearby, "pending": pending,
            "links": links, "grants": grants, "pairError": pair_error
        }))
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Call {
    SetInternet {
        key: String,
        revision: String,
        enabled: bool,
    },
    Provide {
        key: String,
        project: String,
        task: String,
        device: access::Device,
        session: String,
        action: Value,
    },
    Startup,
    Status,
    Enable {
        name: String,
    },
    Disable,
    Pair {
        address: SocketAddrV4,
    },
    ReleaseDevices {
        key: String,
        revision: String,
    },
    Approve {
        id: String,
    },
    ShareSsh {
        key: String,
        revision: String,
        project: String,
        version: u64,
        target: agent_domain::TargetId,
    },
    RevokeProject {
        key: String,
        revision: String,
        project: String,
    },
    Transfer {
        key: String,
        project: String,
        version: u64,
        transfer: attachments::Transfer,
    },
    Mention {
        key: String,
        revision: String,
        request: mention::Request,
    },
    ConsultTask {
        key: String,
        project: String,
        version: u64,
        provider: String,
    },
    Composer {
        key: String,
        query: crate::workspace_service::composer::Query,
    },
    Quota {
        key: String,
        project: String,
        task: Option<String>,
        provider: String,
    },
    Models {
        key: String,
        project: String,
        provider: String,
    },
    History {
        key: String,
        offset: usize,
    },
    Runtime {
        key: String,
        project: String,
        task: String,
        operation: runtime::Operation,
    },
    Rename {
        key: String,
        project: String,
        task: String,
        expected: u64,
        title: String,
    },
    Cancel {
        key: String,
        project: String,
        task: String,
        run: String,
    },
    Send {
        #[serde(default)]
        check: bool,
        key: String,
        turn: chat::Turn,
    },
    Conversation {
        before: Option<String>,
        key: String,
        project: String,
        task: String,
    },
    Catalog {
        key: String,
        #[serde(default)]
        offset: usize,
    },
    Reject {
        id: String,
    },
    Revoke {
        key: String,
    },
    Forget {
        key: String,
    },
    Read {
        key: String,
        project: String,
    },
}

pub(super) struct Lan {
    pub(super) project_gate: Arc<tokio::sync::RwLock<()>>,
    directory: PathBuf,
    control: std::sync::OnceLock<std::sync::Weak<super::ServiceControl>>,
    running: Mutex<Option<Runtime>>,
}
impl Lan {
    pub(super) fn attach(&self, control: &Arc<super::ServiceControl>) {
        let _ = self.control.set(Arc::downgrade(control));
    }
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            project_gate: Arc::default(),
            control: std::sync::OnceLock::new(),
            running: Mutex::new(None),
        }
    }
    pub async fn call(&self, core: &Arc<Core>, args: Value) -> std::result::Result<Value, String> {
        let call = serde_json::from_value(args).map_err(|_| "Invalid".to_owned())?;
        self.execute(core, call).await.map_err(|e| format!("{e:?}"))
    }
    async fn start(&self, core: &Arc<Core>, name: String) -> Result<Runtime> {
        let directory = self.directory.clone();
        let (identity, config) = tokio::task::spawn_blocking(move || Identity::load(&directory))
            .await
            .map_err(|_| Error::Identity)??;
        let shared = Arc::new(Shared {
            internet: wan::Internet::default(),
            pool: wire::Pool::default(),
            control: self.control.get().cloned().unwrap_or_default(),
            project_gate: self.project_gate.clone(),
            core: core.clone(),
            directory: self.directory.clone(),
            name,
            identity,
            state: Mutex::new(State {
                access: access::Access::default(),
                config,
                pair_error: None,
                pending: BTreeMap::new(),
            }),
        });
        Runtime::start(shared, Ipv4Addr::UNSPECIFIED).await
    }

    fn preferences(&self) -> Result<(String, bool)> {
        let saved = match std::fs::read(self.directory.join("peers.json")) {
            Ok(raw) => serde_json::from_slice::<Config>(&raw).map_err(|_| Error::Storage)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
            Err(_) => return Err(Error::Storage),
        };
        let name = label(&saved.name)
            .or_else(|| {
                label(
                    &super::remote::host_name()
                        .chars()
                        .take(48)
                        .collect::<String>(),
                )
            })
            .unwrap_or_else(|| "DogCodes".into());
        Ok((name, saved.disabled))
    }

    // Keep the LAN call future small even for UI handlers that issue several
    // requests. WebRTC negotiation holds large transport futures internally.
    fn execute<'a>(
        &'a self,
        core: &'a Arc<Core>,
        call: Call,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value>> + Send + 'a>> {
        Box::pin(self.execute_inner(core, call))
    }
    async fn execute_inner(&self, core: &Arc<Core>, call: Call) -> Result<Value> {
        let mut running = self.running.lock().await;
        match call {
            Call::Enable { name } => {
                if running.is_some() {
                    return Err(Error::Busy);
                }
                *running = Some(
                    self.start(core, label(&name).ok_or(Error::Invalid)?)
                        .await?,
                );
            }
            Call::Disable => {
                if let Some(runtime) = running.take() {
                    let mut state = runtime.shared.state.lock().await;
                    for peer in state.config.grants.keys().cloned().collect::<Vec<_>>() {
                        runtime.shared.close_owned(state.access.revoke(&peer, None));
                    }
                    state.access.local.clear();
                    state.config.disabled = true;
                    identity::save(&self.directory, &state.config)?;
                }
            }
            Call::Status | Call::Startup => {
                if running.is_none() {
                    let (name, disabled) = self.preferences()?;
                    if disabled || matches!(call, Call::Status) {
                        return Ok(json!({"enabled":false,"name":name}));
                    }
                    match self.start(core, name.clone()).await {
                        Ok(runtime) => *running = Some(runtime),
                        Err(e) => {
                            return Ok(
                                json!({"enabled":false,"name":name,"startupError":format!("{e:?}")}),
                            );
                        }
                    }
                }
                return running.as_ref().ok_or(Error::Disabled)?.status().await;
            }
            _ => {
                let runtime = running.as_ref().ok_or(Error::Disabled)?;
                let shared = runtime.shared.clone();
                match call {
                    Call::SetInternet {
                        key,
                        revision,
                        enabled,
                    } => {
                        drop(running);
                        shared.set_internet(key, revision, enabled).await?;
                    }
                    Call::Provide {
                        key,
                        project,
                        task,
                        device,
                        session,
                        action,
                    } => {
                        drop(running);
                        return shared
                            .provide(key, project, task, device, session, action)
                            .await;
                    }
                    Call::Pair { address } => {
                        drop(running);
                        let request = Request::Pair {
                            name: shared.name.clone(),
                        };
                        let (id, peer, reply) =
                            wire::exchange(&shared.identity, address, None, &request).await?;
                        let Reply::Pair { name } = reply else {
                            return Err(Error::Denied);
                        };
                        let mut guard = self.running.lock().await;
                        let runtime = guard
                            .as_mut()
                            .filter(|r| Arc::ptr_eq(&shared, &r.shared))
                            .ok_or(Error::Disabled)?;
                        shared
                            .pending(id.clone(), peer.clone(), name, Some(address))
                            .await?;
                        while runtime.approvals.try_join_next().is_some() {}
                        runtime
                            .approvals
                            .spawn(shared.await_approval(id, peer, address));
                    }
                    Call::Read { ref key, .. }
                    | Call::Catalog { ref key, .. }
                    | Call::Transfer { ref key, .. }
                    | Call::Mention { ref key, .. }
                    | Call::ConsultTask { ref key, .. }
                    | Call::Composer { ref key, .. }
                    | Call::Quota { ref key, .. }
                    | Call::Models { ref key, .. }
                    | Call::History { ref key, .. }
                    | Call::Runtime { ref key, .. }
                    | Call::Rename { ref key, .. }
                    | Call::Cancel { ref key, .. }
                    | Call::Send { ref key, .. }
                    | Call::Conversation { ref key, .. } => {
                        let key = key.clone();
                        let link = shared
                            .state
                            .lock()
                            .await
                            .config
                            .links
                            .get(&key)
                            .cloned()
                            .ok_or(Error::Denied)?;
                        let pin = decode_key(&key)?;
                        let mut routes = runtime
                            .discovery
                            .as_ref()
                            .map(|d| d.routes(&pin))
                            .unwrap_or_default();
                        routes.retain(|a| *a != link.address);
                        routes.truncate(2);
                        routes.push(link.address);
                        drop(running);
                        let request = match call {
                            Call::Conversation {
                                project,
                                task,
                                before,
                                ..
                            } => Request::Conversation {
                                before,
                                link: link.id.clone(),
                                project,
                                task,
                            },
                            Call::Transfer {
                                project,
                                version,
                                transfer,
                                ..
                            } => Request::Transfer {
                                link: link.id.clone(),
                                project,
                                version,
                                transfer,
                            },
                            Call::Mention {
                                revision, request, ..
                            } => {
                                if revision != link.id {
                                    return Err(Error::Denied);
                                }
                                Request::Mention {
                                    link: revision,
                                    request,
                                }
                            }
                            Call::ConsultTask {
                                project,
                                version,
                                provider,
                                ..
                            } => Request::ConsultTask {
                                link: link.id.clone(),
                                project,
                                version,
                                provider,
                            },
                            Call::Composer { query, .. } => Request::Composer {
                                link: link.id.clone(),
                                query,
                            },
                            Call::Quota {
                                project,
                                task,
                                provider,
                                ..
                            } => Request::Quota {
                                link: link.id.clone(),
                                project,
                                task,
                                provider,
                            },
                            Call::Models {
                                project, provider, ..
                            } => Request::Models {
                                link: link.id.clone(),
                                project,
                                provider,
                            },
                            Call::History { offset, .. } => Request::History {
                                link: link.id.clone(),
                                offset,
                            },
                            Call::Runtime {
                                project,
                                task,
                                operation,
                                ..
                            } => Request::Runtime {
                                link: link.id.clone(),
                                project,
                                task,
                                operation,
                            },
                            Call::Rename {
                                project,
                                task,
                                expected,
                                title,
                                ..
                            } => Request::Rename {
                                link: link.id.clone(),
                                project,
                                task,
                                expected,
                                title,
                            },
                            Call::Cancel {
                                project, task, run, ..
                            } => Request::Cancel {
                                link: link.id.clone(),
                                project,
                                task,
                                run,
                            },
                            Call::Send { turn, check, .. } => Request::Send {
                                check,
                                link: link.id.clone(),
                                turn,
                            },
                            Call::Catalog { offset, .. } => Request::Catalog {
                                link: link.id.clone(),
                                offset,
                            },
                            Call::Read { project, .. } => Request::Read {
                                link: link.id.clone(),
                                project,
                            },
                            _ => return Err(Error::Invalid),
                        };
                        let mutating = matches!(
                            request,
                            Request::Send { .. }
                                | Request::Mention {
                                    request: mention::Request {
                                        action: mention::Action::Start { .. }
                                            | mention::Action::AskBot { .. }
                                            | mention::Action::Cancel,
                                        ..
                                    },
                                    ..
                                }
                                | Request::ConsultTask { .. }
                                | Request::Transfer { .. }
                                | Request::Cancel { .. }
                                | Request::Rename { .. }
                                | Request::Runtime { .. }
                        );
                        if mutating {
                            // Prefer the last route authenticated by browsing this project.
                            routes.rotate_right(1);
                        }
                        let (reply, address) = shared
                            .pool
                            .call(&shared, &key, &link, &routes, &request, mutating)
                            .await?;
                        return match reply {
                            reply @ (Reply::Runtime(_)
                            | Reply::Conversation { .. }
                            | Reply::Transfer { .. }
                            | Reply::Composer(_)
                            | Reply::Quota(_)
                            | Reply::Models(_)
                            | Reply::History { .. }
                            | Reply::Renamed
                            | Reply::Cancelled
                            | Reply::Unconfirmed
                            | Reply::Mention { .. }
                            | Reply::BotStarted
                            | Reply::Sent { .. }
                            | Reply::Catalog { .. }
                            | Reply::Project { .. }) => {
                                let guard = self.running.lock().await;
                                if !guard
                                    .as_ref()
                                    .is_some_and(|r| Arc::ptr_eq(&shared, &r.shared))
                                {
                                    return Err(Error::Denied);
                                }
                                let mut state = shared.state.lock().await;
                                let current = state
                                    .config
                                    .links
                                    .get_mut(&key)
                                    .filter(|l| l.id == link.id)
                                    .ok_or(Error::Denied)?;
                                if let Some(address) = address {
                                    current.address = address;
                                }
                                Ok(json!(reply))
                            }
                            Reply::Conflict => Err(Error::Conflict),
                            Reply::AgentUnavailable => Err(Error::AgentUnavailable),
                            _ => Err(Error::Denied),
                        };
                    }
                    _ => shared.change(call).await?,
                }
            }
        }
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests;
