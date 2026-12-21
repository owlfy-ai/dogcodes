//! Paired-device gateway owned by the daemon, independently of desktop windows.
#![allow(clippy::too_many_lines, clippy::type_complexity)]
use super::{Core, ServiceControl, dispatch, project_scoped};
use agent_domain::user_text;
use agent_protocol::submission::SubmissionIntentCall as C;
use agent_protocol::{ActorRef, CommandEnvelope, CoreCommand};
use base64::Engine;
use dogcodes_endpoint::{Session, pairing::PairingBook};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::{Mutex, mpsc};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

pub(super) type WebSocket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
pub(super) enum Socket {
    Relay(Box<WebSocket>),
    Direct(dogcodes_remote_transport::Channel),
}
struct Established<'a> {
    socket: Socket,
    session: &'a mut Session,
    config: &'a Config,
    lease: dogcodes_endpoint::pairing::DeviceLease,
    peer: [u8; 32],
    /// The screen track of a direct `desktop` connection.
    video: Option<dogcodes_remote_transport::VideoSender>,
}
impl Socket {
    pub(super) async fn send(&mut self, message: Message) -> Result<(), String> {
        match self {
            Self::Relay(socket) => socket.send(message).await.map_err(failure),
            Self::Direct(socket) => match message {
                Message::Binary(bytes) => socket.send(&bytes).await,
                Message::Close(_) => socket.close().await,
                Message::Ping(_) | Message::Pong(_) => Ok(()),
                _ => Err("direct transport requires binary messages".into()),
            },
        }
    }
    pub(super) async fn next(&mut self) -> Option<Result<Message, String>> {
        match self {
            Self::Relay(socket) => socket.next().await.map(|value| value.map_err(failure)),
            Self::Direct(socket) => match socket.receive().await {
                Ok(Some(bytes)) => Some(Ok(Message::Binary(bytes.into()))),
                Ok(None) => None,
                Err(error) => Some(Err(error)),
            },
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    service: String,
    host_id: String,
    public_key: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Secrets {
    token: String,
    private_key: String,
}
struct Ready {
    config: Config,
    secrets: Secrets,
    book: PairingBook,
}
#[derive(Default)]
struct State {
    ready: Option<Ready>,
    running: bool,
    listening: bool,
    error: Option<String>,
    invitation: Option<Value>,
    invitation_owner: Option<String>,
    canceled_dialogs: std::collections::BTreeSet<String>,
}
pub(super) struct RemoteHost {
    directory: PathBuf,
    state: Mutex<State>,
    native: Arc<native::Host>,
    power: Arc<power::Host>,
    direct_slots: Arc<tokio::sync::Semaphore>,
    active_sessions: std::sync::atomic::AtomicUsize,
    notifications_started: std::sync::atomic::AtomicBool,
    revocations_started: std::sync::atomic::AtomicBool,
}
fn now() -> u64 {
    chrono::Utc::now().timestamp().try_into().unwrap_or(0)
}
fn failure(e: impl std::fmt::Debug) -> String {
    user_text("phone.connectionFailed", &[&format!("{e:?}")])
}
impl RemoteHost {
    pub fn for_default_service(directory: PathBuf) -> Self {
        let legacy = directory.join("config.json");
        // Preserve an existing online identity in place. A different server's
        // routing credentials and device grants stay in their original directory;
        // the online service starts a separate registration and pairing book.
        // Unreadable legacy configuration still fails closed in initialize().
        let keep_legacy = legacy.exists()
            && std::fs::read(&legacy)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Config>(&bytes).ok())
                .is_none_or(|config| {
                    config.service.trim_end_matches('/') == "https://global.dog.codes"
                });
        Self::new(if keep_legacy {
            directory
        } else {
            directory.join("services").join("global.dog.codes")
        })
    }

    pub fn new(directory: PathBuf) -> Self {
        let power = Arc::new(power::Host::new(directory.join("power-policy.json")));
        let native = Arc::new(native::Host::new(power.clone(), directory.join("wayland")));
        Self {
            directory,
            state: Mutex::default(),
            native,
            power,
            direct_slots: Arc::new(tokio::sync::Semaphore::new(8)),
            active_sessions: std::sync::atomic::AtomicUsize::new(0),
            notifications_started: std::sync::atomic::AtomicBool::new(false),
            revocations_started: std::sync::atomic::AtomicBool::new(false),
        }
    }
    async fn initialize(&self, service: Option<&str>) -> Result<(), String> {
        let mut state = self.state.lock().await;
        if let Some(ready) = &state.ready {
            if service.is_some_and(|s| s.trim_end_matches('/') != ready.config.service) {
                return Err("phone.serviceAlreadyConfigured".into());
            }
            return Ok(());
        }
        let path = self.directory.join("config.json");
        let (config, secrets) = if path.exists() {
            let config: Config = serde_json::from_slice(
                &std::fs::read(&path).map_err(|_| "phone.configUnreadable")?,
            )
            .map_err(|_| "phone.configCorrupt")?;
            if service.is_some_and(|s| s.trim_end_matches('/') != config.service) {
                return Err("phone.serviceMismatch".into());
            }
            let id = config.host_id.clone();
            let secrets = tokio::task::spawn_blocking(move || {
                let entry = keyring::Entry::new("ai.owlfy.dogcodes.remote", &id)
                    .map_err(|_| "phone.keystoreUnavailable")?;
                let raw = entry.get_password().map_err(|_| "phone.identityLocked")?;
                serde_json::from_str::<Secrets>(&raw).map_err(|_| "phone.identityCorrupt")
            })
            .await
            .map_err(|_| "phone.keystoreReadFailed")??;
            (config, secrets)
        } else {
            let service = service
                .ok_or("phone.serviceNotConfigured")?
                .trim_end_matches('/')
                .to_owned();
            validate_service(&service)?;
            let key = dogcodes_endpoint::keypair().map_err(|_| "phone.identityGenerateFailed")?;
            let (config, secrets) =
                register_host(&service, hex::encode(key.public), hex::encode(key.private)).await?;
            save_registration(&self.directory, &config, &secrets).await?;
            (config, secrets)
        };
        validate_service(&config.service)?;
        let book = PairingBook::load(self.directory.join("devices.json"))
            .map_err(|_| "phone.pairingRecordUnavailable")?;
        state.ready = Some(Ready {
            config,
            secrets,
            book,
        });
        Ok(())
    }
    pub async fn status(&self) -> Value {
        let state = self.state.lock().await;
        json!({"service":state.ready.as_ref().map(|r|r.config.service.clone()),"configured":state.ready.is_some() || self.directory.join("config.json").exists(),"connected":state.listening,"error":state.error,"invitation":state.invitation,
            "devices":state.ready.as_ref().map(|r|r.book.grants()).unwrap_or_default()})
    }
    pub async fn call(
        self: &Arc<Self>,
        core: &Arc<Core>,
        control: &Arc<ServiceControl>,
        call: Value,
    ) -> Result<Value, String> {
        match call["type"].as_str().unwrap_or("status") {
            "status" => Ok(self.status().await),
            "enable" | "invite" => {
                let dialog = call["dialogId"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 128)
                    .ok_or("phone.dialogIdMissing")?
                    .to_owned();
                {
                    let state = self.state.lock().await;
                    if state.canceled_dialogs.contains(&dialog) {
                        return Err("phone.dialogClosedRetry".into());
                    }
                }
                self.initialize(call["service"].as_str()).await?;
                self.start_listener(core, control).await;
                if call["type"] == "enable" {
                    return Ok(self.status().await);
                }
                let mut state = self.state.lock().await;
                if state.canceled_dialogs.contains(&dialog) {
                    return Err("phone.dialogClosed".into());
                }
                let ready = state.ready.as_mut().ok_or("phone.identityUnavailable")?;
                let old_host = ready.config.host_id.clone();
                let result = ready
                    .invitation(
                        &self.directory,
                        self.active_sessions
                            .load(std::sync::atomic::Ordering::Acquire)
                            != 0,
                    )
                    .await;
                if ready.config.host_id != old_host {
                    // A new routing registration invalidates any old invitation.
                    ready.book.cancel_invitation();
                    state.invitation = None;
                    state.invitation_owner = None;
                    state.listening = false;
                }
                let grant = match result {
                    Ok(grant) => grant,
                    Err(error) => {
                        state.error = Some(error.clone());
                        return Err(error);
                    }
                };
                let ready = state.ready.as_mut().ok_or("phone.identityUnavailable")?;
                let id = grant["sessionId"]
                    .as_str()
                    .ok_or("phone.invitationInvalid")?
                    .to_owned();
                let expires = grant["expiresAt"]
                    .as_u64()
                    .ok_or("phone.invitationInvalid")?;
                let key = dogcodes_endpoint::keypair()
                    .map_err(|_| "phone.pairingCredentialGenerateFailed")?;
                let secret: [u8; 32] = key
                    .private
                    .try_into()
                    .map_err(|_| "phone.pairingCredentialInvalid")?;
                let context = serde_json::to_vec(&json!([
                    "dogcodes-pairing",
                    1,
                    ready.config.service,
                    ready.config.host_id,
                    id,
                    expires.to_string()
                ]))
                .map_err(|_| "phone.invitationCreateFailed")?;
                ready
                    .book
                    .issue(&id, secret, context, expires, now())
                    .map_err(failure)?;
                let qr = json!({"version":1,"service":ready.config.service,"hostId":ready.config.host_id,"hostKey":base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hex::decode(&ready.config.public_key).map_err(|_|"phone.hostKeyInvalid")?),"invitationId":id,"secret":base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret),"expiresAt":expires.to_string(),"phoneTicket":grant["phoneTicket"]});
                let qr = format!(
                    "dogcodes://pair#{}",
                    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
                        serde_json::to_vec(&qr).map_err(|_| "phone.invitationCreateFailed")?
                    )
                );
                state.invitation_owner = Some(dialog);
                state.error = None;
                state.invitation = Some(json!({"uri":qr,"expiresAt":expires,"sessionId":id}));
                let ticket = grant["hostTicket"]
                    .as_str()
                    .ok_or("phone.invitationInvalid")?
                    .to_owned();
                drop(state);
                self.spawn_connection(core, control, id, ticket, None);
                Ok(self.status().await)
            }
            "cancel_invitation" => {
                let dialog = call["dialogId"].as_str().ok_or("phone.dialogIdMissing")?;
                let mut state = self.state.lock().await;
                // Only the authenticated local UI can create dialog identities. Keep
                // tombstones for this daemon lifetime so a delayed IPC cannot reopen one.
                state.canceled_dialogs.insert(dialog.into());
                if state.invitation_owner.as_deref() == Some(dialog) {
                    if let Some(r) = &mut state.ready {
                        r.book.cancel_invitation();
                    }
                    state.invitation = None;
                    state.invitation_owner = None;
                }
                drop(state);
                Ok(self.status().await)
            }
            "revoke" => {
                let id = call["deviceId"].as_str().ok_or("phone.deviceIdMissing")?;
                self.revoke_device(id).await?;
                Ok(self.status().await)
            }
            _ => Err("phone.unknownOperation".into()),
        }
    }
    async fn revoke_device(&self, id: &str) -> Result<(), String> {
        let (config, secrets) = {
            let mut state = self.state.lock().await;
            let ready = state.ready.as_mut().ok_or("phone.notEnabled")?;
            ready.book.revoke(id).map_err(failure)?;
            (ready.config.clone(), ready.secrets.clone())
        };
        let _ = http(
            &config,
            &secrets,
            reqwest::Method::DELETE,
            &format!("devices/{id}"),
        )
        .await;
        Ok(())
    }
    async fn start_listener(self: &Arc<Self>, core: &Arc<Core>, control: &Arc<ServiceControl>) {
        self.start_notifications(core, Arc::downgrade(control));
        self.start_revocation_sync(Arc::downgrade(control));
        let mut state = self.state.lock().await;
        if state.running {
            return;
        }
        state.running = true;
        let (host, core, weak) = (self.clone(), core.clone(), Arc::downgrade(control));
        tokio::spawn(async move {
            loop {
                let credentials = {
                    let s = host.state.lock().await;
                    s.ready
                        .as_ref()
                        .map(|r| (r.config.clone(), r.secrets.clone()))
                };
                let Some((config, secrets)) = credentials else {
                    break;
                };
                if let Ok(mut ws) = socket(
                    &config.service,
                    &format!("/v1/hosts/{}/listen", config.host_id),
                    &secrets.token,
                )
                .await
                {
                    {
                        let mut state = host.state.lock().await;
                        if !current_registration(&state, &config) {
                            continue;
                        }
                        state.error = None;
                        state.listening = true;
                    }
                    // The service pings every 20 s. After sleep or a network
                    // change the old socket can stay half-open with no error,
                    // and the phone cannot reach this computer until it re-dials.
                    let mut probe = tokio::time::interval(LISTEN_PROBE);
                    let mut last_seen = tokio::time::Instant::now();
                    let mut clock = (std::time::SystemTime::now(), std::time::Instant::now());
                    loop {
                        let message = tokio::select! {
                            message = ws.next() => message,
                            _ = probe.tick() => {
                                let wall = clock.0.elapsed().unwrap_or_default();
                                let awake = clock.1.elapsed();
                                clock = (std::time::SystemTime::now(), std::time::Instant::now());
                                if listener_stale(last_seen.elapsed(), wall, awake) {
                                    break;
                                }
                                continue;
                            }
                        };
                        let Some(Ok(message)) = message else { break };
                        last_seen = tokio::time::Instant::now();
                        match message {
                            Message::Text(text) => {
                                if let Ok(v) = serde_json::from_str::<Value>(&text)
                                    && let (Some(id), Some(ticket), Some(device), Some(control)) = (
                                        v["sessionId"].as_str(),
                                        v["hostTicket"].as_str(),
                                        v["deviceId"].as_str(),
                                        weak.upgrade(),
                                    )
                                {
                                    host.spawn_connection(
                                        &core,
                                        &control,
                                        id.into(),
                                        ticket.into(),
                                        Some(device.into()),
                                    );
                                }
                            }
                            Message::Ping(v) => {
                                if ws.send(Message::Pong(v)).await.is_err() {
                                    break;
                                }
                            }
                            Message::Close(_) => break,
                            _ => {}
                        }
                    }
                } else {
                    let mut state = host.state.lock().await;
                    if current_registration(&state, &config) {
                        state.error = Some("phone.reconnecting".into());
                    }
                }
                {
                    let mut state = host.state.lock().await;
                    if current_registration(&state, &config) {
                        state.listening = false;
                    }
                }
                if weak.upgrade().is_none() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }
    fn spawn_connection(
        self: &Arc<Self>,
        core: &Arc<Core>,
        control: &Arc<ServiceControl>,
        id: String,
        ticket: String,
        device: Option<String>,
    ) {
        let (host, core, control) = (self.clone(), core.clone(), control.clone());
        tokio::spawn(async move {
            if host
                .connection(&core, &control, &id, &ticket, device.as_deref())
                .await
                .is_err()
            {
                let mut state = host.state.lock().await;
                if device.is_none()
                    && state
                        .invitation
                        .as_ref()
                        .is_some_and(|v| v["sessionId"] == id)
                {
                    state.error = Some("phone.unconnected".into());
                }
            }
        });
    }
    async fn connection(
        &self,
        core: &Arc<Core>,
        control: &Arc<ServiceControl>,
        id: &str,
        ticket: &str,
        device: Option<&str>,
    ) -> Result<(), String> {
        let (config, mut noise, mut candidate, first_wait) = {
            let state = self.state.lock().await;
            // A pairing QR stays valid for minutes and the phone joins only once
            // someone scans it; a reconnect is opened by the phone immediately.
            let first_wait = state
                .invitation
                .as_ref()
                .filter(|v| device.is_none() && v["sessionId"] == id)
                .and_then(|v| v["expiresAt"].as_u64())
                .map_or(HANDSHAKE_WAIT, |expires| {
                    Duration::from_secs(expires.saturating_sub(now()).clamp(15, 300))
                });
            let ready = state.ready.as_ref().ok_or("remote unavailable")?;
            let key: [u8; 32] = hex::decode(&ready.secrets.private_key)
                .map_err(|_| "invalid key")?
                .try_into()
                .map_err(|_| "invalid key")?;
            if let Some(device) = device {
                let grant = ready
                    .book
                    .grants()
                    .into_iter()
                    .find(|g| g.device_id == device && !g.revoked)
                    .ok_or("device revoked")?;
                let peer = hex::decode(grant.public_key)
                    .map_err(|_| "invalid pin")?
                    .try_into()
                    .map_err(|_| "invalid pin")?;
                let context =
                    serde_json::to_vec(&json!(["dogcodes-reconnect", 1, ready.config.host_id, id]))
                        .map_err(failure)?;
                (
                    ready.config.clone(),
                    Some(Session::new(false, &key, Some(peer), None, &context).map_err(failure)?),
                    None,
                    first_wait,
                )
            } else {
                let attempt = ready.book.begin(id, &key, now()).map_err(failure)?;
                (ready.config.clone(), None, Some(attempt), first_wait)
            }
        };
        let mut ws = socket(&config.service, &format!("/v1/relay/{id}"), ticket).await?;
        let session = match candidate.as_mut() {
            Some(a) => a.session(),
            None => noise.as_mut().ok_or("missing session")?,
        };
        session
            .read_handshake(&receive(&mut ws, first_wait).await?)
            .map_err(failure)?;
        ws.send(Message::Binary(
            session.write_handshake().map_err(failure)?.into(),
        ))
        .await
        .map_err(|_| "connection closed")?;
        session
            .read_handshake(&receive(&mut ws, HANDSHAKE_WAIT).await?)
            .map_err(failure)?;
        let peer = session.authenticated_peer().map_err(failure)?;
        let binding = hex::encode(session.binding().map_err(failure)?);
        let (lease, ack) = {
            let mut state = self.state.lock().await;
            let ready = state.ready.as_mut().ok_or("remote unavailable")?;
            let grant = if let Some(attempt) = &candidate {
                ready.book.complete(attempt, now()).map_err(failure)?
            } else {
                ready
                    .book
                    .check(
                        &ready
                            .book
                            .authorize(noise.as_ref().ok_or("missing session")?)
                            .map_err(failure)?,
                    )
                    .map_err(failure)?
                    .clone()
            };
            let active = match candidate.as_mut() {
                Some(a) => a.session(),
                None => noise.as_mut().ok_or("missing session")?,
            };
            let lease = ready.book.authorize(active).map_err(failure)?;
            let ack = if candidate.is_some() {
                let route = http_body(
                    &ready.config,
                    &ready.secrets,
                    reqwest::Method::POST,
                    &format!("devices/{}", grant.device_id),
                    Some(&json!({"invitationId":id})),
                )
                .await?;
                state.invitation = None;
                json!({"type":"paired","hostId":config.host_id,"hostName":host_name(),"invitationId":id,"phonePublicKey":hex::encode(peer),"hostPublicKey":config.public_key,"binding":binding,"grantRevision":grant.revision.to_string(),"routeToken":route["routeToken"]})
            } else {
                json!({"type":"connected","hostId":config.host_id,"hostName":host_name(),"binding":binding})
            };
            (lease, ack)
        };
        let session = match candidate.as_mut() {
            Some(a) => a.session(),
            None => noise.as_mut().ok_or("missing session")?,
        };
        send_json(&mut ws, session, &ack).await?;
        self.serve(
            core,
            control,
            Established {
                socket: ws,
                session,
                config: &config,
                lease,
                peer,
                video: None,
            },
        )
        .await
    }
    pub(super) fn has_active_sessions(&self) -> bool {
        self.active_sessions
            .load(std::sync::atomic::Ordering::Acquire)
            > 0
    }
    fn serve<'a>(
        &'a self,
        core: &'a Arc<Core>,
        control: &'a Arc<ServiceControl>,
        established: Established<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            struct Count<'a>(&'a std::sync::atomic::AtomicUsize);
            impl Drop for Count<'_> {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                }
            }
            let Established {
                socket: ws,
                session,
                config,
                lease,
                peer,
                video,
            } = established;
            let lease = Arc::new(lease);
            self.active_sessions
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            let _active = Count(&self.active_sessions);
            let actor = device_actor(&peer)?;
            let binding = hex::encode(session.binding().map_err(failure)?);
            // Binary messages (video access units) from the native worker;
            // bounded and refused when full, so a slow link drops frames
            // instead of buffering seconds of them.
            let (binary, binaries) = mpsc::channel::<(Value, Vec<u8>)>(8);
            let disconnect = native::Disconnect::authenticated(video, binary, peer);
            let previews = Arc::new(preview::Host::default());
            let (out, outgoing) = mpsc::channel::<Value>(64);
            let mut buffer = Vec::new();
            let permits = Arc::new(tokio::sync::Semaphore::new(16));
            let mut check = tokio::time::interval(Duration::from_millis(250));
            let mut subscriptions = workspace::Subscriptions::default();
            let noise = Arc::new(Mutex::new(session));
            let (mut reader, transport) = wire::split(ws);
            let (pong, pongs) = mpsc::channel(8);
            let (acknowledge, acknowledgements) = mpsc::channel(32);
            let mut writer = wire::Writer {
                transport,
                noise: noise.clone(),
                remote: self,
                lease: lease.clone(),
                connection: disconnect.0.clone(),
            };
            let read = async {
                loop {
                    tokio::select! {
                        _=check.tick()=>{let state=self.state.lock().await;state.ready.as_ref().ok_or("remote unavailable")?.book.check(&lease).map_err(|_|"device revoked")?;},
                        message=reader.next()=>{
                            let bytes=match message {Some(Ok(Message::Binary(bytes)))=>bytes,Some(Ok(Message::Ping(v)))=>{pong.try_send(Message::Pong(v)).map_err(|_|"ping queue full")?;continue;},_=>return Ok(())};
                            let plain=noise.lock().await.open(&bytes).map_err(failure)?;buffer.extend(plain);
                            while let Some(request)=take_json(&mut buffer)? {
                                {let state=self.state.lock().await;state.ready.as_ref().ok_or("remote unavailable")?.book.check(&lease).map_err(|_|"device revoked")?;}
                                if request["hostId"]!=config.host_id || request["version"]!=1{return Err("invalid request identity".into());}
                                if request["type"]=="fragment_ack" {
                                    acknowledge.try_send(wire::progress(request["acks"].clone())?).map_err(|_|"fragment acknowledgement queue full")?;
                                    continue;
                                }
                                let request_id=request["requestId"].as_str().ok_or("missing request id")?.to_owned();
                                if request_id.is_empty() || request_id.len()>128 {return Err("invalid request id".into());}

                                let method=request["method"].as_str().ok_or("missing method")?.to_owned();let args=request["params"].clone();
                                let (core,control,out,actor)=(core.clone(),control.clone(),out.clone(),actor.clone());
                                let (native,connection)=(self.native.clone(),disconnect.0.clone());
                                let (previews,lease)=(previews.clone(),lease.clone());
                                let binding=binding.clone();
                                if method=="transport_options" {
                                    out.try_send(response(&request_id,wire::configure(&connection,&args))).map_err(|_|"response queue full")?;
                                } else if method=="transport_status" {
                                    out.try_send(response(&request_id,reader.status().await)).map_err(|_|"response queue full")?;
                                } else if method=="unsubscribe" {
                                    let result=match args.as_str() {Some(id)=>Ok(json!({"unsubscribed":subscriptions.remove(id).await})),None=>Err("invalid subscription id".into())};
                                    out.try_send(response(&request_id,result)).map_err(|_|"response queue full")?;
                                } else if method=="subscribe_project" || method=="browser_watch" || workspace::STREAMS.contains(&method.as_str()) {
                                    let scope=if method=="subscribe_project" {format!("project:{}",args.get(1).map(Value::to_string).unwrap_or_default())} else if method=="browser_watch" { format!("browser:{args}") } else {format!("watch:{request_id}")};
                                    if let Err(error)=subscriptions.prepare(&request_id,&scope).await {out.try_send(response(&request_id,Err(error))).map_err(|_|"response queue full")?;continue;}
                                    let tx=out.clone();let id=request_id.clone();
                                    subscriptions.insert(request_id,scope,tokio::spawn(async move {
                                        let result=if method=="subscribe_project" {subscribe(&core,args,&tx,&id).await.map(|_|())} else if method=="browser_watch" {browser::subscribe(&core,args,&tx,&id).await} else {workspace::subscribe(&core,&control,&method,args,&tx,&id).await};
                                        if let Err(error)=result {let _=tx.send(response(&id,Err(error))).await;}
                                        // An error after the subscribe reply, or a closed event bus, would
                                        // otherwise end the stream silently; the phone resubscribes on this.
                                        // An explicit unsubscribe aborts the task first, so it never arrives.
                                        if method=="subscribe_project" || method=="phone_watch" {let _=tx.send(json!({"type":"subscription_ended","subscriptionId":id})).await;}
                                    }));
                                } else {
                                    let Ok(permit)=permits.clone().try_acquire_owned() else {out.try_send(response(&request_id,Err("too many in-flight requests".into()))).map_err(|_|"response queue full")?;continue;};
                                    tokio::spawn(async move {
                                        let _permit=permit;
                                        let _request=control.requests.read().await;
                                        // Recheck after waiting for service access: queued requests
                                        // must not begin effects after disconnect or grant revocation.
                                        if !connection.alive() {return;}
                                        let allowed={let state=control.remote.state.lock().await;state.ready.as_ref().is_some_and(|ready|ready.book.check(&lease).is_ok())};
                                        if !allowed {let _=out.send(response(&request_id,Err("device revoked".into()))).await;return;}
                                        let _computer_input = if method == "remote_desktop_input" { Some(core.begin_computer_use_manual_input().await) } else { None };
                                        let result=if method=="pairing_receipt" {control.remote.pairing_receipt(&lease,peer,&binding,args).await} else if method=="direct_open" {control.remote.open_direct(&core,&control,peer,args).await} else if preview::METHODS.contains(&method.as_str()) {previews.call(&core,&method,args).await} else if power::METHODS.contains(&method.as_str()) {control.remote.power.call(&method,args).await} else if native::METHODS.contains(&method.as_str()) {native.call(connection,&method,args).await} else {remote_call(&core,&control,&method,args,actor).await};
                                        let _=out.send(response(&request_id,result)).await;
                                    });
                                }
                            }
                        }
                    }
                }
            };
            let result = tokio::select! {result=read=>result,result=writer.run(outgoing,binaries,pongs,acknowledgements)=>result};
            drop(subscriptions);
            drop(disconnect);
            writer.transport.close().await;
            result
        })
    }
}
const MAX_SUBSCRIPTIONS: usize = 32;
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
mod browser;
mod business;
mod clipboard;
mod direct;
mod native;
mod notifications;
mod power;
mod preview;
mod recovery;
mod registration;
pub(super) use registration::register_route;
use registration::{current_registration, register_host, save_registration};
mod video;
pub(super) mod wire;
mod workspace;

/// Display name for nearby devices. Never used for identity or authorization.
pub(super) fn host_name() -> String {
    let name = sysinfo::System::host_name().unwrap_or_default();
    let name = name.trim();
    let name = name
        .len()
        .checked_sub(6)
        .filter(|&i| name.is_char_boundary(i) && name[i..].eq_ignore_ascii_case(".local"))
        .map_or(name, |i| name[..i].trim());
    if name.is_empty() {
        "Computer".into()
    } else {
        name.chars().take(64).collect()
    }
}

fn response(id: &str, result: Result<Value, String>) -> Value {
    let value = match result {
        Ok(value) => json!({"type":"response","requestId":id,"result":value}),
        Err(message) => json!({"type":"response","requestId":id,"error":{"message":message}}),
    };
    if serde_json::to_vec(&wire_json(&value)).map_or(true, |bytes| bytes.len() > MAX_FRAME_BYTES) {
        return json!({"type":"response","requestId":id,"error":{
            "code":"response_too_large","message":"phone.responseTooLarge"
        }});
    }
    value
}
pub(super) async fn remote_call(
    core: &Arc<Core>,
    control: &ServiceControl,
    method: &str,
    mut args: Value,
    actor: ActorRef,
) -> Result<Value, String> {
    if !matches!(actor, ActorRef::PairedDevice(_)) {
        return Err("paired device required".into());
    }
    if method == "remote_capabilities" {
        return Ok(workspace::capabilities());
    }
    if method == "terminal_input" {
        let owner = serde_json::to_string(&actor).map_err(failure)?;
        return control.terminals.input_operation(&owner, args).await;
    }
    if workspace::METHODS.contains(&method) {
        return workspace::call(core, control, method, args).await;
    }
    if business::METHODS.contains(&method) {
        return business::call(core, control, method, args, actor).await;
    }
    if let Some(envelope) = args.get_mut(0) {
        for field in ["expectedStreamVersion", "requestedAtSequence"] {
            parse_sequence(envelope.get_mut(field))?;
        }
        parse_sequence(envelope.pointer_mut("/payload/data/requestedAtSequence"))?;
    }
    if method == "invalidate_approval_response" {
        parse_sequence(args.get_mut(1))?;
    }
    match method {
        "bootstrap"
        | "agent_preferences"
        | "registered_executors"
        | "model_catalog_for_task"
        | "permission_catalog"
        | "timeline_snapshot"
        | "approval_receipt"
        | "invalidate_approval_response"
        | "pending_approvals" => dispatch(core, method, args).await,
        // Read-only quota status; a phone never forces a vendor refresh.
        "quota_snapshots_for" => {
            let (task, installation, _): (Option<String>, Option<String>, Value) =
                serde_json::from_value(args).map_err(failure)?;
            dispatch(core, method, json!([task, installation, false])).await
        }
        "submission_intents" => {
            let call: agent_protocol::submission::SubmissionIntentCall =
                serde_json::from_value(args).map_err(failure)?;
            if !matches!(
                call,
                C::Start { .. }
                    | C::GetStart { .. }
                    | C::Get { .. }
                    | C::List { .. }
                    | C::Continue { .. }
                    | C::Retire { .. }
            ) {
                return Err("remote method unavailable".into());
            }
            control.submissions.call_as(core, call, actor).await
        }
        "execute" | "command_receipt" | "prepare_approval_response" => {
            let (mut envelope,): (CommandEnvelope<CoreCommand>,) =
                serde_json::from_value(args).map_err(failure)?;
            if !matches!(
                envelope.payload,
                CoreCommand::RespondToApproval(_)
                    | CoreCommand::SteerTurn(_)
                    | CoreCommand::CancelTurn(_)
                    | CoreCommand::RenameTask(_)
                    | CoreCommand::DeleteTask(_)
                    | CoreCommand::SetHistoryPreferences(_)
            ) {
                return Err("remote command unavailable".into());
            }
            envelope.actor = actor;
            if method == "command_receipt" {
                serde_json::to_value(core.command_receipt(&envelope).await.map_err(failure)?)
                    .map_err(failure)
            } else if method == "prepare_approval_response" {
                serde_json::to_value(core.prepare_approval_response(&envelope).map_err(failure)?)
                    .map_err(failure)
            } else if matches!(&envelope.payload, CoreCommand::DeleteTask(_)) {
                super::execute_task_delete(core, control, envelope).await
            } else {
                serde_json::to_value(core.execute(envelope).await.map_err(failure)?)
                    .map_err(failure)
            }
        }
        _ => Err("remote method unavailable".into()),
    }
}
async fn subscribe(
    core: &Arc<Core>,
    mut args: Value,
    out: &mpsc::Sender<Value>,
    request_id: &str,
) -> Result<Value, String> {
    parse_sequence(args.get_mut(0))?;
    let (after, project): (u64, agent_domain::ProjectId) =
        serde_json::from_value(args).map_err(failure)?;
    let snapshot = core.bootstrap().await.map_err(failure)?;
    if !snapshot.projects.iter().any(|p| p.project_id == project) {
        return Err("project unavailable".into());
    }
    let mut tasks = snapshot
        .tasks
        .iter()
        .filter(|t| t.project_id == project)
        .map(|t| t.task_id.to_string())
        .collect();
    let mut subscription = core.subscribe(after).await.map_err(failure)?;
    let mut cursor = after;
    for event in std::mem::take(&mut subscription.replay) {
        cursor = event.sequence;
        if project_scoped(&event, &project, &mut tasks) {
            out.send(json!({"type":"event","event":event}))
                .await
                .map_err(|_| "connection closed")?;
        }
    }
    out.send(response(
        request_id,
        Ok(json!({"subscribed":true,"sequence":cursor,"subscriptionId":request_id})),
    ))
    .await
    .map_err(|_| "connection closed")?;
    loop {
        let mut replaying = false;
        let mut events = match subscription.live.recv().await {
            Ok(event) => vec![event],
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                replaying = true;
                core.sync_events(cursor, 1000).await.map_err(failure)?
            }
            Err(_) => return Ok(Value::Null),
        };
        loop {
            let count = events.len();
            for event in events {
                if event.sequence <= cursor {
                    continue;
                }
                cursor = event.sequence;
                if project_scoped(&event, &project, &mut tasks) {
                    out.send(json!({"type":"event","event":event}))
                        .await
                        .map_err(|_| "connection closed")?;
                }
            }
            if !replaying || count < 1000 {
                break;
            }
            events = core.sync_events(cursor, 1000).await.map_err(failure)?;
        }
    }
}
pub(super) fn device_actor(peer: &[u8; 32]) -> Result<ActorRef, String> {
    let hash = Sha256::digest(peer);
    let bytes: [u8; 16] = hash[..16].try_into().map_err(|_| "invalid identity")?;
    Ok(ActorRef::PairedDevice(
        agent_domain::DeviceId::parse(format!("dev_{}", ulid::Ulid::from_bytes(bytes)))
            .map_err(failure)?,
    ))
}
fn validate_service(service: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(service).map_err(|_| "phone.serviceAddressInvalid")?;
    if (url.scheme() != "https"
        && !(cfg!(debug_assertions) && url.scheme() == "http" && development_service_host(&url)))
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("phone.httpsRequired".into());
    }
    Ok(())
}
fn development_service_host(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host == "localhost" {
        return true;
    }
    match host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
        Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback(),
        Err(_) => false,
    }
}
async fn http(
    config: &Config,
    secrets: &Secrets,
    method: reqwest::Method,
    path: &str,
) -> Result<Value, String> {
    http_body(config, secrets, method, path, None).await
}
async fn http_body(
    config: &Config,
    secrets: &Secrets,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    decode_http(http_request(config, secrets, method, path, body).await?).await
}
async fn http_request(
    config: &Config,
    secrets: &Secrets,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<reqwest::Response, String> {
    let mut request = http_client(&config.service)?
        .request(
            method,
            format!("{}/v1/hosts/{}/{path}", config.service, config.host_id),
        )
        .bearer_auth(&secrets.token);
    if let Some(body) = body {
        request = request.json(body);
    }
    request
        .send()
        .await
        .map_err(|_| "phone.serviceUnreachable".into())
}
pub(super) async fn decode_http(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("phone.registrationExpired".into());
    }
    if !status.is_success() {
        return Err(user_text(
            "phone.httpError",
            &[&status.as_u16().to_string()],
        ));
    }
    if status == reqwest::StatusCode::NO_CONTENT {
        Ok(Value::Null)
    } else {
        response
            .json()
            .await
            .map_err(|_| "phone.serviceResponseInvalid".into())
    }
}
fn initialize_tls_provider() {
    // HTTP and WebRTC enable different rustls providers. Tungstenite's default
    // TLS connector needs an explicit process default when both are present.
    // Keep a provider already selected by another component.
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub(super) async fn socket(service: &str, path: &str, token: &str) -> Result<Socket, String> {
    initialize_tls_provider();
    let url = format!(
        "{}{path}",
        service
            .replacen("https://", "wss://", 1)
            .replacen("http://", "ws://", 1)
    );
    let mut request = url.into_client_request().map_err(|_| "invalid endpoint")?;
    request.headers_mut().insert(
        "Authorization",
        format!("Bearer {token}")
            .parse()
            .map_err(|_| "invalid credential")?,
    );
    tokio::time::timeout(Duration::from_secs(10), race_families(request))
        .await
        .map_err(|_| "connection timeout")?
        .map(|ws| Socket::Relay(Box::new(ws)))
}

/// Opens the WebSocket over IPv4 and IPv6 at once and keeps whichever
/// finishes TLS and the upgrade first. Resolver order puts IPv6 first, yet on
/// some networks IPv6 connects quickly and then crawls (seconds per round
/// trip), so racing only the TCP connect would still pick the slow path.
async fn race_families(
    request: tokio_tungstenite::tungstenite::handshake::client::Request,
) -> Result<WebSocket, String> {
    let uri = request.uri().clone();
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let addresses = match uri.host() {
        Some(host) => tokio::net::lookup_host(format!("{host}:{port}"))
            .await
            .map(Iterator::collect::<Vec<_>>)
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let first = |v6: bool| addresses.iter().copied().find(|a| a.is_ipv6() == v6);
    let attempts: Vec<_> = [first(false), first(true)]
        .into_iter()
        .flatten()
        .map(|address| {
            let request = request.clone();
            Box::pin(async move {
                let tcp = tokio::net::TcpStream::connect(address)
                    .await
                    .map_err(|_| "connection failed".to_owned())?;
                let _ = tcp.set_nodelay(true);
                tokio_tungstenite::client_async_tls(request, tcp)
                    .await
                    .map(|(ws, _)| ws)
                    .map_err(|_| "connection failed".to_owned())
            })
        })
        .collect();
    if attempts.is_empty() {
        // Unresolvable here; let the library report it the usual way.
        return connect_async(request)
            .await
            .map(|(ws, _)| ws)
            .map_err(|_| "connection failed".into());
    }
    // The loser is dropped, which closes its socket.
    futures_util::future::select_ok(attempts)
        .await
        .map(|(ws, _)| ws)
}
const HANDSHAKE_WAIT: Duration = Duration::from_secs(15);
const LISTEN_PROBE: Duration = Duration::from_secs(5);
/// More than two missed 20 s service pings.
const LISTEN_SILENCE: Duration = Duration::from_secs(45);
/// Wall time running ahead of awake time by this much means the Mac slept.
const LISTEN_SLEEP_GAP: Duration = Duration::from_secs(10);
/// Whether the listener socket must be re-dialed: the service has gone quiet,
/// or the computer slept, after which the old TCP connection is usually dead.
pub(super) fn listener_stale(silent: Duration, wall: Duration, awake: Duration) -> bool {
    silent > LISTEN_SILENCE || wall.saturating_sub(awake) > LISTEN_SLEEP_GAP
}

async fn receive(ws: &mut Socket, wait: Duration) -> Result<Vec<u8>, String> {
    tokio::time::timeout(wait, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Binary(v))) => return Ok(v.to_vec()),
                Some(Ok(Message::Ping(v))) => ws
                    .send(Message::Pong(v))
                    .await
                    .map_err(|_| "connection closed")?,
                _ => return Err("handshake interrupted".into()),
            }
        }
    })
    .await
    .map_err(|_| "handshake timeout")?
}
async fn send_json(ws: &mut Socket, noise: &mut Session, value: &Value) -> Result<(), String> {
    send_framed(ws, noise, &json_frame(value)?).await
}
fn json_frame(value: &Value) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(&wire_json(value)).map_err(failure)?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err("response too large".into());
    }
    let mut framed = u32::try_from(bytes.len())
        .map_err(failure)?
        .to_be_bytes()
        .to_vec();
    framed.extend(bytes);
    Ok(framed)
}

/// Marks a binary message in the length word. JSON messages never reach it
/// (they are capped at 8 MB), and a phone receives binary messages only for
/// streams it asked for, so older phones never see one.
const BINARY_FRAME: u32 = 0x8000_0000;
/// `[u32 length | BINARY_FRAME][u32 header length][header JSON][payload]`:
/// raw bytes beside a small JSON header, without base64's third more or a
/// JSON parse of the bytes.
fn binary_frame(header: &Value, payload: &[u8]) -> Result<Vec<u8>, String> {
    let header = serde_json::to_vec(&wire_json(header)).map_err(failure)?;
    let length = 4 + header.len() + payload.len();
    if length > MAX_FRAME_BYTES || header.len() > 64 * 1024 {
        return Err("binary message too large".into());
    }
    let mut framed = Vec::with_capacity(4 + length);
    framed.extend((u32::try_from(length).map_err(failure)? | BINARY_FRAME).to_be_bytes());
    framed.extend(u32::try_from(header.len()).map_err(failure)?.to_be_bytes());
    framed.extend(header);
    framed.extend(payload);
    Ok(framed)
}
async fn send_framed(ws: &mut Socket, noise: &mut Session, framed: &[u8]) -> Result<(), String> {
    for part in framed.chunks(dogcodes_remote_transport::PLAINTEXT_CHUNK) {
        let bytes = noise.seal(part).map_err(failure)?;
        tokio::time::timeout(
            Duration::from_secs(5),
            ws.send(Message::Binary(bytes.into())),
        )
        .await
        .map_err(|_| "slow consumer")?
        .map_err(|_| "connection closed")?;
    }
    Ok(())
}
fn take_json(buffer: &mut Vec<u8>) -> Result<Option<Value>, String> {
    if buffer.len() < 4 {
        return Ok(None);
    }
    let size = u32::from_be_bytes(buffer[..4].try_into().map_err(|_| "invalid frame")?) as usize;
    if size > MAX_FRAME_BYTES || size == 0 {
        return Err("invalid frame".into());
    }
    if buffer.len() < size + 4 {
        return Ok(None);
    }
    let value = serde_json::from_slice(&buffer[4..size + 4]).map_err(|_| "invalid JSON")?;
    buffer.drain(..size + 4);
    Ok(Some(value))
}

pub(super) fn restore(
    host: Arc<RemoteHost>,
    core: Arc<Core>,
    control: std::sync::Weak<ServiceControl>,
) {
    host.power.start(&core, control.clone());
    if host.directory.join("config.json").exists() {
        tokio::spawn(async move {
            match host.initialize(None).await {
                Ok(()) => {
                    if let Some(control) = control.upgrade() {
                        host.start_listener(&core, &control).await;
                    }
                }
                Err(message) => host.state.lock().await.error = Some(message),
            }
        });
    }
}

#[cfg(feature = "remote-acceptance")]
#[path = "remote_acceptance.rs"]
mod acceptance;

#[cfg(feature = "remote-acceptance")]
pub(super) async fn acceptance_run(service: String, directory: PathBuf) -> Result<(), String> {
    acceptance::run(service, directory).await
}

pub(super) fn http_client(service: &str) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none());
    if reqwest::Url::parse(service)
        .ok()
        .is_some_and(|url| development_service_host(&url))
    {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|_| "phone.connectionConfigFailed".into())
}

fn wire_json(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(wire_json).collect()),
        Value::Object(values) => Value::Object(
            values
                .iter()
                .map(|(key, value)| {
                    let value = if matches!(
                        key.as_str(),
                        "sequence"
                            | "lastSequence"
                            | "firstSequence"
                            | "streamVersion"
                            | "requestedAtSequence"
                            | "deletionSequence"
                            | "outputEnd"
                    ) && value.is_u64()
                    {
                        Value::String(value.as_u64().unwrap_or(0).to_string())
                    } else if matches!(key.as_str(), "payload" | "input") {
                        value.clone()
                    } else {
                        wire_json(value)
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn parse_sequence(value: Option<&mut Value>) -> Result<(), String> {
    if let Some(value) = value
        && let Some(raw) = value.as_str()
    {
        *value = json!(raw.parse::<u64>().map_err(|_| "invalid sequence")?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn websocket_tls_builder_supports_combined_http_and_webrtc_features() {
        initialize_tls_provider();
        let _ = rustls::ClientConfig::builder()
            .with_root_certificates(rustls::RootCertStore::empty())
            .with_no_client_auth();
    }

    #[test]
    fn online_registration_does_not_reuse_another_servers_credentials_or_grants() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        let original = json!({"service":"http://127.0.0.1:8787","hostId":"local-host","publicKey":"pinned-local-key"}).to_string();
        std::fs::write(&path, &original).unwrap();
        std::fs::write(directory.path().join("devices.json"), "local-pairing-book").unwrap();
        let host = RemoteHost::for_default_service(directory.path().to_owned());
        assert_eq!(
            host.directory,
            directory.path().join("services/global.dog.codes")
        );
        assert!(!host.directory.join("config.json").exists());
        assert!(!host.directory.join("devices.json").exists());
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
        assert_eq!(
            std::fs::read_to_string(directory.path().join("devices.json")).unwrap(),
            "local-pairing-book"
        );
    }

    #[test]
    fn existing_online_registration_and_unreadable_config_are_preserved() {
        for original in [
            json!({"service":"https://global.dog.codes","hostId":"online-host","publicKey":"pinned-online-key"}).to_string(),
            "unreadable configuration".into(),
        ] {
            let directory = tempfile::tempdir().unwrap();
            std::fs::write(directory.path().join("config.json"), original).unwrap();
            let host = RemoteHost::for_default_service(directory.path().to_owned());
            assert_eq!(host.directory, directory.path());
        }
    }
    #[test]
    fn wire_sequences_are_strings_and_user_payloads_are_preserved() {
        let original = json!({"sequence":u64::MAX,"task":{"streamVersion":u64::MAX},"payload":{"sequence":42},"input":{"prompt":"123"}});
        let wire = wire_json(&original);
        assert_eq!(wire["sequence"], u64::MAX.to_string());
        assert_eq!(wire["task"]["streamVersion"], u64::MAX.to_string());
        assert_eq!(wire["payload"], original["payload"]);
        assert_eq!(wire["input"], original["input"]);
    }
    #[tokio::test]
    async fn websocket_connects_over_whichever_family_answers() {
        // Only IPv4 listens; "localhost" also resolves to ::1, which must not
        // block or fail the connection.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.send(Message::Text("hello".into())).await.unwrap();
        });
        let request = format!("ws://localhost:{port}/v1/test")
            .into_client_request()
            .unwrap();
        let mut ws = race_families(request).await.unwrap();
        assert_eq!(
            ws.next().await.unwrap().unwrap(),
            Message::Text("hello".into())
        );
    }
    #[test]
    fn listener_redials_after_silence_or_sleep() {
        let s = Duration::from_secs;
        assert!(!listener_stale(s(25), s(5), s(5)));
        assert!(listener_stale(s(46), s(5), s(5)));
        assert!(listener_stale(s(1), s(600), s(5)));
        // A clock set backwards is not a sleep.
        assert!(!listener_stale(s(1), s(0), s(5)));
    }
    #[test]
    fn host_name_is_display_only_and_bounded() {
        let name = host_name();
        assert!(!name.is_empty() && name.chars().count() <= 64);
        assert!(!name.to_ascii_lowercase().ends_with(".local"));
    }
    #[test]
    fn binary_frames_carry_a_json_header_and_raw_bytes() {
        let framed = binary_frame(&json!({"type":"video","seq":7}), &[0, 0, 0, 1, 0x65]).unwrap();
        let word = u32::from_be_bytes(framed[..4].try_into().unwrap());
        assert_ne!(word & BINARY_FRAME, 0);
        assert_eq!((word & !BINARY_FRAME) as usize, framed.len() - 4);
        let header_len = u32::from_be_bytes(framed[4..8].try_into().unwrap()) as usize;
        let header: Value = serde_json::from_slice(&framed[8..8 + header_len]).unwrap();
        assert_eq!(header["seq"], 7);
        assert_eq!(&framed[8 + header_len..], &[0, 0, 0, 1, 0x65]);
        // A binary word is never mistaken for a JSON frame by the reader.
        let mut buffer = framed;
        assert!(take_json(&mut buffer).is_err());
        assert!(binary_frame(&json!({}), &vec![0; MAX_FRAME_BYTES]).is_err());
    }
    #[test]
    fn fragmented_message_reassembly_is_bounded() {
        let payload = serde_json::to_vec(&json!({"type":"fixture"})).unwrap();
        let mut bytes = u32::try_from(payload.len()).unwrap().to_be_bytes().to_vec();
        assert!(take_json(&mut bytes).unwrap().is_none());
        bytes.extend(payload);
        assert_eq!(take_json(&mut bytes).unwrap().unwrap()["type"], "fixture");
        assert!(bytes.is_empty());
        assert!(take_json(&mut (9_u32 * 1024 * 1024).to_be_bytes().to_vec()).is_err());
    }
    #[test]
    fn development_origins_allow_literal_lan_ips_but_not_public_http() {
        for service in [
            "http://192.168.1.161:8787",
            "http://10.0.0.2:8787",
            "http://172.16.0.2:8787",
            "http://127.0.0.1:8787",
            "http://[::1]:8787",
        ] {
            assert_eq!(validate_service(service).is_ok(), cfg!(debug_assertions));
        }
        for service in [
            "http://8.8.8.8:8787",
            "http://172.32.0.1:8787",
            "http://example.invalid",
            "http://192.168.1.161:8787/path",
            "http://user@192.168.1.161:8787",
            "http://192.168.1.161:8787?query=1",
        ] {
            assert!(validate_service(service).is_err());
        }
        assert!(validate_service("https://access.example.invalid").is_ok());
    }
    #[tokio::test]
    async fn closed_pairing_dialog_cannot_issue_a_late_invitation() {
        let directory = tempfile::tempdir().unwrap();
        let core = Arc::new(Core::new(Arc::new(
            agent_store::SqliteStore::open_in_memory().unwrap(),
        )));
        let control = Arc::new(ServiceControl::new(directory.path()));
        control
            .remote
            .call(
                &core,
                &control,
                json!({"type":"cancel_invitation","dialogId":"closed"}),
            )
            .await
            .unwrap();
        let result = control
            .remote
            .call(
                &core,
                &control,
                json!({"type":"invite","dialogId":"closed","service":"http://127.0.0.1:1"}),
            )
            .await;
        assert!(result.unwrap_err().contains("phone.dialogClosed"));
        assert!(control.remote.state.lock().await.ready.is_none());
        for i in 0..260 {
            control
                .remote
                .call(
                    &core,
                    &control,
                    json!({"type":"cancel_invitation","dialogId":format!("other-{i}")}),
                )
                .await
                .unwrap();
        }
        // Repeated ordinary opens/closes must not permanently disable new dialogs.
        let fresh = control
            .remote
            .call(&core, &control, json!({"type":"invite","dialogId":"fresh"}))
            .await;
        assert_eq!(fresh.unwrap_err(), "phone.serviceNotConfigured");
    }
    #[tokio::test]
    async fn paired_workflow_rpc_pins_the_answer_to_the_requesting_phone() {
        let directory = tempfile::tempdir().unwrap();
        let core = Arc::new(Core::new(Arc::new(
            agent_store::SqliteStore::open_in_memory().unwrap(),
        )));
        let control = ServiceControl::new(directory.path());
        let actor = ActorRef::PairedDevice(agent_domain::DeviceId::new());
        let request = agent_domain::CommandId::new();
        let send =
            json!({"type":"phone_ask","requestId":request,"text":"记住全局：示例项目使用合成数据"});
        let query = json!({"type":"phone_proposal","requestId":request});
        for _ in 0..2 {
            let ack = remote_call(&core, &control, "workflow", send.clone(), actor.clone())
                .await
                .unwrap();
            assert_eq!(ack["requestId"], json!(request));
        }
        let answer = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let response =
                    remote_call(&core, &control, "workflow", query.clone(), actor.clone())
                        .await
                        .unwrap();
                if response["pending"] != true {
                    break response;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(answer["saved"], true);
        assert!(answer["token"].is_null());
        let other = ActorRef::PairedDevice(agent_domain::DeviceId::new());
        assert!(
            remote_call(&core, &control, "workflow", query, other)
                .await
                .is_err()
        );
        let forged = json!({"type":"phone_proposal","requestId":request,"plan":{}});
        assert!(
            remote_call(&core, &control, "workflow", forged, actor)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn paired_workflow_rpc_uses_connection_identity_and_requires_version() {
        let directory = tempfile::tempdir().unwrap();
        let core = Arc::new(Core::new(Arc::new(
            agent_store::SqliteStore::open_in_memory().unwrap(),
        )));
        let control = ServiceControl::new(directory.path());
        let actor = ActorRef::PairedDevice(agent_domain::DeviceId::new());
        let list = json!({"type":"list"});
        assert!(
            remote_call(
                &core,
                &control,
                "workflow",
                list.clone(),
                ActorRef::LocalUser
            )
            .await
            .is_err()
        );
        assert_eq!(
            remote_call(&core, &control, "workflow", list, actor.clone())
                .await
                .unwrap(),
            json!([])
        );
        for bad in [
            json!({"type":"list","actor":"local_user"}),
            json!({"type":"control","id":agent_domain::WorkflowId::new(),"control":{"action":"retry","nodeId":"a"}}),
        ] {
            assert!(
                remote_call(&core, &control, "workflow", bad, actor.clone())
                    .await
                    .is_err()
            );
        }
        let id = agent_domain::MemoryId::new();
        remote_call(
            &core,
            &control,
            "workflow",
            json!({"type":"save_memory","kind":"note","text":"one","id":id,"version":0}),
            actor.clone(),
        )
        .await
        .unwrap();
        let memories = remote_call(
            &core,
            &control,
            "workflow",
            json!({"type":"memories"}),
            actor.clone(),
        )
        .await
        .unwrap();
        assert_eq!(memories[0]["author"], json!(actor));
        assert_eq!(memories[0]["version"], 1);
    }

    #[tokio::test]
    async fn remote_gateway_rejects_host_and_internal_commands() {
        let directory = tempfile::tempdir().unwrap();
        let core = Arc::new(Core::new(Arc::new(
            agent_store::SqliteStore::open_in_memory().unwrap(),
        )));
        let control = ServiceControl::new(directory.path());
        let actor = ActorRef::PairedDevice(agent_domain::DeviceId::new());
        assert!(
            remote_call(&core, &control, "scan_agent", Value::Null, actor.clone())
                .await
                .is_err()
        );
        let command = CommandEnvelope::local(CoreCommand::RegisterProject(
            agent_protocol::RegisterProject {
                target_id: None,
                project_id: agent_domain::ProjectId::new(),
                display_name: "blocked".into(),
                path: directory.path().to_string_lossy().into(),
                additional_directories: vec![],
            },
        ));
        assert!(
            remote_call(&core, &control, "execute", json!([command]), actor)
                .await
                .is_err()
        );
        assert!(core.bootstrap().await.unwrap().projects.is_empty());
    }
}
