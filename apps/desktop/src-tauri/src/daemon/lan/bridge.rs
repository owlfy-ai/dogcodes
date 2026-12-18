//! One explicitly borrowed device per authenticated channel. Only the fixed
//! browser/phone MCP protocol crosses the wire. Endpoint secrets stay local.
use super::{Error, Link, Result, Shared, access::Device, catalog, chat, wire};
use agent_core::device_provider::DeviceProvider;
use driver_api::AppMcp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::watch,
    time::timeout,
};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    pub link: String,
    pub project: String,
    pub task: String,
    pub device: Device,
}
pub(super) struct Local {
    pub key: String,
    scope: Scope,
    session: String,
    provider: Arc<DeviceProvider>,
    preview: Arc<super::preview::Preview>,
    heartbeat: watch::Sender<()>,
}
pub(super) struct Route {
    pub descriptor: AppMcp,
    pub turns: Arc<watch::Sender<()>>,
    pub ports: std::collections::BTreeSet<u16>,
    pub active: Arc<()>,
}

const DEADLINE: Duration = Duration::from_mins(1);

async fn read_line(socket: &mut TcpStream, max: usize) -> Result<Vec<u8>> {
    let mut line = vec![];
    BufReader::new(socket.take((max + 1) as u64))
        .read_until(b'\n', &mut line)
        .await?;
    if line.len() > max || line.pop() != Some(b'\n') || line.is_empty() {
        return Err(Error::Invalid);
    }
    Ok(line)
}

async fn perform(
    preview: &super::preview::Preview,
    provider: &DeviceProvider,
    bytes: &[u8],
) -> Result<Vec<u8>> {
    let mut v: Value = serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
    if !matches!(
        v["request"]["method"].as_str(),
        Some("initialize" | "ping" | "tools/list" | "tools/call")
    ) && v["cancel"] != true
    {
        return Err(Error::Denied);
    }
    if v["request"]["params"]["name"] == "browser_navigate"
        && preview
            .map(&mut v["request"]["params"]["arguments"]["url"])
            .await
            .is_err()
    {
        return Ok(br#"{"error":"Preview unavailable or denied"}"#.to_vec());
    }
    if v["request"]["params"]["name"] == "browser_upload" {
        return Ok(br#"{"error":"Local uploads unavailable"}"#.to_vec());
    }
    let mut local = TcpStream::connect(&provider.descriptor.args[1]).await?;
    v["token"] = json!(provider.descriptor.args[2]);
    local.write_all(format!("{v}\n").as_bytes()).await?;
    read_line(&mut local, wire::MAX_REPLY).await
}

impl Shared {
    pub(super) async fn provide(
        self: &Arc<Self>,
        key: String,
        project: String,
        task: String,
        device: Device,
        session: String,
        mut action: Value,
    ) -> Result<Value> {
        if !matches!(device, Device::Phone | Device::Browser)
            || uuid::Uuid::parse_str(&session).is_err()
        {
            return Err(Error::Invalid);
        }
        let mut state = self.state.lock().await;
        let link: Link = state.config.links.get(&key).cloned().ok_or(Error::Denied)?;
        let scope = Scope {
            link: link.id.clone(),
            project,
            task,
            device,
        };
        let same = |l: &Local| l.key == key && l.scope == scope && l.session == session;
        if action == "stop" {
            state.access.local.retain(|l| !same(l));
            return Ok(Value::Null);
        }
        if action != "start" {
            let l = state
                .access
                .local
                .iter()
                .find(|l| same(l))
                .ok_or(Error::Denied)?;
            if action == "heartbeat" {
                l.heartbeat.send(()).map_err(|_| Error::Disabled)?;
                return Ok(Value::Null);
            }
            let (p, preview) = (l.provider.clone(), l.preview.clone());
            drop(state);
            if device == Device::Browser && action["type"] == "navigate" {
                preview.map(&mut action["url"]).await?;
            }
            return self
                .core
                .device_action(&p, action)
                .await
                .map_err(|_| Error::Invalid);
        }
        if state.access.local.iter().any(|l| l.scope.device == device) {
            return Err(Error::Busy);
        }
        drop(state);
        let provider = Arc::new(
            self.core
                .device_provider(device == Device::Browser)
                .await
                .map_err(|_| Error::Invalid)?,
        );
        let connection =
            wire::open_channel(self, &key, &link, &wire::Request::Provide(scope.clone())).await;
        let mut state = self.state.lock().await;
        if connection.is_err()
            || state.config.disabled
            || state.config.links.get(&key).is_none_or(|l| l.id != link.id)
            || state.access.local.iter().any(|l| l.scope.device == device)
        {
            drop(state);
            self.core.close_provider(&provider).await;
            return Err(Error::Denied);
        }
        let (mut stream, cipher) = connection?;
        let (tx, mut stopped) = watch::channel(());
        let preview = Arc::new(super::preview::Preview {
            host: Arc::downgrade(self),
            key: key.clone(),
            link,
            scope: scope.clone(),
            ports: tokio::sync::Mutex::default(),
        });
        state.access.local.push(Local {
            preview: preview.clone(),
            key,
            scope,
            session: session.clone(),
            provider: provider.clone(),
            heartbeat: tx,
        });
        let weak = Arc::downgrade(self);
        let core = self.core.clone();
        tokio::spawn(async move {
            let service = async {
                loop {
                    let (id, data) = timeout(
                        Duration::from_secs(25),
                        wire::read_packet(&mut stream, &cipher, 65536),
                    )
                    .await
                    .map_err(|_| Error::Network)??;
                    let response = if id == 0 {
                        vec![0]
                    } else {
                        timeout(DEADLINE, perform(&preview, &provider, &data))
                            .await
                            .map_err(|_| Error::Network)??
                    };
                    wire::write_packet(&mut stream, &cipher, id, &response).await?;
                }
                #[allow(unreachable_code)]
                Ok::<(), Error>(())
            };
            // A desktop may crash without delivering the panel cleanup.
            let expired = async {
                while matches!(
                    timeout(Duration::from_secs(45), stopped.changed()).await,
                    Ok(Ok(()))
                ) {}
            };
            tokio::select! { ()=expired=>{}, _=service=>{} }
            if let Some(shared) = weak.upgrade() {
                shared
                    .state
                    .lock()
                    .await
                    .access
                    .local
                    .retain(|l| l.session != session);
            }
            core.close_provider(&provider).await;
        });
        Ok(json!(true))
    }

    pub(super) async fn receive_provider(
        &self,
        peer: &str,
        scope: Scope,
        mut stream: TcpStream,
        cipher: wire::Cipher,
    ) -> Result<()> {
        let browser = match scope.device {
            Device::Browser => true,
            Device::Phone => false,
            _ => return Err(Error::Denied),
        };
        let snapshot = catalog::snapshot(&self.core).await?;
        let project = catalog::projects(&snapshot)
            .find(|p| p.id == scope.project)
            .ok_or(Error::Denied)?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let directory = tempfile::tempdir()?;
        let token = uuid::Uuid::new_v4().to_string();
        let descriptor = AppMcp {
            name: if browser {
                "dogcodes_browser"
            } else {
                "dogcodes_phone"
            }
            .into(),
            args: vec![
                if browser {
                    "--browser-mcp"
                } else {
                    "--phone-mcp"
                }
                .into(),
                listener.local_addr()?.to_string(),
                token.clone(),
            ],
            directory: directory.path().to_string_lossy().into_owned(),
            command: std::env::current_exe()?.to_string_lossy().into_owned(),
        };
        let active = Arc::new(());
        let turns = Arc::new(watch::channel(()).0);
        let mut state = self.state.lock().await;
        let grant = state
            .config
            .grants
            .get(peer)
            .filter(|g| g.id == scope.link)
            .ok_or(Error::Denied)?;
        chat::checked_task(&snapshot, grant, &scope.project, &scope.task)?;
        let mut stop = state.access.borrow_device(
            peer,
            &scope,
            project,
            Route {
                descriptor,
                ports: std::collections::BTreeSet::default(),
                turns: turns.clone(),
                active: active.clone(),
            },
        );
        drop(state);
        let serve = async {
            wire::write_packet(&mut stream, &cipher, 0, b"ok").await?;
            loop {
                let mut socket = tokio::select! {
                    accept=listener.accept()=>Some(accept?.0),
                    ()=tokio::time::sleep(Duration::from_secs(8))=>None,
                    _=stream.read_u8()=>return Err(Error::Network),
                };
                let (id, data) = if let Some(s) = socket.as_mut() {
                    let Ok(Ok(line)) = timeout(Duration::from_secs(2), read_line(s, 65536)).await
                    else {
                        continue;
                    };
                    let Ok(mut v) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    if v["token"] != token || turns.receiver_count() == 0 {
                        continue;
                    }
                    v["token"] = Value::Null;
                    (1, v.to_string().into_bytes())
                } else {
                    (0, vec![0])
                };
                wire::write_packet(&mut stream, &cipher, id, &data).await?;
                let (reply, mut answer) = timeout(
                    DEADLINE,
                    wire::read_packet(&mut stream, &cipher, wire::MAX_REPLY),
                )
                .await
                .map_err(|_| Error::Network)??;
                if reply != id {
                    return Err(Error::Invalid);
                }
                if let Some(s) = socket.as_mut() {
                    answer.push(b'\n');
                    let _ = timeout(Duration::from_secs(5), s.write_all(&answer)).await;
                }
            }
        };
        let result = tokio::select! { _=stop.changed()=>Err(Error::Denied), result=serve=>result };
        self.state.lock().await.access.drop_route(&active);
        result
    }
}
