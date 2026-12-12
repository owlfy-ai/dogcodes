use super::profiles::Profile;
use agent_runtime::{Pipe, SharedTarget, TargetCommand};
use futures::{FutureExt, SinkExt, StreamExt};
use process_scope::{OwnedChild, ProcessInput, ProcessOutput};
use serde_json::{Value, json};
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::Command,
    sync::OwnedSemaphorePermit,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

pub(super) const WIDTH: u32 = 1100;
pub(super) const HEIGHT: u32 = 740;
// A hidden CEF view can stop producing compositor frames. A 1px readback
// commits pending hit-test data without streaming a full screenshot.
fn compositor_probe() -> Value {
    json!({"clip":{"x":0,"y":0,"width":1,"height":1,"scale":1}})
}

const METADATA: &str =
    "({url: location.href, title: document.title, readyState: document.readyState})";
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
        .find(|path| super::runtime::runnable(path))
}

pub(super) struct Browser {
    cdp: Cdp,
    session: String,
    child: OwnedChild,
    mobile: bool,
    remote: bool,
    pointer: Option<(std::time::Instant, Value)>,
    appearance: String,
    size: (u32, u32),
    _temporary_profile: Option<tempfile::TempDir>,
    _persistent_profile: Option<Profile>,
    _permit: Arc<OwnedSemaphorePermit>,
    pub(super) runtime_lock: Option<std::fs::File>,
}

impl Browser {
    #[cfg(test)]
    pub(super) async fn start(
        permit: OwnedSemaphorePermit,
        profile: Option<PathBuf>,
    ) -> Result<Self, String> {
        Self::start_local(permit, profile, None).await
    }

    pub(super) async fn start_local(
        permit: OwnedSemaphorePermit,
        profile: Option<PathBuf>,
        runtime: Option<&super::runtime::BrowserRuntime>,
    ) -> Result<Self, String> {
        let (binary, lease) = match runtime {
            Some(runtime) => runtime.launch()?,
            None => (executable().ok_or("Browser component missing.")?, None),
        };
        let permit = Arc::new(permit);
        let mut browser =
            match Self::start_binary(permit.clone(), profile.clone(), binary.clone()).await {
                Ok(browser) => browser,
                Err(error) => {
                    let Some(runtime) = runtime.filter(|runtime| {
                        lease.is_none() && runtime.managed().is_some_and(|path| path != binary)
                    }) else {
                        return Err(error);
                    };
                    let (path, lock) = runtime.fallback()?;
                    let mut fallback = Self::start_binary(permit, profile, path).await?;
                    fallback.runtime_lock = lock;
                    return Ok(fallback);
                }
            };
        browser.runtime_lock = lease;
        Ok(browser)
    }

    pub(super) fn embedded(&self) -> bool {
        self.session == "dogcodes-cef"
    }

    pub(super) async fn start_embedded(
        permit: Arc<OwnedSemaphorePermit>,
        profile: Option<PathBuf>,
        path: PathBuf,
        parent: u64,
    ) -> Result<Self, String> {
        let (temp, persistent) = if let Some(path) = profile {
            (None, Some(Profile::claim(path).await?))
        } else {
            (Some(tempfile::tempdir().map_err(|e| e.to_string())?), None)
        };
        let directory = match (&temp, &persistent) {
            (Some(dir), _) => dir.path().to_owned(),
            (_, Some(profile)) => profile.path.join("cef"),
            _ => return Err("Missing profile".into()),
        };
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let mut command = Command::new(path);
        command
            .arg(directory)
            .arg(parent.to_string())
            .arg(if persistent.is_some() {
                "persistent"
            } else {
                "temporary"
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = OwnedChild::spawn_without_terminal(command).map_err(|e| e.to_string())?;
        let transport = pipe_transport(&mut child)?;
        let cdp = Cdp {
            transport,
            next_id: 0,
            navigation: None,
            navigation_error: None,
            connected: true,
            activity: super::activity::Activity::default(),
            cast: Cast::default(),
            events: super::diagnostics::Events::default(),
        };
        let mut browser = Self {
            cdp,
            session: "dogcodes-cef".into(),
            child,
            mobile: false,
            remote: false,
            pointer: None,
            appearance: String::new(),
            size: (0, 0),
            _temporary_profile: temp,
            _persistent_profile: persistent,
            _permit: permit,
            runtime_lock: None,
        };
        browser.enable_session("dogcodes-cef").await?;
        browser
            .call(
                "Runtime.addBinding",
                json!({
                    "name":"dogActivity", "executionContextName":"DogCodes.Input"
                }),
            )
            .await?;
        browser.call("Page.addScriptToEvaluateOnNewDocument", json!({
            "worldName":"DogCodes.Input", "source":include_str!("activity.js"), "runImmediately":true
        })).await?;
        browser
            .resize(WIDTH.into(), HEIGHT.into(), false, "")
            .await?;
        Ok(browser)
    }

    pub(super) async fn start_binary(
        permit: Arc<OwnedSemaphorePermit>,
        profile: Option<PathBuf>,
        binary: PathBuf,
    ) -> Result<Self, String> {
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
                "--site-per-process",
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
        let transport = pipe_transport(&mut child)?;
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
        Self::attach(Transport::Pipe { input, output, partial:Vec::new() }, child, None, None, Arc::new(permit)).await
            .map_err(|error| format!("Remote Chromium unavailable. Install Chrome or Chromium on the host and check its sandbox. {error}"))
    }

    pub(super) async fn remote_details(target: SharedTarget) -> Result<Value, String> {
        let mut command = TargetCommand::new(target, "/bin/sh");
        command
            .args(["-c", include_str!("chromium-host.sh"), "sh", "details"])
            .inherit("PATH")
            .inherit("HOME")
            .inherit("DOGCODES_CHROMIUM_PATH")
            .without_terminal()
            .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
        let child = command.spawn().map_err(|e| e.to_string())?;
        let output = tokio::time::timeout(Duration::from_secs(12), child.wait_with_output(8192))
            .await
            .map_err(|_| "Browser probe timed out.")?
            .map_err(|e| e.to_string())?;
        if output.status.code() == Some(127) {
            return Ok(json!({"remote":true,"available":false}));
        }
        if !output.status.success() {
            return Err("Remote browser probe failed.".into());
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut lines = text.lines();
        Ok(json!({"remote":true,"available":true,"path":lines.next(),"version":lines.next()}))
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
        permit: Arc<OwnedSemaphorePermit>,
    ) -> Result<Self, String> {
        let mut cdp = Cdp {
            transport,
            next_id: 0,
            navigation: None,
            navigation_error: None,
            connected: true,
            activity: super::activity::Activity::default(),
            cast: Cast::default(),
            events: super::diagnostics::Events::default(),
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
            remote: temporary.is_none() && persistent.is_none(),
            pointer: None,
            appearance: String::new(),
            size: (0, 0),
            _temporary_profile: temporary,
            _persistent_profile: persistent,
            _permit: permit,
            runtime_lock: None,
        };
        browser
            .resize(WIDTH.into(), HEIGHT.into(), false, "")
            .await?;
        browser.enable_session(&browser.session.clone()).await?;
        Ok(browser)
    }

    pub fn root(&self) -> String {
        self.session.clone()
    }
    pub fn events(&self) -> &super::diagnostics::Events {
        &self.cdp.events
    }
    pub async fn in_session(
        &mut self,
        session: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        self.cdp.send(Some(session), method, params).await
    }
    pub async fn enable_session(&mut self, session: &str) -> Result<(), String> {
        for method in ["Page.enable", "Runtime.enable", "Network.enable"] {
            self.in_session(session, method, json!({})).await?;
        }
        self.in_session(
            session,
            "Target.setAutoAttach",
            json!({"autoAttach":true,"waitForDebuggerOnStart":false,"flatten":true,
            "filter":[{"type":"iframe","exclude":false},{"exclude":true}]}),
        )
        .await?;
        Ok(())
    }
    pub async fn handle_dialog(
        &mut self,
        accept: bool,
        text: Option<String>,
    ) -> Result<Value, String> {
        let dialog = self.events().dialog.clone().ok_or("No pending dialog.")?;
        let mut params = json!({"accept":accept});
        if let Some(text) = text {
            params["promptText"] = json!(text);
        }
        self.in_session(
            dialog["session"].as_str().ok_or("Dialog closed.")?,
            "Page.handleJavaScriptDialog",
            params,
        )
        .await?;
        self.cdp.events.dialog = None;
        Ok(json!({"ok":true}))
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
        // Zero preserves the native display density in CEF. Headless targets
        // keep their existing 1x stream and screenshot sizes.
        let scale = u8::from(!self.embedded());
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width":size.0,"height":size.1,"deviceScaleFactor":scale,"mobile":mobile,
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

    #[cfg(all(test, target_os = "macos"))]
    pub(super) async fn test_external_click(&mut self) {
        // Simulate trusted events arriving outside an Agent dispatch.
        for event in ["mousePressed", "mouseReleased"] {
            self.cdp
                .write(
                    json!({"id":-11,"method":"Input.dispatchMouseEvent",
                "params":{"type":event,"x":50,"y":80,"button":"left","clickCount":1}}),
                    "Input.dispatchMouseEvent",
                )
                .await
                .unwrap();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.metadata().await.unwrap();
    }

    pub(super) fn activity(&mut self) -> &mut super::activity::Activity {
        &mut self.cdp.activity
    }

    pub(super) fn user_busy(&mut self) -> Result<bool, String> {
        self.cdp.drain_ready()?;
        Ok(self.cdp.activity.busy())
    }

    pub(super) fn connected(&self) -> bool {
        self.cdp.connected
    }

    pub(super) async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if method == "Input.dispatchMouseEvent" && params["type"] != "mouseWheel" {
            self.pointer = Some((
                std::time::Instant::now(),
                json!({"x":params["x"].as_f64().unwrap_or_default()/f64::from(self.size.0),"y":params["y"].as_f64().unwrap_or_default()/f64::from(self.size.1),"click":params["type"]!="mouseMoved"}),
            ));
        }
        self.cdp.send(Some(&self.session), method, params).await
    }

    pub fn clear_logs(&mut self) {
        self.cdp.events.console.clear();
        self.cdp.events.network.clear();
    }

    pub(super) async fn close(mut self) {
        if self.embedded() {
            let _ = self
                .cdp
                .write(json!({"id":0,"method":"Browser.close"}), "Browser.close")
                .await;
        } else {
            let _ = self.cdp.send(None, "Browser.close", json!({})).await;
        }
        if tokio::time::timeout(Duration::from_secs(4), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.terminate().await;
        }
    }

    // Manual navigation must not hold the page lock through DNS, response
    // headers or a compositor readback. The sidebar can place CEF immediately.
    pub(super) async fn begin_navigation(&mut self, url: &str) -> Result<(), String> {
        self.cdp.next_id += 1;
        let id = self.cdp.next_id;
        self.cdp
            .write(
                json!({"id":id,"method":"Page.navigate","params":{"url":url}}),
                "Page.navigate",
            )
            .await?;
        self.cdp.navigation = Some((id, url.to_owned(), std::time::Instant::now()));
        self.cdp.navigation_error = None;
        Ok(())
    }

    pub(super) fn pending_url(&mut self) -> Result<Option<&str>, String> {
        if self.cdp.navigation.is_some() {
            self.cdp.drain_ready()?;
        }
        if let Some(error) = self.cdp.navigation_error.take() {
            return Err(format!("Navigation failed: {error}"));
        }
        if self
            .cdp
            .navigation
            .as_ref()
            .is_some_and(|(_, _, start)| start.elapsed() > reply_timeout("Page.navigate"))
        {
            self.cdp.navigation = None;
            return Err("Navigation timed out.".into());
        }
        Ok(self.cdp.navigation.as_ref().map(|(_, url, _)| url.as_str()))
    }

    pub(super) async fn metadata(&mut self) -> Result<Value, String> {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression":METADATA,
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
                    if self.embedded() {
                        self.call("Page.captureScreenshot", compositor_probe())
                            .await?;
                    }
                    return Ok::<(), String>(());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .is_ok_and(|result| result.is_ok())
    }

    // ACK only while a viewer is requesting frames. Chromium limits unacknowledged
    // frames, so a hidden tab or a slow SSH link cannot build an unbounded queue.
    pub(super) async fn prepare_preview(&mut self, reset: bool) -> Result<(), String> {
        if self.remote {
            self.cdp.drain_ready()?;
        }
        let cast = &self.cdp.cast;
        let idle = cast
            .updated
            .is_some_and(|last| last.elapsed() > Duration::from_millis(800));
        let compact = !reset && !idle && (cast.compact || cast.large_frames >= 6);
        if (reset || compact != cast.compact) && cast.started {
            self.call("Page.stopScreencast", json!({})).await?;
            self.cdp.cast = Cast::default();
        }
        if !self.cdp.cast.started {
            self.cdp.cast.compact = compact;
            let quality = if compact { 60 } else { 80 };
            self.cdp.cast.started = self
                .call(
                    "Page.startScreencast",
                    json!({"format":"jpeg","quality":quality,"everyNthFrame":1}),
                )
                .await
                .is_ok();
        }
        for id in std::mem::take(&mut self.cdp.cast.pending) {
            // id 0 is reserved for ACKs. The next normal call drains their replies.
            let request = json!({"id":0,"sessionId":self.session,"method":"Page.screencastFrameAck","params":{"sessionId":id}});
            self.cdp.write(request, "Page.screencastFrameAck").await?;
        }
        Ok(())
    }

    pub(super) async fn preview_metadata(&mut self) -> Result<Value, String> {
        if !self.remote {
            return self.metadata().await;
        }
        // Pipeline bookkeeping over SSH. A round trip for the title or history
        // must not block frame consumption or hold the page lock during input.
        if self.cdp.cast.metadata.is_none() {
            let data = self.metadata().await?;
            self.cdp.cast.metadata = Some(data);
        }
        if self
            .cdp
            .cast
            .refresh
            .is_none_or(|time| time.elapsed() >= Duration::from_millis(300))
        {
            self.cdp.cast.refresh = Some(std::time::Instant::now());
            for (id, method, params) in [
                (
                    -1,
                    "Runtime.evaluate",
                    json!({"expression":METADATA,"returnByValue":true}),
                ),
                (-2, "Page.getNavigationHistory", json!({})),
            ] {
                self.cdp
                    .write(
                        json!({"id":id,"method":method,"sessionId":self.session,"params":params}),
                        method,
                    )
                    .await?;
            }
        }
        Ok(self.cdp.cast.metadata.clone().unwrap_or_default())
    }

    pub(super) async fn history_availability(&mut self, result: &mut Value) {
        if !self.remote
            && self
                .cdp
                .cast
                .history
                .is_none_or(|(last, _, _)| last.elapsed() > Duration::from_millis(300))
            && let Ok(history) = self.call("Page.getNavigationHistory", json!({})).await
        {
            self.cdp.cast.update_history(&history);
        }
        let cast = &self.cdp.cast;
        if let Some((_, back, forward)) = cast.history {
            result["canGoBack"] = json!(back);
            result["canGoForward"] = json!(forward);
        }
    }

    pub(super) async fn preview(
        &mut self,
        result: &mut Value,
        since: Option<u64>,
    ) -> Result<(), String> {
        self.history_availability(result).await;
        let cast = &self.cdp.cast;
        // Bootstrap immediately and recover from compositors which stop delivering frames.
        let interval = if cast.started {
            Duration::from_secs(2)
        } else {
            Duration::from_millis(80)
        };
        if cast.updated.is_none_or(|last| last.elapsed() >= interval) {
            let image = self.screenshot().await?;
            self.cdp.cast.update(image);
        }
        let cast = &self.cdp.cast;
        if let Some((created, pointer)) = &self.pointer
            && created.elapsed() < Duration::from_millis(650)
        {
            result["pointer"] = pointer.clone();
        }
        result["sequence"] = json!(cast.sequence);
        if since != Some(cast.sequence) {
            result["image"] = json!(cast.latest);
        }
        Ok(())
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

fn pipe_transport(child: &mut OwnedChild) -> Result<Transport, String> {
    let input = child.stdin.take().ok_or("Chromium has no input channel.")?;
    let output = child
        .stdout
        .take()
        .ok_or("Chromium has no output channel.")?;
    Ok(Transport::Pipe {
        input,
        output: BufReader::new(output),
        partial: Vec::new(),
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
        partial: Vec<u8>,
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
                Self::Pipe {
                    output, partial, ..
                } => {
                    // A nonblocking drain may stop halfway through a remote packet.
                    // Keep the prefix on the transport across cancellation.
                    (&mut *output)
                        .take(FRAME_LIMIT.saturating_sub(partial.len() as u64))
                        .read_until(0, partial)
                        .await
                        .ok()?;
                    if partial.pop()? != 0 {
                        return None;
                    }
                    let parsed = serde_json::from_slice(partial).ok();
                    partial.clear();
                    parsed
                }
            };
            if event.is_some() {
                return event;
            }
        }
    }
}

#[derive(Default)]
struct Cast {
    started: bool,
    compact: bool,
    large_frames: u8,
    metadata: Option<Value>,
    refresh: Option<std::time::Instant>,
    history: Option<(std::time::Instant, bool, bool)>,
    pending: Vec<Value>,
    latest: String,
    updated: Option<std::time::Instant>,
    sequence: u64,
}

impl Cast {
    fn update_history(&mut self, history: &Value) {
        let index = history["currentIndex"].as_u64().unwrap_or(0);
        let length = history["entries"].as_array().map_or(0, Vec::len);
        self.history = Some((
            std::time::Instant::now(),
            index > 0,
            index + 1 < length as u64,
        ));
    }

    fn update(&mut self, image: String) {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.updated = Some(std::time::Instant::now());
        if self.latest != image {
            self.large_frames = if image.len() > 160_000 {
                self.large_frames.saturating_add(1)
            } else {
                0
            };
            self.latest = image;
            self.sequence = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

struct Cdp {
    transport: Transport,
    next_id: u64,
    navigation: Option<(u64, String, std::time::Instant)>,
    navigation_error: Option<String>,
    connected: bool,
    activity: super::activity::Activity,
    cast: Cast,
    events: super::diagnostics::Events,
}

impl Cdp {
    fn observe(&mut self, reply: &mut Value) {
        if self
            .navigation
            .as_ref()
            .is_some_and(|(id, _, _)| reply["id"].as_u64() == Some(*id))
        {
            self.navigation = None;
            self.navigation_error = reply["error"]["message"]
                .as_str()
                .or_else(|| reply["result"]["errorText"].as_str())
                .filter(|message| *message != "net::ERR_ABORTED")
                .map(str::to_owned);
        }
        if reply["method"] == "Runtime.bindingCalled" && reply["params"]["name"] == "dogActivity" {
            let kind = reply["params"]["payload"].as_str().unwrap_or_default();
            self.activity.observe(kind);
            return;
        }
        if reply["method"] == "Runtime.executionContextsCleared" {
            self.activity.signal("blur");
        }
        match reply["id"].as_i64() {
            Some(-1) if reply["result"]["result"]["value"].is_object() => {
                self.cast.metadata = Some(reply["result"]["result"]["value"].take());
            }
            Some(-2) if reply["result"].is_object() => self.cast.update_history(&reply["result"]),
            _ => {}
        }
        if reply["method"] == "Page.screencastFrame" {
            let params = &mut reply["params"];
            self.cast.pending.push(params["sessionId"].take());
            if let Value::String(image) = params["data"].take() {
                self.cast.update(image);
            }
        } else if reply["method"].is_string() {
            self.events.observe(reply);
        }
    }

    // The page lock serializes CDP commands. Between commands only events,
    // ACK replies and expired requests can be waiting on the pipe.
    fn drain_ready(&mut self) -> Result<(), String> {
        for _ in 0..256 {
            match self.transport.read().now_or_never() {
                Some(Some(mut message)) => self.observe(&mut message),
                Some(None) => {
                    self.connected = false;
                    return Err("Chromium disconnected.".into());
                }
                None => break,
            }
        }
        Ok(())
    }

    async fn write(&mut self, mut request: Value, method: &str) -> Result<(), String> {
        // CEF's observer is already scoped to its top-level page. Child
        // frame sessions still carry real flattened session identifiers.
        if request["sessionId"] == "dogcodes-cef"
            && let Some(map) = request.as_object_mut()
        {
            map.remove("sessionId");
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
        Ok(())
    }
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
        let injected = match (method, params["type"].as_str().unwrap_or_default()) {
            ("Input.dispatchMouseEvent", "mousePressed") => "down",
            ("Input.dispatchMouseEvent", "mouseReleased") => "up",
            ("Input.dispatchMouseEvent", "mouseWheel") => "wheel",
            ("Input.dispatchKeyEvent", "keyDown" | "rawKeyDown") => "key",
            ("Input.insertText", _) => "edit",
            _ => "",
        };
        let embedded = session == Some("dogcodes-cef");
        if embedded && !injected.is_empty() {
            self.activity.expect_echo(injected);
            if injected == "key" {
                self.activity.expect_echo("edit");
            }
        }
        let mut request = json!({"id":id,"method":method,"params":params});
        if let Some(session) = session {
            request["sessionId"] = json!(session);
        }
        self.write(request, method).await?;
        if embedded && injected == "wheel" {
            self.write(
                json!({"id":-3,"method":"Page.captureScreenshot","params":compositor_probe()}),
                "Page.captureScreenshot",
            )
            .await?;
        }
        // Replies are matched by id, so a late one is skipped by the next request.
        let reply = tokio::time::timeout(reply_timeout(method), async {
            while let Some(mut reply) = self.transport.read().await {
                self.observe(&mut reply);
                if reply["method"]=="Page.javascriptDialogOpening" && method!="Page.handleJavaScriptDialog"{
                    return Some(json!({"error":{"message":"A browser dialog opened. Check browser_dialog before continuing."}}));
                }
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
