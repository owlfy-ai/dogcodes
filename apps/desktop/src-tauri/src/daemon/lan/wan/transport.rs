//! Reuse the phone relay and reliable WebRTC channel as byte streams. The
//! encrypted relay stays available until both sides confirm the new channel.
use super::super::{Identity, Link};
use super::{
    Arc, Duration, Error, Message, Method, Mutex, Result, Route, Serialize, Shared, decode_key,
    field, load, remote, service, sleep, timeout, wire,
};
use dogcodes_remote_transport as rtc;
use remote::Socket;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Channel = (wire::Stream, wire::Cipher, &'static str);
const NEGOTIATE: Duration = Duration::from_secs(5);

fn stream(socket: Socket) -> wire::Stream {
    let (app, io) = tokio::io::duplex(128 * 1024);
    let (mut input, mut output) = tokio::io::split(io);
    let (mut rx, mut tx) = remote::wire::split(socket);
    tokio::spawn(async move {
        let (pong, mut pongs) = tokio::sync::mpsc::channel(4);
        let receive = async {
            while let Some(Ok(message)) = rx.next().await {
                match message {
                    Message::Binary(b) if !b.is_empty() && b.len() <= rtc::MAX_MESSAGE => {
                        if output.write_all(&b).await.is_err() {
                            break;
                        }
                    }
                    Message::Ping(b) => {
                        if pong.try_send(b).is_err() {
                            break;
                        }
                    }
                    Message::Pong(_) => {}
                    _ => break,
                }
            }
        };
        let send = async {
            let mut bytes = vec![0; rtc::MAX_MESSAGE];
            loop {
                let msg = tokio::select! {
                    read=input.read(&mut bytes)=>match read{
                        Ok(0)|Err(_)=>break,
                        Ok(n)=>Message::Binary(bytes[..n].to_vec().into())
                    },
                    pong=pongs.recv()=>match pong{Some(b)=>Message::Pong(b),None=>break}
                };
                if tx.send(msg).await.is_err() {
                    break;
                }
            }
        };
        tokio::select! {()=send=>{},()=receive=>{}}
        let _ = tx.send(Message::Close(None)).await;
    });
    Box::new(app)
}
async fn pinned(
    socket: Socket,
    me: &Identity,
    key: &str,
    client: bool,
    context: &[u8],
    path: &'static str,
) -> Result<Channel> {
    let mut io = stream(socket);
    let noise = wire::pinned(&mut io, me, client, decode_key(key)?, context).await?;
    Ok((io, Arc::new(Mutex::new(noise)), path))
}
async fn send<T: Serialize>(channel: &mut Channel, data: &T) -> Result<()> {
    let data = serde_json::to_vec(data).map_err(|_| Error::Invalid)?;
    wire::write_packet(&mut channel.0, &channel.1, 0, &data).await
}
async fn receive<T: serde::de::DeserializeOwned>(channel: &mut Channel) -> Result<T> {
    let (0, data) = wire::read_packet(&mut channel.0, &channel.1, 128 * 1024).await? else {
        return Err(Error::Invalid);
    };
    serde_json::from_slice(&data).map_err(|_| Error::Invalid)
}
async fn ice(route: &Route) -> Vec<rtc::IceServer> {
    timeout(Duration::from_secs(2), route.request(Method::GET, "ice"))
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|v| serde_json::from_value(v["iceServers"].clone()).ok())
        .unwrap_or_default()
}
async fn upgrade(
    relay: &mut Channel,
    route: &Route,
    me: &Identity,
    key: &str,
    client: bool,
    direct: bool,
) -> Result<Option<Channel>> {
    let rtc = if client {
        let offer = if direct {
            timeout(NEGOTIATE, async { rtc::offer(ice(route).await).await })
                .await
                .ok()
                .and_then(std::result::Result::ok)
        } else {
            None
        };
        send(relay, &offer.as_ref().map(|o| &o.description)).await?;
        let Some(offer) = offer else { return Ok(None) };
        let Some(answer) = receive::<Option<rtc::Description>>(relay).await? else {
            return Ok(None);
        };
        timeout(NEGOTIATE, offer.complete(answer)).await
    } else {
        let Some(offer) = receive::<Option<rtc::Description>>(relay).await? else {
            return Ok(None);
        };
        let answer = timeout(NEGOTIATE, async {
            rtc::answer(offer, ice(route).await).await
        })
        .await
        .ok()
        .and_then(std::result::Result::ok);
        send(relay, &answer.as_ref().map(|a| &a.description)).await?;
        let Some(answer) = answer else {
            return Ok(None);
        };
        timeout(NEGOTIATE, answer.accept()).await
    };
    let binding = relay.1.lock().await.binding()?;
    let direct = if let Ok(Ok(channel)) = rtc {
        timeout(NEGOTIATE, async {
            let path = match channel.route().await.mode {
                "direct" => "direct",
                "turn-relay" => "turn",
                _ => "webrtc",
            };
            pinned(Socket::Direct(channel), me, key, client, &binding, path).await
        })
        .await
        .ok()
        .and_then(Result::ok)
    } else {
        None
    };
    send(relay, &direct.is_some()).await?;
    if !receive::<bool>(relay).await? {
        return Ok(None);
    }
    let Some(mut channel) = direct else {
        return Ok(None);
    };
    // Sending a relay frame only queues it. Closing the room before the peer
    // consumes the final vote can drop that vote. Confirm on the new path.
    send(&mut channel, &true).await?;
    if !receive::<bool>(&mut channel).await? {
        return Err(Error::Network);
    }
    Ok(Some(channel))
}
async fn establish(
    me: &Identity,
    key: &str,
    session: &str,
    ticket: &str,
    route: &Route,
    client: bool,
    direct: bool,
) -> Result<Channel> {
    let id = uuid::Uuid::parse_str(session).map_err(|_| Error::Invalid)?;
    let socket = remote::socket(&service(), &format!("/v1/relay/{id}"), ticket)
        .await
        .map_err(|_| Error::Network)?;
    let mut relay = pinned(
        socket,
        me,
        key,
        client,
        format!("DogCodes/WAN/1/{id}").as_bytes(),
        "relay",
    )
    .await?;
    Ok(upgrade(&mut relay, route, me, key, client, direct)
        .await?
        .unwrap_or(relay))
}
pub(in crate::daemon::lan) async fn dial(
    shared: &Shared,
    key: &str,
    link: &Link,
    direct: bool,
) -> Result<Channel> {
    let device = link.internet.as_ref().ok_or(Error::Network)?;
    let route = load(format!("out-{}-{device}", link.id)).await?;
    let channel = connect_route(&shared.identity, key, &route, direct).await?;
    let state = shared.state.lock().await;
    if state.config.disabled
        || !state
            .config
            .links
            .get(key)
            .is_some_and(|l| l.id == link.id && l.internet == link.internet)
    {
        return Err(Error::Denied);
    }
    Ok(channel)
}
async fn connect_route(
    identity: &Identity,
    key: &str,
    route: &Route,
    direct: bool,
) -> Result<Channel> {
    let mut upgrade = direct;
    let mut retry_presence = true;
    let channel = loop {
        // The listen socket may already be open while presence registration
        // is still propagating. Retry room allocation only, never an RPC.
        let v = match route.request(Method::POST, "connections").await {
            Err(Error::Network) if retry_presence => {
                retry_presence = false;
                sleep(Duration::from_millis(900)).await;
                continue;
            }
            other => other?,
        };
        let opened = timeout(
            Duration::from_secs(35),
            establish(
                identity,
                key,
                &field(&v, "sessionId")?,
                &field(&v, "phoneTicket")?,
                route,
                true,
                upgrade,
            ),
        )
        .await
        .unwrap_or(Err(Error::Network));
        match opened {
            Ok(c) => break c,
            // The relay room may have closed mid-upgrade. No user request
            // has been sent. Only a fresh pinned session is eligible.
            Err(Error::Network) if upgrade => upgrade = false,
            Err(e) => return Err(e),
        }
    };
    Ok(channel)
}

#[cfg(test)]
#[path = "paired_test.rs"]
mod paired_test;

pub(super) async fn accept(
    shared: Arc<Shared>,
    peer: &str,
    device: &str,
    session: &str,
    ticket: &str,
    route: &Route,
) -> Result<()> {
    let (stream, cipher, _) = timeout(
        Duration::from_secs(35),
        establish(&shared.identity, peer, session, ticket, route, false, true),
    )
    .await
    .map_err(|_| Error::Network)??;
    wire::serve_authenticated(shared, stream, cipher, Some(device)).await
}
