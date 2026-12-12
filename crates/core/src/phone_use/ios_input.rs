//! A persistent connection to the simulator helper's input socket.
//!
//! Each `serve-sim tap|gesture|button` CLI call starts Node, loads the bundle,
//! opens this same socket and waits for admission before sending a single
//! event: hundreds of milliseconds per touch, and a swipe replays its moves 40ms
//! apart. Keeping one admitted socket per simulator delivers an event in a few
//! milliseconds and lets the viewer stream touches while the pointer moves, as
//! T3's device viewer does. Only a helper on this machine's loopback is reached
//! directly; a helper on an SSH host keeps using its CLI.
use futures::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

const TOUCH: u8 = 0x03;
const BUTTON: u8 = 0x04;
const KEY: u8 = 0x06;
const FLUSH: u8 = 0x11;
const ADMITTED: u8 = 0x83;
const REPLY: u8 = 0x91;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const ADMISSION_TIMEOUT: Duration = Duration::from_secs(10);
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// One message to the helper, sent after `delay`.
pub(super) struct Event {
    delay: Duration,
    bytes: Vec<u8>,
}

impl Event {
    pub(super) fn touch(phase: &str, x: f64, y: f64, delay: Duration) -> Self {
        Self::tagged(TOUCH, &serde_json::json!({"type":phase,"x":x,"y":y}), delay)
    }

    pub(super) fn touch_payload(payload: &Value, delay: Duration) -> Self {
        Self::tagged(TOUCH, payload, delay)
    }

    pub(super) fn button(name: &str) -> Self {
        Self::tagged(BUTTON, &serde_json::json!({"button":name}), Duration::ZERO)
    }

    /// A key press and release by its HID keyboard usage.
    pub(super) fn key(usage: u8) -> [Self; 2] {
        ["down", "up"].map(|phase| {
            Self::tagged(
                KEY,
                &serde_json::json!({"type":phase,"usage":usage}),
                Duration::ZERO,
            )
        })
    }

    fn tagged(tag: u8, payload: &Value, delay: Duration) -> Self {
        let mut bytes = vec![tag];
        bytes.extend_from_slice(payload.to_string().as_bytes());
        Self { delay, bytes }
    }
}

struct Batch {
    events: Vec<Event>,
    /// Ask the helper to confirm that every event of the batch was delivered.
    done: Option<oneshot::Sender<Result<(), String>>>,
}

pub(super) struct Input {
    pub port: u16,
    commands: mpsc::UnboundedSender<Batch>,
    worker: JoinHandle<()>,
}

impl Drop for Input {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl Input {
    pub(super) async fn connect(port: u16, id: &str) -> Result<Self, String> {
        let url = format!("ws://127.0.0.1:{port}/helper/{id}/ws");
        let (mut socket, _) =
            tokio::time::timeout(CONNECT_TIMEOUT, tokio_tungstenite::connect_async(url))
                .await
                .map_err(|_| "Simulator input connection timed out.")?
                .map_err(|error| error.to_string())?;
        tokio::time::timeout(ADMISSION_TIMEOUT, async {
            loop {
                match socket.next().await {
                    Some(Ok(Message::Binary(bytes))) if bytes.as_ref() == [ADMITTED] => {
                        return Ok(());
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        return Err("Simulator input closed before admission.".to_owned());
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.to_string()),
                }
            }
        })
        .await
        .map_err(|_| "Simulator input was not admitted.")??;
        let (commands, batches) = mpsc::unbounded_channel();
        Ok(Self {
            port,
            commands,
            worker: tokio::spawn(serve(socket, batches)),
        })
    }

    pub(super) fn alive(&self) -> bool {
        !self.worker.is_finished() && !self.commands.is_closed()
    }

    /// Queue events in order. With `confirm`, resolves once the helper reports delivery.
    pub(super) fn send(
        &self,
        events: Vec<Event>,
        confirm: bool,
    ) -> Result<Option<oneshot::Receiver<Result<(), String>>>, String> {
        let (done, receipt) = if confirm {
            let (done, receipt) = oneshot::channel();
            (Some(done), Some(receipt))
        } else {
            (None, None)
        };
        self.commands
            .send(Batch { events, done })
            .map_err(|_| "Simulator input closed.".to_owned())?;
        Ok(receipt)
    }
}

pub(super) async fn receipt(
    receipt: Option<oneshot::Receiver<Result<(), String>>>,
) -> Result<(), String> {
    match receipt {
        Some(receipt) => receipt
            .await
            .unwrap_or_else(|_| Err("Simulator input closed.".into())),
        None => Ok(()),
    }
}

async fn serve(mut socket: Socket, mut batches: mpsc::UnboundedReceiver<Batch>) {
    loop {
        tokio::select! {
            batch = batches.recv() => {
                let Some(batch) = batch else { break };
                let result = play(&mut socket, batch.events, batch.done.is_some()).await;
                let failed = result.is_err();
                if let Some(done) = batch.done {
                    let _ = done.send(result);
                }
                if failed {
                    break;
                }
            }
            // Drain screen updates so the helper never waits on this reader.
            message = socket.next() => match message {
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
        }
    }
    // Pending callers learn that their batch was not delivered.
    batches.close();
    while let Ok(batch) = batches.try_recv() {
        if let Some(done) = batch.done {
            let _ = done.send(Err("Simulator input closed.".into()));
        }
    }
}

async fn play(socket: &mut Socket, events: Vec<Event>, confirm: bool) -> Result<(), String> {
    for event in events {
        if !event.delay.is_zero() {
            tokio::time::sleep(event.delay).await;
        }
        socket
            .send(Message::binary(event.bytes))
            .await
            .map_err(|error| error.to_string())?;
    }
    if !confirm {
        return Ok(());
    }
    socket
        .send(Message::binary(vec![FLUSH]))
        .await
        .map_err(|error| error.to_string())?;
    tokio::time::timeout(REPLY_TIMEOUT, async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Binary(bytes))) if bytes.first() == Some(&REPLY) => {
                    return if bytes.get(1) == Some(&1) {
                        Ok(())
                    } else {
                        Err(
                            "Simulator input failed. Some input may not have been delivered."
                                .to_owned(),
                        )
                    };
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => {
                    return Err("Simulator input closed.".to_owned());
                }
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .map_err(|_| "Simulator input did not confirm delivery.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// A stand-in helper: admits the client, records events and confirms flushes.
    async fn helper() -> (u16, mpsc::UnboundedReceiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen, events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.send(Message::binary(vec![0x82, b'{', b'}']))
                .await
                .unwrap();
            ws.send(Message::binary(vec![ADMITTED])).await.unwrap();
            while let Some(Ok(message)) = ws.next().await {
                let Message::Binary(bytes) = message else {
                    continue;
                };
                if bytes.as_ref() == [FLUSH] {
                    ws.send(Message::binary(vec![REPLY, 1])).await.unwrap();
                } else {
                    seen.send(bytes.to_vec()).unwrap();
                }
            }
        });
        (port, events)
    }

    #[tokio::test]
    async fn delivers_events_in_order_and_confirms_on_request() {
        let (port, mut seen) = helper().await;
        let input = Input::connect(port, "device").await.unwrap();
        input
            .send(
                vec![Event::touch("begin", 0.5, 0.25, Duration::ZERO)],
                false,
            )
            .unwrap();
        let confirmed = input
            .send(
                vec![
                    Event::touch("move", 0.5, 0.5, Duration::ZERO),
                    Event::touch("end", 0.5, 0.75, Duration::from_millis(5)),
                ],
                true,
            )
            .unwrap();
        receipt(confirmed).await.unwrap();
        let mut phases = Vec::new();
        while let Ok(bytes) = seen.try_recv() {
            assert_eq!(bytes[0], TOUCH);
            let payload: Value = serde_json::from_slice(&bytes[1..]).unwrap();
            phases.push(payload["type"].as_str().unwrap().to_owned());
        }
        assert_eq!(phases, ["begin", "move", "end"]);
        assert!(input.alive());
    }

    #[tokio::test]
    async fn a_closed_helper_fails_pending_and_later_input() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.send(Message::binary(vec![ADMITTED])).await.unwrap();
            // Read one event, then drop the connection without confirming.
            let _ = ws.next().await;
        });
        let input = Input::connect(port, "device").await.unwrap();
        let pending = input
            .send(vec![Event::touch("begin", 0.1, 0.1, Duration::ZERO)], true)
            .unwrap();
        assert!(receipt(pending).await.is_err());
        tokio::time::timeout(Duration::from_secs(2), async {
            while input.alive() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }
}
