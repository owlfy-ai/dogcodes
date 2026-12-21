//! Internet is a per-grant extension of personal pairing. The renderer gets
//! only public status. The service cannot authorize a desktop RPC.
mod transport;
use super::{Config, Error, Reply, Request, Result, Shared, decode_key, identity, wire};
use crate::daemon::remote;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Mutex, watch},
    task::JoinSet,
    time::{sleep, timeout},
};
use tokio_tungstenite::tungstenite::Message;
pub(super) use transport::dial;

fn service() -> String {
    #[cfg(test)]
    if let Ok(raw) = std::env::var("DOGCODES_WAN_TEST_PORT")
        && let Ok(port) = raw.parse::<u16>()
    {
        return format!("http://127.0.0.1:{port}");
    }
    "https://global.dog.codes".into()
}
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Route {
    host: String,
    token: String,
}
impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Route([redacted])")
    }
}

#[derive(Default)]
pub(super) struct Internet {
    gate: Mutex<()>,
    changed: watch::Sender<()>,
    listening: AtomicBool,
}
impl Internet {
    pub fn listening(&self) -> bool {
        self.listening.load(Ordering::Acquire)
    }
    pub fn changed(&self, old: &Config, new: &Config) {
        for (key, g) in &old.grants {
            if let Some(id) = &g.internet
                && new.grants.get(key).and_then(|g| g.internet.as_ref()) != Some(id)
            {
                retire(old.internet_host.clone(), id.clone());
            }
        }
        for (key, l) in &old.links {
            if let Some(id) = &l.internet
                && new.links.get(key).and_then(|l| l.internet.as_ref()) != Some(id)
            {
                forget(format!("out-{}-{id}", l.id));
            }
        }
        self.changed.send_replace(());
    }
}
#[cfg(not(test))]
use system_vault as vault;
/// `None` reads the entry, `Some(None)` deletes it.
#[allow(clippy::option_option)]
async fn system_vault(id: String, update: Option<Option<Route>>) -> Result<Option<Route>> {
    tokio::task::spawn_blocking(move || {
        let entry =
            keyring::Entry::new("ai.owlfy.dogcodes.wan", &id).map_err(|_| Error::Identity)?;
        match update {
            Some(Some(value)) => {
                let data = zeroize::Zeroizing::new(
                    serde_json::to_vec(&value).map_err(|_| Error::Identity)?,
                );
                entry.set_secret(&data).map_err(|_| Error::Identity)?;
                Ok(None)
            }
            Some(None) => {
                entry.delete_credential().map_err(|_| Error::Identity)?;
                Ok(None)
            }
            None => {
                let data =
                    zeroize::Zeroizing::new(entry.get_secret().map_err(|_| Error::Identity)?);
                serde_json::from_slice(&data)
                    .map(Some)
                    .map_err(|_| Error::Identity)
            }
        }
    })
    .await
    .map_err(|_| Error::Identity)?
}
#[cfg(test)]
async fn vault(id: String, update: Option<Option<Route>>) -> Result<Option<Route>> {
    use std::{collections::BTreeMap, sync::LazyLock};
    static STORE: LazyLock<Mutex<BTreeMap<String, Route>>> = LazyLock::new(Default::default);
    let mut store = STORE.lock().await;
    Ok(match update {
        Some(Some(v)) => store.insert(id, v),
        Some(None) => store.remove(&id),
        None => store.get(&id).cloned(),
    })
}
async fn load(id: String) -> Result<Route> {
    vault(id, None).await?.ok_or(Error::Identity)
}
fn forget(id: String) {
    tokio::spawn(async move {
        let _ = vault(id, Some(None)).await;
    });
}
fn retire(host: Option<String>, device: String) {
    forget(format!("in-{device}"));
    tokio::spawn(async move {
        if let Some(host) = host
            && let Ok(route) = load(format!("host-{host}")).await
        {
            let _ = route
                .request(Method::DELETE, &format!("devices/{device}"))
                .await;
        }
    });
}
impl Route {
    async fn request(&self, method: Method, path: &str) -> Result<Value> {
        let service = service();
        let response = remote::http_client(&service)
            .map_err(|_| Error::Network)?
            .request(method, format!("{service}/v1/hosts/{}/{path}", self.host))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| Error::Network)?;
        if matches!(response.status().as_u16(), 401 | 403) {
            return Err(Error::Denied);
        }
        #[cfg(test)]
        if !response.status().is_success() {
            eprintln!("WAN service request status {}", response.status().as_u16())
        }
        remote::decode_http(response)
            .await
            .map_err(|_| Error::Network)
    }
    async fn register(existing: Option<String>) -> Result<Self> {
        if let Some(id) = existing {
            return load(format!("host-{id}")).await;
        }
        let (host, token) = remote::register_route(&service())
            .await
            .map_err(|_| Error::Network)?;
        let route = Self { host, token };
        vault(format!("host-{}", route.host), Some(Some(route.clone()))).await?;
        Ok(route)
    }
}
impl Shared {
    pub(super) async fn set_internet(
        &self,
        key: String,
        revision: String,
        enabled: bool,
    ) -> Result<()> {
        let _gate = self.internet.gate.lock().await;
        let valid = |config: &Config| {
            !config.disabled && config.grants.get(&key).is_some_and(|g| g.id == revision)
        };
        let host = {
            let state = self.state.lock().await;
            if !valid(&state.config) {
                return Err(Error::Denied);
            }
            if state.config.grants[&key].internet.is_some() == enabled {
                return Ok(());
            }
            state.config.internet_host.clone()
        };
        let registration = if enabled {
            let route = Route::register(host).await?;
            let device = format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            );
            let response = route
                .request(Method::POST, &format!("devices/{device}"))
                .await?;
            let token = field(&response, "routeToken")?;
            let host = route.host;
            if let Err(e) = vault(
                format!("in-{device}"),
                Some(Some(Route {
                    host: host.clone(),
                    token,
                })),
            )
            .await
            {
                retire(Some(host), device);
                return Err(e);
            }
            Some((host, device))
        } else {
            None
        };
        let mut state = self.state.lock().await;
        let mut next = state.config.clone();
        let result = (|| {
            if !valid(&next) {
                return Err(Error::Denied);
            }
            let g = next.grants.get_mut(&key).ok_or(Error::Denied)?;
            g.synced = false;
            g.internet = registration.as_ref().map(|(host, id)| {
                next.internet_host = Some(host.clone());
                id.clone()
            });
            identity::save(&self.directory, &next)
        })();
        if let Err(e) = result {
            if let Some((host, id)) = registration {
                retire(Some(host), id);
            }
            return Err(e);
        }
        self.internet.changed(&state.config, &next);
        state.config = next;
        Ok(())
    }
    pub(super) async fn provision(
        &self,
        peer: &str,
        link: &str,
        generation: &str,
        ack: bool,
    ) -> Result<Reply> {
        let mut state = self.state.lock().await;
        let mut next = state.config.clone();
        let grant = next
            .grants
            .get_mut(peer)
            .filter(|g| g.id == link && g.internet.as_deref() == Some(generation))
            .ok_or(Error::Denied)?;
        if ack {
            if !grant.synced {
                grant.synced = true;
                identity::save(&self.directory, &next)?;
                state.config = next;
            }
            return Ok(Reply::Internet(None));
        }
        drop(state);
        Ok(Reply::Internet(Some(
            load(format!("in-{generation}")).await?,
        )))
    }
    pub(super) async fn sync_route(
        &self,
        key: &str,
        link: &super::Link,
        advertised: Option<String>,
        pipe: wire::Pipe,
    ) -> Result<()> {
        let _gate = self.internet.gate.lock().await;
        if let Some(id) = &advertised {
            decode_key(id)?;
            let account = format!("out-{}-{id}", link.id);
            if link.internet.as_ref() != Some(id) || load(account.clone()).await.is_err() {
                let Reply::Internet(Some(route)) = wire::submit(
                    pipe.clone(),
                    &Request::Internet {
                        link: link.id.clone(),
                        generation: id.clone(),
                        ack: false,
                    },
                )
                .await?
                else {
                    return Err(Error::Denied);
                };
                if uuid::Uuid::parse_str(&route.host).is_err() || route.token.len() > 512 {
                    return Err(Error::Invalid);
                }
                vault(account, Some(Some(route))).await?;
            }
        }
        let mut state = self.state.lock().await;
        let mut next = state.config.clone();
        let current = next
            .links
            .get_mut(key)
            .filter(|l| l.id == link.id && l.internet == link.internet)
            .ok_or(Error::Denied)?;
        if next.disabled {
            return Err(Error::Disabled);
        }
        if current.internet != advertised {
            current.internet.clone_from(&advertised);
            identity::save(&self.directory, &next)?;
            self.internet.changed(&state.config, &next);
            state.config = next;
        }
        drop(state);
        if let Some(generation) = advertised {
            wire::submit(
                pipe,
                &Request::Internet {
                    link: link.id.clone(),
                    generation,
                    ack: true,
                },
            )
            .await?;
        }
        Ok(())
    }
}
fn field(value: &Value, name: &str) -> Result<String> {
    value[name]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .map(str::to_owned)
        .ok_or(Error::Network)
}
fn active(config: &Config) -> Option<&str> {
    if config.disabled || !config.grants.values().any(|g| g.internet.is_some()) {
        return None;
    }
    config.internet_host.as_deref()
}
pub(super) async fn supervise(shared: Arc<Shared>) {
    let mut events = shared.internet.changed.subscribe();
    let mut sessions = JoinSet::new();
    let mut delay = 1;
    loop {
        events.borrow_and_update();
        let host = active(&shared.state.lock().await.config).map(str::to_owned);
        let Some(id) = host else {
            sessions.abort_all();
            if events.changed().await.is_err() {
                return;
            }
            continue;
        };
        let start = std::time::Instant::now();
        let _ = listen(&shared, &id, &mut sessions, &mut events).await;
        shared.internet.listening.store(false, Ordering::Release);
        if start.elapsed() > Duration::from_secs(30) {
            delay = 1;
        }
        tokio::select! {_=events.changed()=>delay=1,()=sleep(Duration::from_secs(delay))=>delay=(delay*2).min(30)}
    }
}
async fn listen(
    shared: &Arc<Shared>,
    host: &str,
    jobs: &mut JoinSet<()>,
    events: &mut watch::Receiver<()>,
) -> Result<()> {
    let route = load(format!("host-{host}")).await?;
    let mut ws = remote::socket(
        &service(),
        &format!("/v1/hosts/{host}/listen"),
        &route.token,
    )
    .await
    .map_err(|_| Error::Network)?;
    shared.internet.listening.store(true, Ordering::Release);
    let mut probe = tokio::time::interval(Duration::from_secs(5));
    let mut seen = tokio::time::Instant::now();
    let mut clock = (std::time::SystemTime::now(), std::time::Instant::now());
    loop {
        let message = tokio::select! {
            _=jobs.join_next(),if !jobs.is_empty()=>continue,
            _=events.changed()=>{
                if active(&shared.state.lock().await.config)!=Some(host){return Ok(())}
                continue
            }
            _=probe.tick()=>{
                if remote::listener_stale(seen.elapsed(),clock.0.elapsed().unwrap_or_default(),clock.1.elapsed()){return Err(Error::Network)}
                clock=(std::time::SystemTime::now(),std::time::Instant::now());
                continue
            }
            msg=ws.next()=>msg.ok_or(Error::Network)?.map_err(|_|Error::Network)?
        };
        seen = tokio::time::Instant::now();
        match message {
            Message::Ping(v) => ws
                .send(Message::Pong(v))
                .await
                .map_err(|_| Error::Network)?,
            Message::Close(_) => return Ok(()),
            Message::Text(text) if jobs.len() < 24 => {
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let (Ok(device), Ok(ticket), Ok(session)) = (
                    field(&v, "deviceId"),
                    field(&v, "hostTicket"),
                    field(&v, "sessionId"),
                ) else {
                    continue;
                };
                let peer = shared
                    .state
                    .lock()
                    .await
                    .config
                    .grants
                    .iter()
                    .find(|(_, g)| g.internet.as_ref() == Some(&device))
                    .map(|(k, _)| k.clone());
                let Some(peer) = peer else { continue };
                let shared = shared.clone();
                let route = route.clone();
                jobs.spawn(async move{
                    let mut changed=shared.internet.changed.subscribe();
                    let revoked=async{
                        loop{
                            if !shared.authorized(&peer,&device).await{return}
                            if changed.changed().await.is_err(){return}
                        }
                    };
                    tokio::select!{biased;()=revoked=>{},_=transport::accept(shared.clone(),&peer,&device,&session,&ticket,&route)=>{}}
                });
            }
            _ => {}
        }
    }
}
impl Shared {
    pub(super) async fn authorized(&self, peer: &str, device: &str) -> bool {
        let state = self.state.lock().await;
        !state.config.disabled
            && state
                .config
                .grants
                .get(peer)
                .is_some_and(|g| g.internet.as_deref() == Some(device))
    }
}
