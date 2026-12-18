//! Reach an SSH project's development server from a desktop browser. The
//! authenticated target already transports stdin/stdout; no new SSH login,
//! shell, public port or general destination address is needed.
use super::{BrowserTargets, TargetId};
use agent_runtime::{Pipe, SharedTarget, TargetCommand};
use std::{collections::BTreeMap, io};
use tokio::{
    io::{AsyncWriteExt, copy},
    net::TcpListener,
    sync::Mutex,
    task::JoinSet,
};

pub(super) struct Preview {
    pub target: TargetId,
    targets: BrowserTargets,
    ports: Mutex<BTreeMap<u16, (u16, JoinSet<()>)>>,
}

impl Preview {
    pub fn new(target: TargetId, targets: BrowserTargets) -> Self {
        Self {
            target,
            targets,
            ports: Mutex::default(),
        }
    }
    pub async fn map(&self, raw: String) -> Result<String, String> {
        let Ok(mut url) = url::Url::parse(&raw) else {
            return Ok(raw);
        };
        if !matches!(
            url.host_str(),
            Some("localhost" | "localhost." | "127.0.0.1" | "0.0.0.0" | "[::1]")
        ) {
            return Ok(raw);
        }
        let port = url
            .port()
            .filter(|p| *p >= 1024)
            .ok_or("Choose an unprivileged development server port.")?;
        let mut ports = self.ports.lock().await;
        if ports.values().any(|(local, _)| *local == port) {
            return Ok(raw);
        }
        if !ports.contains_key(&port) {
            if ports.len() >= 8 {
                return Err("Close the browser before opening more preview ports.".into());
            }
            let listener = TcpListener::bind(("127.0.0.1", 0))
                .await
                .map_err(|e| e.to_string())?;
            let local = listener.local_addr().map_err(|e| e.to_string())?.port();
            let mut worker = JoinSet::new();
            let (targets, id) = (self.targets.clone(), self.target.clone());
            worker.spawn(async move {
                let mut connections = JoinSet::new();
                loop {
                    tokio::select! {
                        _=connections.join_next(),if !connections.is_empty()=>{},
                        connection=listener.accept(),if connections.len()<8=>{
                            let Ok((socket,_))=connection else{break};
                            let target=targets.read().ok().and_then(|items|items.get(&id).cloned());
                            if let Some(target)=target {
                                connections.spawn(forward(target,socket,port));
                            }
                        }
                    }
                }
            });
            ports.insert(port, (local, worker));
        }
        url.set_host(Some("127.0.0.1")).map_err(|e| e.to_string())?;
        url.set_port(Some(ports[&port].0))
            .map_err(|()| "Invalid preview port.")?;
        Ok(url.to_string())
    }
}

pub async fn forward(
    target: SharedTarget,
    socket: impl tokio::io::AsyncRead + tokio::io::AsyncWrite,
    port: u16,
) -> io::Result<()> {
    if port < 1024 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let program = target.shim_program().ok_or(io::ErrorKind::Unsupported)?;
    let mut command = TargetCommand::new(target, program);
    command
        .arg("preview-loopback")
        .arg(port.to_string())
        .without_terminal()
        .stdio(Pipe::Piped, Pipe::Piped, Pipe::Null);
    let mut child = command.spawn()?;
    let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let (mut read, mut write) = tokio::io::split(socket);
    tokio::try_join!(
        async {
            copy(&mut read, &mut input).await?;
            input.shutdown().await
        },
        async {
            copy(&mut output, &mut write).await?;
            write.shutdown().await
        }
    )?;
    Ok(())
}
