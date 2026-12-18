//! Desktop-to-desktop LAN sharing. No listener until explicitly enabled.
//! Trust and project grants are directional. Pending confirmations live in memory only.
mod catalog;
mod chat;
mod discovery;
mod identity;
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
    time::timeout,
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
    name: String,
    #[serde(default)]
    port: u16,
    links: BTreeMap<String, Link>,
    grants: BTreeMap<String, Grant>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Link {
    name: String,
    address: SocketAddrV4,
    id: String,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
struct Grant {
    name: String,
    #[serde(rename = "project")]
    scope: Scope,
    #[serde(default)]
    chat: bool,
    #[serde(default)]
    owned: BTreeMap<String, chat::Owned>,
    messages: bool,
    id: String,
}
// Keep old single-project grants narrow until the owner explicitly upgrades.
// The previous on-disk representation was a bare Project object.
#[derive(Clone, Deserialize, Serialize, PartialEq)]
enum Scope {
    #[serde(rename = "all")]
    All,
    #[serde(untagged)]
    Single(Project),
}
struct Pending {
    name: String,
    peer: String,
    // Only outbound invitations have a return route.
    address: Option<SocketAddrV4>,
    expires: Instant,
}
struct State {
    config: Config,
    pair_error: Option<Error>,
    chat_requests: BTreeMap<String, Instant>,
    pending: BTreeMap<String, Pending>,
}
struct Shared {
    project_gate: Arc<Mutex<()>>,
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

    async fn ask(&self, peer: &str, link: &str) -> Reply {
        let mut state = self.state.lock().await;
        if !state
            .config
            .grants
            .get(peer)
            .is_some_and(|g| g.id == link && !g.chat)
        {
            return Reply::Denied;
        }
        state
            .chat_requests
            .insert(peer.into(), Instant::now() + Duration::from_mins(2));
        Reply::Requested
    }

    async fn read(&self, peer: &str, request: Request) -> Result<Reply> {
        let (Request::Catalog { link, .. }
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
        let asking = state
            .chat_requests
            .get(peer)
            .is_some_and(|until| *until > Instant::now());
        drop(state);
        let response = match request {
            Request::Catalog { offset, .. } => {
                catalog::list(&self.core, &grant, &self.name, offset).await?
            }
            Request::Read { project, task, .. } => {
                catalog::read(&self.core, &grant, &project, task, asking).await?
            }
            Request::Conversation { project, task, .. } => {
                chat::conversation(&self.core, &grant, &project, &task).await?
            }
            _ => return Err(Error::Denied),
        };
        // A simultaneous new task appends to owned without changing permissions.
        if self
            .state
            .lock()
            .await
            .config
            .grants
            .get(peer)
            .is_none_or(|current| {
                current.id != grant.id
                    || current.scope != grant.scope
                    || current.chat != grant.chat
                    || current.messages != grant.messages
            })
        {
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
                        name: pending.name.clone(),
                        address,
                        id: id.clone(),
                    },
                );
                if identity::save(&self.directory, &config).is_err() {
                    state.pair_error = Some(Error::Storage);
                } else {
                    state.config = config;
                }
            } else {
                state.pair_error = Some(Error::Rejected);
            }
            state.pending.remove(&id);
            return;
        }
    }

    async fn change(&self, call: Call) -> Result<()> {
        let mut state = self.state.lock().await;
        let mut config = state.config.clone();
        let mut confirmed = None;
        match call {
            Call::Approve { id } => {
                let p = state
                    .pending
                    .get(&id)
                    .filter(|p| p.expires > Instant::now())
                    .ok_or(Error::Expired)?;
                if p.address.is_some() {
                    return Err(Error::Invalid);
                }
                config.grants.insert(
                    p.peer.clone(),
                    Grant {
                        name: p.name.clone(),
                        scope: Scope::All,
                        chat: false,
                        owned: BTreeMap::new(),
                        messages: false,
                        id: id.clone(),
                    },
                );
                let peer = p.peer.clone();
                state.chat_requests.remove(&peer);
                confirmed = Some(id);
            }
            Call::ShareAll { key } => {
                let grant = config.grants.get_mut(&key).ok_or(Error::Denied)?;
                grant.scope = Scope::All;
                // Never extend a previous message permission to more projects.
                grant.messages = false;
                grant.chat = false;
            }
            Call::ChatAccess {
                key,
                revision,
                enabled,
            } => {
                let g = config
                    .grants
                    .get_mut(&key)
                    .filter(|g| g.id == revision)
                    .ok_or(Error::Denied)?;
                g.chat = enabled;
                state.chat_requests.remove(&key);
            }
            Call::Messages { key, enabled } => {
                config.grants.get_mut(&key).ok_or(Error::Denied)?.messages = enabled;
            }
            Call::Reject { id } => {
                state.pending.remove(&id);
                return Ok(());
            }
            Call::Revoke { key } => {
                config.grants.remove(&key);
                state.chat_requests.remove(&key);
            }
            Call::Forget { key } => {
                config.links.remove(&key);
            }
            _ => return Err(Error::Invalid),
        }
        identity::save(&self.directory, &config)?;
        state.config = config;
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
            if preferred != port || state.config.name != shared.name {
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
                    accepted=socket.accept(), if jobs.len()<12=>{
                        let Ok((stream,SocketAddr::V4(addr)))=accepted else{
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue
                        };
                        if discovery::local(addr) && matches!(stream.local_addr(),Ok(SocketAddr::V4(dest)) if discovery::local(dest)) {
                            jobs.spawn(timeout(Duration::from_secs(7),wire::serve(host.clone(),stream)));
                        }
                    }
                }
            }
        });
        Ok(Self {
            shared,
            listener,
            approvals: JoinSet::new(),
            discovery,
            port,
        })
    }

    async fn status(&self) -> Result<Value> {
        let nearby = self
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
        let links = state
            .config
            .links
            .iter()
            .map(|(key, link)| {
                let visible = decode_key(key).is_ok_and(|k| nearby.iter().any(|n| n.matches(&k)));
                json!({"key": key, "name": link.name, "nearby": visible, "revision":link.id})
            })
            .collect::<Vec<_>>();
        state.chat_requests.retain(|_, until| *until > now);
        let grants = state
            .config
            .grants
            .iter()
            .map(|(key, g)| {
                let project = match &g.scope {
                    Scope::All => None,
                    Scope::Single(p) => Some(&p.name),
                };
                json!({"key": key, "name": g.name, "project": project, "messages": g.messages, "chat":g.chat, "revision":g.id, "asking":state.chat_requests.contains_key(key)})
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
    Status,
    Enable {
        name: String,
    },
    Disable,
    Pair {
        address: SocketAddrV4,
    },
    Approve {
        id: String,
    },
    ChatAccess {
        key: String,
        revision: String,
        enabled: bool,
    },
    Ask {
        key: String,
    },
    Send {
        key: String,
        turn: chat::Turn,
    },
    Conversation {
        key: String,
        project: String,
        task: String,
    },
    ShareAll {
        key: String,
    },
    Messages {
        key: String,
        enabled: bool,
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
        task: Option<String>,
    },
}

pub(super) struct Lan {
    pub(super) project_gate: Arc<Mutex<()>>,
    directory: PathBuf,
    running: Mutex<Option<Runtime>>,
}
impl Lan {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            project_gate: Arc::default(),
            running: Mutex::new(None),
        }
    }
    pub async fn call(&self, core: &Arc<Core>, args: Value) -> std::result::Result<Value, String> {
        let call = serde_json::from_value(args).map_err(|_| "Invalid".to_owned())?;
        self.execute(core, call).await.map_err(|e| format!("{e:?}"))
    }
    async fn execute(&self, core: &Arc<Core>, call: Call) -> Result<Value> {
        let mut running = self.running.lock().await;
        match call {
            Call::Enable { name } => {
                if running.is_some() {
                    return Err(Error::Busy);
                }
                let name = label(&name).ok_or(Error::Invalid)?;
                let directory = self.directory.clone();
                let (identity, config) =
                    tokio::task::spawn_blocking(move || Identity::load(&directory))
                        .await
                        .map_err(|_| Error::Identity)??;
                let shared = Arc::new(Shared {
                    project_gate: self.project_gate.clone(),
                    core: core.clone(),
                    directory: self.directory.clone(),
                    name,
                    identity,
                    state: Mutex::new(State {
                        config,
                        pair_error: None,
                        chat_requests: BTreeMap::new(),
                        pending: BTreeMap::new(),
                    }),
                });
                *running = Some(Runtime::start(shared, Ipv4Addr::UNSPECIFIED).await?);
            }
            Call::Disable => {
                *running = None;
            }
            Call::Status => {
                return match running.as_ref() {
                    None => {
                        // Suggest a name before enabling. Never open the keychain here.
                        let saved = std::fs::read(self.directory.join("peers.json"))
                            .ok()
                            .and_then(|raw| serde_json::from_slice::<Config>(&raw).ok())
                            .and_then(|config| label(&config.name));
                        let name = saved.unwrap_or_else(|| {
                            super::remote::host_name().chars().take(48).collect()
                        });
                        Ok(json!({"enabled":false,"name":name}))
                    }
                    Some(runtime) => runtime.status().await,
                };
            }
            _ => {
                let runtime = running.as_ref().ok_or(Error::Disabled)?;
                let shared = runtime.shared.clone();
                match call {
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
                    | Call::Send { ref key, .. }
                    | Call::Conversation { ref key, .. }
                    | Call::Ask { ref key } => {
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
                            Call::Ask { .. } => Request::Ask {
                                link: link.id.clone(),
                            },
                            Call::Conversation { project, task, .. } => Request::Conversation {
                                link: link.id.clone(),
                                project,
                                task,
                            },
                            Call::Send { turn, .. } => Request::Send {
                                link: link.id.clone(),
                                turn,
                            },
                            Call::Catalog { offset, .. } => Request::Catalog {
                                link: link.id.clone(),
                                offset,
                            },
                            Call::Read { project, task, .. } => Request::Read {
                                link: link.id.clone(),
                                project,
                                task,
                            },
                            _ => return Err(Error::Invalid),
                        };
                        if matches!(request, Request::Send { .. }) {
                            // Prefer the last route authenticated by browsing this project.
                            routes.rotate_right(1);
                        }
                        let mut error = Error::Network;
                        for address in routes {
                            match wire::exchange(&shared.identity, address, Some(&key), &request)
                                .await
                            {
                                Ok((
                                    _,
                                    _,
                                    reply @ (Reply::Requested
                                    | Reply::Conversation { .. }
                                    | Reply::Sent { .. }
                                    | Reply::Catalog { .. }
                                    | Reply::Project { .. }
                                    | Reply::Messages(_)),
                                )) => {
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
                                    current.address = address;
                                    return Ok(json!(reply));
                                }
                                Ok((_, _, Reply::Conflict)) => return Err(Error::Conflict),
                                Ok((_, _, Reply::AgentUnavailable)) => {
                                    return Err(Error::AgentUnavailable);
                                }
                                Ok(_) => return Err(Error::Denied),
                                // Only an explicit retry carrying the same operation id can resubmit.
                                Err(e) if matches!(request, Request::Send { .. }) => return Err(e),
                                Err(e) => error = e,
                            }
                        }
                        return Err(error);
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
