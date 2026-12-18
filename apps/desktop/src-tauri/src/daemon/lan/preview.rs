//! Loopback-only development servers. Each destination needs host consent
//! and lives no longer than the browser binding. WebSocket connections use the same stream.
use super::{Error, Link, Result, Shared, access::Device, bridge::Scope, catalog, chat, wire};
use std::{collections::BTreeMap, sync::Weak, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    task::JoinSet,
    time::timeout,
};

pub(super) struct Preview {
    pub host: Weak<Shared>,
    pub key: String,
    pub link: Link,
    pub scope: Scope,
    pub ports: Mutex<BTreeMap<u16, (u16, JoinSet<()>)>>,
}

impl Preview {
    pub(super) async fn map(&self, value: &mut serde_json::Value) -> Result<()> {
        let Some(raw) = value.as_str() else {
            return Ok(());
        };
        let mut url = tauri::Url::parse(raw).map_err(|_| Error::Invalid)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::Denied);
        }
        if !matches!(
            url.host_str(),
            Some("localhost" | "localhost." | "127.0.0.1" | "[::1]" | "0.0.0.0")
        ) {
            return Ok(());
        }
        let port = url.port().filter(|p| *p >= 1024).ok_or(Error::Denied)?;
        let mut ports = self.ports.lock().await;
        if ports.values().any(|(local, _)| *local == port) {
            return Ok(());
        }
        if !ports.contains_key(&port) {
            if ports.len() >= 4 {
                return Err(Error::Busy);
            }
            let request = wire::Request::Forward {
                scope: self.scope.clone(),
                port,
            };
            let host = self.host.upgrade().ok_or(Error::Disabled)?;
            let channel = wire::open_channel(&host, &self.key, &self.link, &request).await?;
            let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
            let local = listener.local_addr()?.port();
            let mut worker = JoinSet::new();
            let (host, key, link) = (self.host.clone(), self.key.clone(), self.link.clone());
            worker.spawn(async move {
                let mut channels=JoinSet::new();
                let mut first=Some(channel);
                loop {
                    tokio::select!{
                        _=channels.join_next(),if !channels.is_empty()=>{},
                        conn=listener.accept(),if channels.len()<6=>{
                            let Ok((socket,_))=conn else {break};
                            let Some(host)=host.upgrade() else {break};
                            let channel=match first.take(){
                                Some(c)=>c,
                                None=>match wire::open_channel(&host,&key,&link,&request).await{ Ok(c)=>c,Err(_)=>continue },
                            };
                            channels.spawn(pump(socket,channel.0,channel.1));
                        }
                    }
                }
            });
            ports.insert(port, (local, worker));
        }
        url.set_host(Some("127.0.0.1"))
            .map_err(|_| Error::Invalid)?;
        url.set_port(Some(ports[&port].0))
            .map_err(|()| Error::Invalid)?;
        *value = serde_json::Value::String(url.to_string());
        Ok(())
    }
}

impl Shared {
    pub(super) async fn forward(
        &self,
        peer: &str,
        scope: &Scope,
        port: u16,
        mut stream: TcpStream,
        cipher: wire::Cipher,
    ) -> Result<()> {
        let (grant, mut stop, active, approved) = {
            let state = self.state.lock().await;
            if port < 1024 || port == state.config.port || scope.device != Device::Browser {
                return Err(Error::Denied);
            }
            let g = state
                .config
                .grants
                .get(peer)
                .filter(|g| g.id == scope.link)
                .ok_or(Error::Denied)?;
            let (rx, route) = state
                .access
                .browser_route(peer, scope)
                .ok_or(Error::Denied)?;
            (
                g.clone(),
                rx,
                route.active.clone(),
                route.ports.contains(&port),
            )
        };
        let snapshot = catalog::snapshot(&self.core).await?;
        chat::checked_task(&snapshot, &grant, &scope.project, &scope.task)?;
        let project = catalog::projects(&snapshot)
            .find(|p| p.id == scope.project)
            .ok_or(Error::Denied)?;
        if !approved {
            self.consent(
                peer,
                &grant,
                &project,
                Device::Preview,
                format!("127.0.0.1:{port}"),
            )
            .await
            .map_err(|_| Error::Denied)?;
            let mut state = self.state.lock().await;
            if state.config.grants.get(peer) != Some(&grant)
                || !state.access.add_port(&active, port)
            {
                return Err(Error::Denied);
            }
        }
        drop(active);
        tokio::select! {
            _=stop.changed()=>Err(Error::Denied),
            result=async{
                if let Some(id) = &project.target {
                    let target = self.control.upgrade().ok_or(Error::Disabled)?.targets.target(id).map_err(|_| Error::Network)?;
                    let (socket, bridge) = tokio::io::duplex(64 * 1024);
                    wire::write_packet(&mut stream,&cipher,0,b"ok").await?;
                    tokio::try_join!(pump(socket,stream,cipher), async {
                        agent_core::forward_ssh_preview(target, bridge, port).await.map_err(Error::from)
                    })?;
                    return Ok(());
                }
                let socket=TcpStream::connect(("127.0.0.1",port)).await?;
                wire::write_packet(&mut stream,&cipher,0,b"ok").await?;
                pump(socket,stream,cipher).await
            }=>result
        }
    }
}

async fn pump(
    socket: impl tokio::io::AsyncRead + tokio::io::AsyncWrite,
    mut stream: TcpStream,
    cipher: wire::Cipher,
) -> Result<()> {
    let (mut local_in, mut local_out) = tokio::io::split(socket);
    let (mut remote_in, mut remote_out) = stream.split();
    let send = async {
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            let size = local_in.read(&mut buf).await?;
            if size == 0 {
                wire::write_packet(&mut remote_out, &cipher, 0, &[0]).await?;
                return Ok::<(), Error>(());
            }
            wire::write_packet(&mut remote_out, &cipher, 1, &buf[..size]).await?;
        }
    };
    let read = async {
        loop {
            let (id, data) = wire::read_packet(&mut remote_in, &cipher, 32 * 1024).await?;
            if id == 0 {
                local_out.shutdown().await?;
                return Ok::<(), Error>(());
            }
            local_out.write_all(&data).await?;
        }
    };
    timeout(Duration::from_hours(1), async {
        tokio::try_join!(send, read)
    })
    .await
    .map_err(|_| Error::Network)??;
    Ok(())
}
