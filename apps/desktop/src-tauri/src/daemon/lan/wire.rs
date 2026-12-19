//! Pair once and multiplex bounded RPCs over an authenticated Noise session. The discovery record and the
//! hello are untrusted. Pairing requires comparing the transcript on screen.
//! Subsequent reads are always pinned to the key saved at confirmation.
use super::{Error, Identity, Result, Shared, chat::TaskEdit, decode_key, discovery};
use dogcodes_endpoint::Session;
use serde::{Deserialize, Serialize};
use std::{net::SocketAddrV4, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Request {
    Provide(super::bridge::Scope),
    Forward {
        scope: super::bridge::Scope,
        port: u16,
    },
    Runtime {
        link: String,
        project: String,
        task: String,
        operation: super::runtime::Operation,
    },
    Pair {
        name: String,
    },
    Ask {
        link: String,
        project: String,
        version: u64,
    },
    Transfer {
        link: String,
        project: String,
        version: u64,
        transfer: super::attachments::Transfer,
    },
    Mention {
        link: String,
        request: super::mention::Request,
    },
    ConsultTask {
        link: String,
        project: String,
        version: u64,
        provider: String,
    },
    Composer {
        link: String,
        query: crate::workspace_service::composer::Query,
    },
    Quota {
        link: String,
        project: String,
        task: Option<String>,
        provider: String,
    },
    Models {
        link: String,
        project: String,
        provider: String,
    },
    History {
        link: String,
        offset: usize,
    },
    Rename {
        link: String,
        project: String,
        task: String,
        expected: u64,
        title: String,
    },
    Cancel {
        link: String,
        project: String,
        task: String,
        run: String,
    },
    Send {
        #[serde(default)]
        check: bool,
        link: String,
        turn: super::chat::Turn,
    },
    Conversation {
        before: Option<String>,
        link: String,
        project: String,
        task: String,
    },
    Check {
        link: String,
    },
    Catalog {
        link: String,
        offset: usize,
    },
    Read {
        link: String,
        project: String,
    },
}
#[derive(Serialize, Deserialize, Debug)]
pub(super) enum Reply {
    Runtime(serde_json::Value),
    Requested,
    Renamed,
    Cancelled,
    Transfer {
        offset: u64,
        completed: bool,
    },
    Composer(serde_json::Value),
    Quota(Option<Box<driver_api::QuotaSnapshot>>),
    Models(driver_api::ModelCatalog),
    History {
        tasks: Vec<HistoryTask>,
        next: Option<usize>,
    },
    Rejected,
    Mention {
        question: String,
        answer: String,
        running: bool,
        waiting: bool,
        failed: bool,
    },
    Unconfirmed,
    Sent {
        task: String,
    },
    Conversation {
        task: String,
        version: u64,
        provider: String,
        running: bool,
        waiting: bool,
        failed: bool,
        before: Option<String>,
        approvals: Vec<agent_protocol::PendingApproval>,
        truncated: bool,
        messages: Vec<agent_protocol::TimelineItem>,
        active: Option<Active>,
        title: String,
    },
    Conflict,
    AgentUnavailable,
    Waiting,
    Accepted,
    Catalog {
        #[serde(default)]
        assistants: Option<Vec<String>>,
        #[serde(default)]
        targets: BTreeMap<String, String>,
        chat: bool,
        approved: Vec<String>,
        name: String,
        projects: Vec<super::Project>,
        next: Option<usize>,
    },
    Pair {
        name: String,
    },
    Project {
        asking: bool,
        chat: bool,
        agents: Vec<String>,
    },
    Denied,
}
#[derive(Serialize, Deserialize, Debug)]
pub(super) struct Active {
    pub run: String,
    pub turn: String,
    pub started: String,
    pub provider: String,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct HistoryTask {
    pub project: String,
    pub id: String,
    pub title: String,
    pub provider: String,
    pub version: u64,
    pub updated: Option<String>,
    pub running: bool,
    pub forked_from: Option<String>,
}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Network
    }
}
impl From<dogcodes_endpoint::Error> for Error {
    fn from(_: dogcodes_endpoint::Error) -> Self {
        Self::Denied
    }
}
async fn receive(stream: &mut (impl tokio::io::AsyncRead + Unpin), max: usize) -> Result<Vec<u8>> {
    let size = stream.read_u16().await? as usize;
    if size == 0 || size > max {
        return Err(Error::Invalid);
    }
    let mut data = vec![0; size];
    stream.read_exact(&mut data).await?;
    Ok(data)
}
async fn send(stream: &mut (impl tokio::io::AsyncWrite + Unpin), data: &[u8]) -> Result<()> {
    stream
        .write_u16(data.len().try_into().map_err(|_| Error::Invalid)?)
        .await?;
    stream.write_all(data).await?;
    Ok(())
}

async fn handshake(
    stream: &mut TcpStream,
    me: &Identity,
    client: bool,
    pin: Option<[u8; 32]>,
) -> Result<Session> {
    const MAGIC: &[u8] = b"DogCodes/LAN/2";
    if client {
        stream.write_all(MAGIC).await?;
        stream.write_all(&me.public).await?;
    } else {
        let mut prefix = [0; MAGIC.len()];
        stream.read_exact(&mut prefix).await?;
        if prefix != MAGIC {
            return Err(Error::Invalid);
        }
    }
    let mut peer = [0; 32];
    stream.read_exact(&mut peer).await?;
    if peer == me.public || pin.is_some_and(|key| key != peer) {
        return Err(Error::Denied);
    }
    if !client {
        stream.write_all(&me.public).await?;
    }
    let mut noise = Session::new(client, &me.private, Some(peer), None, MAGIC)?;
    for turn in 0..3 {
        if (turn % 2 == 0) == client {
            send(stream, &noise.write_handshake()?).await?;
        } else {
            noise.read_handshake(&receive(stream, 256).await?)?;
        }
    }
    Ok(noise)
}

async fn handle(
    shared: Arc<Shared>,
    peer: String,
    binding: String,
    request: Request,
) -> Result<Reply> {
    let response = match request {
        Request::Forward { .. } | Request::Provide(_) => return Err(Error::Denied),
        Request::Runtime {
            link,
            project,
            task,
            operation,
        } => {
            shared
                .runtime(&peer, &link, &project, &task, operation)
                .await?
        }
        Request::Pair { name } => {
            shared.pending(binding, peer, name, None).await?;
            Reply::Pair {
                name: shared.name.clone(),
            }
        }
        Request::Check { link } => shared.check(&peer, &link).await,
        Request::Ask {
            link,
            project,
            version,
        } => shared
            .ask(&peer, &link, &project, version)
            .await
            .unwrap_or(Reply::Denied),
        Request::Rename {
            link,
            project,
            task,
            expected,
            title,
        } => match shared
            .edit_task(
                &peer,
                &link,
                &project,
                &task,
                TaskEdit::Rename { expected, title },
            )
            .await
        {
            Ok(reply) => reply,
            Err(Error::Conflict) => Reply::Conflict,
            Err(_) => Reply::Denied,
        },
        Request::Cancel {
            link,
            project,
            task,
            run,
        } => shared
            .edit_task(&peer, &link, &project, &task, TaskEdit::Cancel { run })
            .await
            .unwrap_or(Reply::Denied),
        Request::ConsultTask {
            link,
            project,
            version,
            provider,
        } => {
            match shared
                .consult_task(&peer, &link, &project, version, &provider)
                .await
            {
                Ok(task) => Reply::Composer(serde_json::json!({"task":task})),
                Err(Error::AgentUnavailable) => Reply::AgentUnavailable,
                Err(_) => Reply::Denied,
            }
        }
        Request::Mention { link, request } => match shared.mention(&peer, &link, request).await {
            Ok(reply) => reply,
            Err(Error::Rejected) => Reply::Rejected,
            Err(Error::AgentUnavailable) => Reply::AgentUnavailable,
            Err(Error::Conflict) => Reply::Conflict,
            Err(_) => Reply::Denied,
        },
        Request::Send { link, turn, check } => {
            match shared.send_turn(&peer, &link, turn, check, None).await {
                Ok(reply) => reply,
                Err(Error::AgentUnavailable) => Reply::AgentUnavailable,
                Err(Error::Conflict) => Reply::Conflict,
                Err(_) => Reply::Denied,
            }
        }
        request @ (Request::Read { .. }
        | Request::Transfer { .. }
        | Request::Composer { .. }
        | Request::Quota { .. }
        | Request::Models { .. }
        | Request::History { .. }
        | Request::Catalog { .. }
        | Request::Conversation { .. }) => match shared.read(&peer, request).await {
            Ok(reply) => reply,
            Err(Error::AgentUnavailable) => Reply::AgentUnavailable,
            Err(Error::Conflict) => Reply::Conflict,
            Err(_) => Reply::Denied,
        },
    };
    Ok(response)
}

use std::collections::BTreeMap;
use tokio::sync::{Mutex, mpsc, oneshot};
const FRAME: usize = 60_000;
pub(super) const MAX_REPLY: usize = 8 * 1024 * 1024;
const MAX_REQUEST: usize = 512 * 1024;
const CONNECT: Duration = Duration::from_secs(5);
const IDLE: Duration = Duration::from_mins(1);
pub(super) type Cipher = Arc<Mutex<Session>>;

// Length and correlation id are inside the authenticated envelope. A single
// writer serializes nonce use, independently of task completion order.
pub(super) async fn write_packet(
    w: &mut (impl tokio::io::AsyncWrite + Unpin),
    cipher: &Cipher,
    id: u64,
    data: &[u8],
) -> Result<()> {
    let mut header = id.to_be_bytes().to_vec();
    header.extend_from_slice(
        &u32::try_from(data.len())
            .map_err(|_| Error::Invalid)?
            .to_be_bytes(),
    );
    let sealed = cipher.lock().await.seal(&header)?;
    send(w, &sealed).await?;
    for part in data.chunks(FRAME) {
        let sealed = cipher.lock().await.seal(part)?;
        send(w, &sealed).await?;
    }
    Ok(())
}
pub(super) async fn read_packet(
    r: &mut (impl tokio::io::AsyncRead + Unpin),
    cipher: &Cipher,
    max: usize,
) -> Result<(u64, Vec<u8>)> {
    let raw = receive(r, 32).await?;
    let header = cipher.lock().await.open(&raw)?;
    if header.len() != 12 {
        return Err(Error::Invalid);
    }
    let id = u64::from_be_bytes(header[..8].try_into().map_err(|_| Error::Invalid)?);
    let size = u32::from_be_bytes(header[8..].try_into().map_err(|_| Error::Invalid)?) as usize;
    if size == 0 || size > max {
        return Err(Error::Invalid);
    }
    let mut data = Vec::with_capacity(size);
    while data.len() < size {
        let raw = receive(r, FRAME + 16).await?;
        let part = cipher.lock().await.open(&raw)?;
        if part.len() != FRAME.min(size - data.len()) {
            return Err(Error::Invalid);
        }
        data.extend(part);
    }
    Ok((id, data))
}

pub(super) async fn serve(shared: Arc<Shared>, mut stream: TcpStream) -> Result<()> {
    stream.set_nodelay(true)?;
    let noise = timeout(
        CONNECT,
        handshake(&mut stream, &shared.identity, false, None),
    )
    .await
    .map_err(|_| Error::Network)??;
    let peer = hex::encode(noise.authenticated_peer()?);
    let binding = hex::encode(noise.binding()?);
    let cipher = Arc::new(Mutex::new(noise));
    let paired = shared.state.lock().await.config.grants.contains_key(&peer);
    let (first_id, raw) = timeout(
        CONNECT,
        read_packet(
            &mut stream,
            &cipher,
            if paired { MAX_REQUEST } else { 4096 },
        ),
    )
    .await
    .map_err(|_| Error::Network)??;
    let request = serde_json::from_slice(&raw).map_err(|_| Error::Invalid)?;
    if let Request::Forward { scope, port } = request {
        if !paired {
            return Err(Error::Denied);
        }
        return shared.forward(&peer, &scope, port, stream, cipher).await;
    }
    if let Request::Provide(scope) = request {
        if !paired {
            return Err(Error::Denied);
        }
        return shared.receive_provider(&peer, scope, stream, cipher).await;
    }
    let mut first = Some((first_id, request));
    let (mut reader, mut writer) = stream.into_split();
    let (tx, mut rx) = mpsc::channel::<(u64, Vec<u8>)>(4);
    let write = async {
        while let Some((id, bytes)) = rx.recv().await {
            timeout(IDLE, write_packet(&mut writer, &cipher, id, &bytes))
                .await
                .map_err(|_| Error::Network)??;
        }
        Ok(())
    };
    let read = async {
        let mut jobs = tokio::task::JoinSet::new();
        loop {
            while jobs.try_join_next().is_some() {}
            if jobs.len() >= 12 {
                jobs.join_next().await;
            }
            let paired = shared.state.lock().await.config.grants.contains_key(&peer);
            let (id, request) = if let Some(first) = first.take() {
                first
            } else {
                let (id, raw) = timeout(
                    if paired { IDLE } else { CONNECT },
                    read_packet(
                        &mut reader,
                        &cipher,
                        if paired { MAX_REQUEST } else { 4096 },
                    ),
                )
                .await
                .map_err(|_| Error::Network)??;
                let request: Request = serde_json::from_slice(&raw).map_err(|_| Error::Invalid)?;
                (id, request)
            };
            let once = matches!(request, Request::Pair { .. } | Request::Check { .. });
            let output = tx.clone();
            let future = handle(shared.clone(), peer.clone(), binding.clone(), request);
            jobs.spawn(async move {
                let reply = match future.await {
                    Ok(value) => value,
                    Err(Error::Conflict) => Reply::Conflict,
                    Err(_) => Reply::Denied,
                };
                let bytes = serde_json::to_vec(&reply)
                    .ok()
                    .filter(|v| v.len() <= MAX_REPLY)
                    .unwrap_or_else(|| br#""Denied""#.to_vec());
                let _ = output.send((id, bytes)).await;
            });
            if once || !paired {
                while jobs.join_next().await.is_some() {}
                drop(tx);
                return Ok::<(), Error>(());
            }
        }
    };
    tokio::pin!(write);
    tokio::select! {result=&mut write=>result, result=read=>{result?; write.await}}
}

struct Job {
    data: Vec<u8>,
    reply: oneshot::Sender<Result<Reply>>,
}
type Pipe = mpsc::Sender<Job>;
#[derive(Default)]
pub(super) struct Pool(Mutex<BTreeMap<String, (SocketAddrV4, Pipe)>>);

async fn connect(
    me: &Identity,
    address: SocketAddrV4,
    pin: Option<&str>,
) -> Result<(String, String, Pipe)> {
    if !discovery::local(address) {
        return Err(Error::Invalid);
    }
    let mut stream = TcpStream::connect(address).await?;
    stream.set_nodelay(true)?;
    let noise = handshake(&mut stream, me, true, pin.map(decode_key).transpose()?).await?;
    let binding = hex::encode(noise.binding()?);
    let peer = hex::encode(noise.authenticated_peer()?);
    let cipher = Arc::new(Mutex::new(noise));
    let (mut reader, mut writer) = stream.into_split();
    let (tx, mut rx) = mpsc::channel::<Job>(24);
    tokio::spawn(async move {
        let pending = Mutex::new(BTreeMap::new());
        let write = async {
            let mut seq = 0u64;
            while let Some(job) = rx.recv().await {
                seq += 1;
                if job.reply.is_closed() {
                    continue;
                }
                {
                    let mut map = pending.lock().await;
                    if map.len() >= 16 {
                        let _ = job.reply.send(Err(Error::Busy));
                        continue;
                    }
                    map.insert(seq, job.reply);
                }
                if write_packet(&mut writer, &cipher, seq, &job.data)
                    .await
                    .is_err()
                {
                    break;
                }
            }
        };
        let read = async {
            while let Ok(Ok((id, data))) =
                timeout(IDLE, read_packet(&mut reader, &cipher, MAX_REPLY)).await
            {
                let Some(reply) = pending.lock().await.remove(&id) else {
                    break;
                };
                let _ = reply.send(serde_json::from_slice(&data).map_err(|_| Error::Invalid));
            }
        };
        tokio::select! {()=write=>{},()=read=>{}}
    });
    Ok((binding, peer, tx))
}
async fn submit(pipe: Pipe, request: &Request) -> Result<Reply> {
    let data = serde_json::to_vec(request).map_err(|_| Error::Invalid)?;
    if data.len() > MAX_REQUEST {
        return Err(Error::Invalid);
    }
    let (reply, rx) = oneshot::channel();
    pipe.send(Job { data, reply })
        .await
        .map_err(|_| Error::Network)?;
    rx.await.map_err(|_| Error::Network)?
}
impl Pool {
    pub(super) async fn call(
        &self,
        me: &Identity,
        address: SocketAddrV4,
        key: &str,
        request: &Request,
    ) -> Result<Reply> {
        let cached = self
            .0
            .lock()
            .await
            .get(key)
            .filter(|(a, pipe)| *a == address && !pipe.is_closed())
            .map(|(_, p)| p.clone());
        let pipe = if let Some(p) = cached {
            p
        } else {
            let (_, _, p) = timeout(CONNECT, connect(me, address, Some(key)))
                .await
                .map_err(|_| Error::Network)??;
            let mut pool = self.0.lock().await;
            pool.retain(|_, (_, p)| !p.is_closed());
            let entry = pool.entry(key.to_owned()).or_insert((address, p.clone()));
            if entry.0 != address {
                *entry = (address, p);
            }
            entry.1.clone()
        };
        timeout(Duration::from_secs(45), submit(pipe, request))
            .await
            .map_err(|_| Error::Network)?
    }
}
pub(super) async fn exchange(
    me: &Identity,
    address: SocketAddrV4,
    pin: Option<&str>,
    request: &Request,
) -> Result<(String, String, Reply)> {
    if pin.is_none() != matches!(request, Request::Pair { .. }) {
        return Err(Error::Invalid);
    }
    timeout(CONNECT, async {
        let (binding, peer, pipe) = connect(me, address, pin).await?;
        Ok((binding, peer, submit(pipe, request).await?))
    })
    .await
    .map_err(|_| Error::Network)?
}

pub(super) async fn open_channel(
    shared: &Shared,
    key: &str,
    link: &super::Link,
    request: &Request,
) -> Result<(TcpStream, Cipher)> {
    timeout(
        if matches!(request, Request::Forward { .. }) {
            Duration::from_secs(42)
        } else {
            CONNECT
        },
        async {
            let mut stream = TcpStream::connect(link.address).await?;
            stream.set_nodelay(true)?;
            let noise =
                handshake(&mut stream, &shared.identity, true, Some(decode_key(key)?)).await?;
            let cipher = Arc::new(Mutex::new(noise));
            write_packet(
                &mut stream,
                &cipher,
                0,
                &serde_json::to_vec(request).map_err(|_| Error::Invalid)?,
            )
            .await?;
            let (_, ack) = read_packet(&mut stream, &cipher, 16).await?;
            if ack != b"ok" {
                return Err(Error::Denied);
            }
            Ok((stream, cipher))
        },
    )
    .await
    .map_err(|_| Error::Network)?
}
