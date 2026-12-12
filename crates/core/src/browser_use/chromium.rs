use super::profiles::Profile;
use agent_runtime::{Pipe, SharedTarget, TargetCommand};
use futures::{SinkExt, StreamExt};
use process_scope::{OwnedChild, ProcessInput, ProcessOutput};
use serde_json::{Value, json};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::Command,
    sync::OwnedSemaphorePermit,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

pub(super) const WIDTH: u32 = 1100;
pub(super) const HEIGHT: u32 = 740;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a reply may take. Navigation waits for the server's response and
/// a heavy page can take a while to snapshot; a slow reply is not a dead browser.
fn reply_timeout(method: &str) -> Duration {
    match method {
        "Page.navigate" | "Page.reload" | "Page.navigateToHistoryEntry" => Duration::from_secs(30),
        // The first request waits for Chromium to start.
        "Target.getTargets" => Duration::from_secs(20),
        "Accessibility.getFullAXTree" | "Page.captureScreenshot" => Duration::from_secs(15),
        _ => REQUEST_TIMEOUT,
    }
}

pub(super) fn executable() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("DOGCODES_CHROMIUM_PATH") {
        candidates.push(path.into());
    }
    #[cfg(target_os = "macos")]
    for (bundle, executable) in [
        ("Google Chrome", "Google Chrome"),
        ("Chromium", "Chromium"),
        ("Microsoft Edge", "Microsoft Edge"),
        ("Brave Browser", "Brave Browser"),
    ] {
        let relative = format!("{bundle}.app/Contents/MacOS/{executable}");
        candidates.push(PathBuf::from("/Applications").join(&relative));
        if let Some(home) = std::env::var_os("HOME") {
            candidates.push(PathBuf::from(home).join("Applications").join(&relative));
        }
    }
    #[cfg(windows)]
    for directory in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(path) = std::env::var_os(directory) {
            let path = PathBuf::from(path);
            candidates.push(path.join("Google/Chrome/Application/chrome.exe"));
            candidates.push(path.join("Microsoft/Edge/Application/msedge.exe"));
            candidates.push(path.join("Chromium/Application/chrome.exe"));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            for name in [
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
                "microsoft-edge",
            ] {
                candidates.push(directory.join(name));
            }
        }
    }
    candidates
        .into_iter()
        .find(|path| path.is_absolute() && path.is_file())
}

pub(super) struct Browser {
    cdp: Cdp,
    session: String,
    child: OwnedChild,
    mobile: bool,
    appearance: String,
    size: (u32, u32),
    _temporary_profile: Option<tempfile::TempDir>,
    _persistent_profile: Option<Profile>,
    _permit: OwnedSemaphorePermit,
}

impl Browser {
    pub(super) async fn start(
        permit: OwnedSemaphorePermit,
        profile: Option<PathBuf>,
    ) -> Result<Self, String> {
        let binary = executable().ok_or("Install Chrome, Chromium, or Edge to use the browser.")?;
        let (temporary, persistent) = if let Some(path) = profile {
            (None, Some(Profile::claim(path).await?))
        } else {
            (
                Some(
                    tempfile::Builder::new()
                        .prefix("dogcodes-browser-")
                        .tempdir()
                        .map_err(|error| error.to_string())?,
                ),
                None,
            )
        };
        let profile_path = persistent
            .as_ref()
            .map(|profile| profile.path.as_path())
            .or_else(|| temporary.as_ref().map(tempfile::TempDir::path))
            .ok_or("Browser profile unavailable.")?;
        let mut command = local_command(&binary);
        let mut profile_arg = std::ffi::OsString::from("--user-data-dir=");
        profile_arg.push(profile_path);
        if persistent.is_none() {
            command.args(["--password-store=basic", "--use-mock-keychain"]);
        }
        command
            .arg(profile_arg)
            .args([
                "--headless",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-extensions",
            ])
            .args(DEBUGGING_ARGS)
            .arg("about:blank")
            .stderr(Stdio::null());
        let mut child = OwnedChild::spawn_without_terminal(command)
            .map_err(|error| format!("Could not start Chromium: {error}"))?;
        #[cfg(unix)]
        let transport = local_transport(&mut child)?;
        #[cfg(not(unix))]
        let transport = local_transport(&mut child, profile_path).await?;
        Self::attach(transport, child, temporary, persistent, permit).await
    }

    pub(super) async fn start_remote(
        target: SharedTarget,
        permit: OwnedSemaphorePermit,
    ) -> Result<Self, String> {
        let mut command = TargetCommand::new(target, "/bin/sh");
        command
            .args(["-c", include_str!("chromium-host.sh")])
            .inherit("PATH")
            .inherit("HOME")
            .inherit("TMPDIR")
            .inherit("DOGCODES_CHROMIUM_PATH")
            .without_terminal()
            .stdio(Pipe::Piped, Pipe::Piped, Pipe::Null);
        let mut child = command
            .spawn()
            .map_err(|error| format!("Could not start Chromium on the host: {error}"))?;
        let input = child
            .stdin
            .take()
            .ok_or("Remote browser has no input channel.")?;
        let output = BufReader::new(
            child
                .stdout
                .take()
                .ok_or("Remote browser has no output channel.")?,
        );
        Self::attach(Transport::Pipe { input, output }, child, None, None, permit).await
            .map_err(|error| format!("Remote Chromium unavailable. Install Chrome or Chromium on the host and check its sandbox. {error}"))
    }

    /// Whether the execution target has a Chromium the host script can start.
    pub(super) async fn available_on(target: SharedTarget) -> bool {
        let mut command = TargetCommand::new(target, "/bin/sh");
        command
            .args(["-c", include_str!("chromium-host.sh"), "sh", "probe"])
            .inherit("PATH")
            .inherit("HOME")
            .inherit("DOGCODES_CHROMIUM_PATH")
            .without_terminal()
            .stdio(Pipe::Null, Pipe::Null, Pipe::Null);
        let Ok(mut child) = command.spawn() else {
            return false;
        };
        matches!(
            tokio::time::timeout(Duration::from_secs(10), child.wait()).await,
            Ok(Ok(status)) if status.success()
        )
    }

    async fn attach(
        transport: Transport,
        child: OwnedChild,
        temporary: Option<tempfile::TempDir>,
        persistent: Option<Profile>,
        permit: OwnedSemaphorePermit,
    ) -> Result<Self, String> {
        let mut cdp = Cdp {
            transport,
            next_id: 0,
            connected: true,
        };
        let targets = cdp.send(None, "Target.getTargets", json!({})).await?;
        let target = targets["targetInfos"]
            .as_array()
            .and_then(|targets| targets.iter().find(|target| target["type"] == "page"))
            .and_then(|target| target["targetId"].as_str())
            .ok_or("Chromium did not create a page.")?;
        let attached = cdp
            .send(
                None,
                "Target.attachToTarget",
                json!({"targetId":target,"flatten":true}),
            )
            .await?;
        let session = attached["sessionId"]
            .as_str()
            .ok_or("Chromium could not attach to its page.")?
            .to_owned();
        let mut browser = Self {
            cdp,
            session,
            child,
            mobile: false,
            appearance: String::new(),
            size: (0, 0),
            _temporary_profile: temporary,
            _persistent_profile: persistent,
            _permit: permit,
        };
        browser
            .resize(WIDTH.into(), HEIGHT.into(), false, "")
            .await?;
        Ok(browser)
    }

    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    pub(super) async fn resize(
        &mut self,
        width: u64,
        height: u64,
        mobile: bool,
        appearance: &str,
    ) -> Result<bool, String> {
        let bounded = |value: u64, min: u32, max: u32| {
            u32::try_from(value).map_or(max, |value| value.clamp(min, max))
        };
        let size = (bounded(width, 260, 1600), bounded(height, 240, 1200));
        if !matches!(appearance, "light" | "dark" | "") {
            return Err("Invalid appearance.".into());
        }
        if self.size == size && self.mobile == mobile && self.appearance == appearance {
            return Ok(false);
        }
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width":size.0,"height":size.1,"deviceScaleFactor":1,"mobile":mobile,
            }),
        )
        .await?;
        self.call(
            "Emulation.setEmulatedMedia",
            json!({"features":[{"name":"prefers-color-scheme","value":appearance}]}),
        )
        .await?;
        self.mobile = mobile;
        appearance.clone_into(&mut self.appearance);
        self.size = size;
        Ok(true)
    }

    pub(super) fn connected(&self) -> bool {
        self.cdp.connected
    }

    pub(super) async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.cdp.send(Some(&self.session), method, params).await
    }

    pub(super) async fn close(mut self) {
        let _ = self.cdp.send(None, "Browser.close", json!({})).await;
        if tokio::time::timeout(Duration::from_secs(4), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.terminate().await;
        }
    }

    pub(super) async fn metadata(&mut self) -> Result<Value, String> {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression":"({url: location.href, title: document.title, readyState: document.readyState})",
                    "returnByValue":true,
                }),
            )
            .await?;
        Ok(result["result"]["value"].clone())
    }

    pub(super) async fn wait_for_document(&mut self, loader: &str) -> bool {
        tokio::time::timeout(Duration::from_secs(4), async {
            loop {
                let frame = self.call("Page.getFrameTree", json!({})).await?;
                if frame["frameTree"]["frame"]["loaderId"].as_str() == Some(loader)
                    && self
                        .metadata()
                        .await?
                        .get("readyState")
                        .and_then(Value::as_str)
                        .is_some_and(|state| state == "interactive" || state == "complete")
                {
                    return Ok::<(), String>(());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .is_ok_and(|result| result.is_ok())
    }

    pub(super) async fn screenshot(&mut self) -> Result<String, String> {
        let result = self
            .call(
                "Page.captureScreenshot",
                json!({"format":"jpeg","quality":72}),
            )
            .await?;
        result["data"]
            .as_str()
            .map(str::to_owned)
            .ok_or("Chromium did not return an image.".into())
    }
}

/// The `DevTools` protocol over a pipe on Unix: a debugging port on `127.0.0.1`
/// needs no credentials, so any local process could read the profile's
/// cookies through it. The shell only moves the pipe to fds 3 and 4.
#[cfg(unix)]
const DEBUGGING_ARGS: &[&str] = &["--remote-debugging-pipe"];
/// Windows has no fd 3/4 inheritance; the port stays on loopback.
#[cfg(not(unix))]
const DEBUGGING_ARGS: &[&str] = &[
    "--remote-debugging-address=127.0.0.1",
    "--remote-debugging-port=0",
];

#[cfg(unix)]
fn local_command(binary: &std::path::Path) -> Command {
    let mut command = Command::new("/bin/sh");
    command
        .args([
            "-c",
            r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null 2>/dev/null"#,
            "sh",
        ])
        .arg(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    command
}

#[cfg(not(unix))]
fn local_command(binary: &std::path::Path) -> Command {
    let mut command = Command::new(binary);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    command
}

#[cfg(unix)]
fn local_transport(child: &mut OwnedChild) -> Result<Transport, String> {
    let input = child.stdin.take().ok_or("Chromium has no input channel.")?;
    let output = child
        .stdout
        .take()
        .ok_or("Chromium has no output channel.")?;
    Ok(Transport::Pipe {
        input,
        output: BufReader::new(output),
    })
}

#[cfg(not(unix))]
async fn local_transport(
    child: &mut OwnedChild,
    profile: &std::path::Path,
) -> Result<Transport, String> {
    let endpoint_file = profile.join("DevToolsActivePort");
    let endpoint = tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            if let Ok(text) = tokio::fs::read_to_string(&endpoint_file).await {
                let mut lines = text.lines();
                if let (Some(port), Some(path)) = (lines.next(), lines.next())
                    && let Ok(port) = port.parse::<u16>()
                    && port != 0
                    && path.starts_with("/devtools/browser/")
                {
                    break format!("ws://127.0.0.1:{port}{path}");
                }
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    });
    let endpoint = tokio::select! {
        result = endpoint => result.map_err(|_| "Chromium did not start its browser session.")?,
        _ = child.wait() => return Err("Chromium exited while starting its browser session.".into()),
    };
    let (socket, _) =
        tokio::time::timeout(REQUEST_TIMEOUT, tokio_tungstenite::connect_async(endpoint))
            .await
            .map_err(|_| "Chromium connection timed out.")?
            .map_err(|error| error.to_string())?;
    Ok(Transport::Socket(Box::new(socket)))
}

enum Transport {
    #[cfg_attr(unix, allow(dead_code))]
    Socket(Box<WebSocketStream<MaybeTlsStream<TcpStream>>>),
    Pipe {
        input: ProcessInput,
        output: BufReader<ProcessOutput>,
    },
}

impl Transport {
    async fn send(&mut self, request: Value) -> Option<()> {
        let serialized = request.to_string();
        match self {
            Self::Socket(socket) => socket.send(Message::Text(serialized.into())).await.ok(),
            Self::Pipe { input, .. } => {
                let mut bytes = serialized.into_bytes();
                bytes.push(0);
                input.write_all(&bytes).await.ok()?;
                input.flush().await.ok()
            }
        }
    }

    async fn read(&mut self) -> Option<Value> {
        const FRAME_LIMIT: u64 = 12 * 1024 * 1024;
        loop {
            let event = match self {
                Self::Socket(socket) => match socket.next().await?.ok()? {
                    Message::Text(text) => serde_json::from_str(&text).ok(),
                    Message::Close(_) => return None,
                    _ => None,
                },
                Self::Pipe { output, .. } => {
                    let mut bytes = Vec::new();
                    (&mut *output)
                        .take(FRAME_LIMIT)
                        .read_until(0, &mut bytes)
                        .await
                        .ok()?;
                    if bytes.pop()? != 0 {
                        return None;
                    }
                    serde_json::from_slice(&bytes).ok()
                }
            };
            if event.is_some() {
                return event;
            }
        }
    }
}

struct Cdp {
    transport: Transport,
    next_id: u64,
    connected: bool,
}

impl Cdp {
    async fn send(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        if !self.connected {
            return Err("Chromium disconnected. Open a new page.".into());
        }
        self.next_id += 1;
        let id = self.next_id;
        let mut request = json!({"id":id,"method":method,"params":params});
        if let Some(session) = session {
            request["sessionId"] = json!(session);
        }
        // A write cut short would corrupt the stream, so only a failed or stuck
        // send ends the connection.
        let sent = tokio::time::timeout(REQUEST_TIMEOUT, self.transport.send(request)).await;
        if !matches!(sent, Ok(Some(()))) {
            self.connected = false;
            return Err(format!(
                "Chromium stopped responding to {method}. Open a new page."
            ));
        }
        // Replies are matched by id, so a late one is skipped by the next request.
        let reply = tokio::time::timeout(reply_timeout(method), async {
            while let Some(reply) = self.transport.read().await {
                if reply["id"].as_u64() == Some(id) {
                    return Some(reply);
                }
            }
            None
        })
        .await;
        match reply {
            Ok(Some(reply)) => {
                if let Some(message) = reply["error"]["message"].as_str() {
                    return Err(message.to_owned());
                }
                Ok(reply["result"].clone())
            }
            Ok(None) => {
                self.connected = false;
                Err(format!(
                    "Chromium stopped responding to {method}. Open a new page."
                ))
            }
            Err(_) => Err(format!(
                "Chromium is still working on {method}. Observe the page before retrying."
            )),
        }
    }
}
