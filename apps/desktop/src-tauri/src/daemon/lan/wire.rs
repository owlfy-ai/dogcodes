//! One bounded request per Noise connection. The discovery record and the
//! hello are untrusted. Pairing requires comparing the transcript on screen.
//! Subsequent reads are always pinned to the key saved at confirmation.
use super::{Error, Identity, Result, Shared, decode_key, discovery};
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
    Pair {
        name: String,
    },
    Ask {
        link: String,
        project: String,
        version: u64,
    },
    Send {
        link: String,
        turn: super::chat::Turn,
    },
    Conversation {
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
        task: Option<String>,
    },
}
#[derive(Serialize, Deserialize, Debug)]
pub(super) enum Reply {
    Requested,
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
        truncated: bool,
        messages: Vec<Message>,
    },
    Conflict,
    AgentUnavailable,
    Waiting,
    Accepted,
    Catalog {
        chat: bool,
        #[serde(default)]
        approved: Vec<String>,
        name: String,
        messages: bool,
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
        name: String,
        messages: bool,
        tasks: Vec<Task>,
    },
    Messages(Vec<Message>),
    Denied,
}
#[derive(Serialize, Deserialize, Debug)]
pub(super) struct Task {
    pub owned: bool,
    pub id: String,
    pub title: String,
    pub running: bool,
}
#[derive(Serialize, Deserialize, Debug)]
pub(super) struct Message {
    pub user: bool,
    pub text: String,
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
async fn receive(stream: &mut TcpStream, max: usize) -> Result<Vec<u8>> {
    let size = stream.read_u16().await? as usize;
    if size == 0 || size > max {
        return Err(Error::Invalid);
    }
    let mut data = vec![0; size];
    stream.read_exact(&mut data).await?;
    Ok(data)
}
async fn send(stream: &mut TcpStream, data: &[u8]) -> Result<()> {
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
    const MAGIC: &[u8] = b"DogCodes/LAN/1";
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

pub(super) async fn serve(shared: Arc<Shared>, mut stream: TcpStream) -> Result<()> {
    let mut noise = handshake(&mut stream, &shared.identity, false, None).await?;
    let peer = hex::encode(noise.authenticated_peer()?);
    let raw = noise.open(&receive(&mut stream, 60_000).await?)?;
    let request = serde_json::from_slice(&raw).map_err(|_| Error::Invalid)?;
    let response = match request {
        Request::Pair { name } => {
            shared
                .pending(hex::encode(noise.binding()?), peer, name, None)
                .await?;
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
        Request::Send { link, turn } => match shared.send_turn(&peer, &link, turn).await {
            Ok(reply) => reply,
            Err(Error::AgentUnavailable) => Reply::AgentUnavailable,
            Err(Error::Conflict) => Reply::Conflict,
            Err(_) => Reply::Denied,
        },
        request @ (Request::Read { .. }
        | Request::Catalog { .. }
        | Request::Conversation { .. }) => {
            shared.read(&peer, request).await.unwrap_or(Reply::Denied)
        }
    };
    let bytes = serde_json::to_vec(&response).map_err(|_| Error::Invalid)?;
    send(&mut stream, &noise.seal(&bytes)?).await
}

pub(super) async fn exchange(
    me: &Identity,
    address: SocketAddrV4,
    pin: Option<&str>,
    request: &Request,
) -> Result<(String, String, Reply)> {
    if !discovery::local(address) || (pin.is_none() != matches!(request, Request::Pair { .. })) {
        return Err(Error::Invalid);
    }
    timeout(Duration::from_secs(5), async {
        let mut stream = TcpStream::connect(address).await?;
        let mut noise = handshake(&mut stream, me, true, pin.map(decode_key).transpose()?).await?;
        let bytes = serde_json::to_vec(request).map_err(|_| Error::Invalid)?;
        if bytes.len() > 59_980 {
            return Err(Error::Invalid);
        }
        send(&mut stream, &noise.seal(&bytes)?).await?;
        let raw = noise.open(&receive(&mut stream, u16::MAX as usize).await?)?;
        let reply = serde_json::from_slice(&raw).map_err(|_| Error::Invalid)?;
        Ok((
            hex::encode(noise.binding()?),
            hex::encode(noise.authenticated_peer()?),
            reply,
        ))
    })
    .await
    .map_err(|_| Error::Network)?
}
