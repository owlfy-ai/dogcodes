//! Desktop-to-desktop LAN sharing. No listener until explicitly enabled.
//! Trust and project grants are directional. Pending confirmations live in memory only.
mod catalog;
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
    project: Project,
    messages: bool,
    id: String,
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
    pending: BTreeMap<String, Pending>,
}
struct Shared {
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

    async fn read(&self, peer: &str, link: &str, task: Option<String>) -> Result<Reply> {
        let grant = self
            .state
            .lock()
            .await
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == link)
            .cloned()
            .ok_or(Error::Denied)?;
        let response = catalog::read(&self.core, &grant, task).await?;
        if self.state.lock().await.config.grants.get(peer) != Some(&grant) {
            return Err(Error::Denied);
        }
        Ok(response)
    }

    async fn change(&self, call: Call) -> Result<()> {
        let selection = if let Call::Approve {
            project: Some(ref project),
            ..
        } = call
        {
            let snapshot = catalog::snapshot(&self.core).await?;
            Some(
                catalog::projects(&snapshot)
                    .find(|p| p == project)
                    .ok_or(Error::Denied)?,
            )
        } else {
            None
        };
        let mut state = self.state.lock().await;
        let mut config = state.config.clone();
        let mut confirmed = None;
        match call {
            Call::Approve { id, messages, .. } => {
                let p = state
                    .pending
                    .get(&id)
                    .filter(|p| p.expires > Instant::now())
                    .ok_or(Error::Expired)?;
                match (p.address, selection) {
                    (Some(address), None) if !messages => {
                        config.links.insert(
                            p.peer.clone(),
                            Link {
                                name: p.name.clone(),
                                address,
                                id: id.clone(),
                            },
                        );
                    }
                    (None, Some(project)) => {
                        config.grants.insert(
                            p.peer.clone(),
                            Grant {
                                name: p.name.clone(),
                                project,
                                messages,
                                id: id.clone(),
                            },
                        );
                    }
                    _ => return Err(Error::Invalid),
                }
                confirmed = Some(id);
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
        if preferred != port {
            let mut state = shared.state.lock().await;
            state.config.port = port;
            identity::save(&shared.directory, &state.config)?;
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
                    "id": id, "name": p.name, "inbound": p.address.is_none(),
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
                json!({"key": key, "name": link.name, "nearby": visible})
            })
            .collect::<Vec<_>>();
        let grants = state.config.grants.iter().map(|(key, g)| {
            json!({"key": key, "name": g.name, "project": g.project.name, "messages": g.messages})
        }).collect::<Vec<_>>();
        let needs_projects = state.pending.values().any(|p| p.address.is_none());
        drop(state);
        let projects = if needs_projects {
            catalog::projects(&catalog::snapshot(&self.shared.core).await?).collect::<Vec<_>>()
        } else {
            vec![]
        };
        Ok(json!({
            "enabled": true, "name": self.shared.name, "addresses": addresses,
            "discovery": self.discovery.is_some(), "nearby": nearby, "pending": pending,
            "links": links, "grants": grants, "projects": projects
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
        project: Option<Project>,
        #[serde(default)]
        messages: bool,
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
        task: Option<String>,
    },
}

pub(super) struct Lan {
    directory: PathBuf,
    running: Mutex<Option<Runtime>>,
}
impl Lan {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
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
                    core: core.clone(),
                    directory: self.directory.clone(),
                    name,
                    identity,
                    state: Mutex::new(State {
                        config,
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
                    None => Ok(json!({"enabled":false})),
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
                        shared.pending(id, peer, name, Some(address)).await?;
                    }
                    Call::Read { key, task } => {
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
                        let request = Request::Read {
                            link: link.id.clone(),
                            task,
                        };
                        let mut error = Error::Network;
                        for address in routes {
                            match wire::exchange(&shared.identity, address, Some(&key), &request)
                                .await
                            {
                                Ok((
                                    _,
                                    _,
                                    reply @ (Reply::Project { .. } | Reply::Messages(_)),
                                )) => {
                                    let guard = self.running.lock().await;
                                    if !guard
                                        .as_ref()
                                        .is_some_and(|r| Arc::ptr_eq(&shared, &r.shared))
                                        || shared
                                            .state
                                            .lock()
                                            .await
                                            .config
                                            .links
                                            .get(&key)
                                            .is_none_or(|l| l.id != link.id)
                                    {
                                        return Err(Error::Denied);
                                    }
                                    return Ok(json!(reply));
                                }
                                Ok(_) => return Err(Error::Denied),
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
