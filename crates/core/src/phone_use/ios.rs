//! The Expo simulator helper handles the `SimulatorKit` input path used by T3.
//! Run its loopback-only mode and keep its discovery state private to this host connection.
//!
//! Its accessibility tree is complete on the home screen but nearly empty inside
//! many apps, so element snapshots of an app come from Callstack's `agent-device`,
//! which reads them through an `XCUITest` runner, as T3 does.
use super::{
    DeviceRef, Key, Orientation, Platform, Point, TouchPhase,
    driver::{Driver, GESTURE_STEPS, TAP_HOLD},
    ios_input::{Event, Input, receipt},
    quality::Quality,
};
use agent_runtime::{Pipe, create_target_directory, remove_target_directory};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    sync::Mutex,
    task::JoinHandle,
};

const PACKAGE: &str = "@expo/serve-sim@0.14.6";
const ENTRY: &str = "node_modules/@expo/serve-sim/dist/serve-sim.js";
const READER: &str = "agent-device@0.21.41";
const READER_ENTRY: &str = "node_modules/agent-device/bin/agent-device.mjs";
const READER_DIRECTORY: &str = ".dogcodes/phone-use/agent-device-0.21.41";

#[derive(Default)]
pub(super) struct Hid {
    helpers: Mutex<BTreeMap<String, Helper>>,
    setup: Mutex<()>,
    /// The app each simulator's element reader session is open on.
    readers: Mutex<BTreeMap<String, Option<String>>>,
    /// Admitted input sockets of local helpers, by simulator.
    inputs: Mutex<BTreeMap<String, Input>>,
}

struct Helper {
    quality: Quality,
    state: PathBuf,
    port: u16,
    worker: JoinHandle<()>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl Hid {
    fn prefix(driver: &Driver) -> Result<PathBuf, String> {
        driver
            .target
            .inherited("HOME")
            .map(|home| driver.join(Path::new(&home), ".dogcodes/phone-use/serve-sim-0.14.6"))
            .ok_or_else(|| "The device host has no home directory.".into())
    }

    #[cfg(test)]
    pub(super) fn entry_path(driver: &Driver) -> Result<PathBuf, String> {
        Self::entry(driver)
    }

    fn entry(driver: &Driver) -> Result<PathBuf, String> {
        if let Some(entry) = driver.target.inherited("DOGCODES_PHONE_IOS_TOOL_PATH") {
            return Ok(PathBuf::from(entry));
        }
        Ok(driver.join(&Self::prefix(driver)?, ENTRY))
    }

    fn reader(driver: &Driver) -> Result<(PathBuf, PathBuf), String> {
        let home = || {
            driver
                .target
                .inherited("HOME")
                .or_else(|| driver.target.inherited("USERPROFILE"))
                .map(|home| driver.join(Path::new(&home), READER_DIRECTORY))
                .ok_or_else(|| "The device host has no home directory.".to_owned())
        };
        let entry = match driver.target.inherited("DOGCODES_PHONE_IOS_READER_PATH") {
            Some(entry) => PathBuf::from(entry),
            None => driver.join(&home()?, READER_ENTRY),
        };
        let state = match driver.target.inherited("DOGCODES_PHONE_IOS_READER_STATE") {
            Some(state) => PathBuf::from(state),
            None => driver.join(&home()?, "state"),
        };
        Ok((entry, state))
    }

    fn reader_session(driver: &Driver, id: &str) -> Result<(PathBuf, PathBuf), String> {
        use sha2::{Digest, Sha256};
        let (entry, base) = Self::reader(driver)?;
        Ok((
            entry,
            driver.join(&base, &format!("{:x}", Sha256::digest(id.as_bytes()))),
        ))
    }

    async fn install(driver: &Driver, prefix: &Path, package: &str) -> Result<(), String> {
        let mut command = driver.command("npm");
        command
            .args([
                "install",
                "--no-audit",
                "--no-fund",
                "--ignore-scripts",
                "--prefix",
            ])
            .arg(prefix)
            .arg(package);
        driver
            .run_with_deadline(&mut command, Duration::from_secs(150))
            .await
            .map(drop)
    }

    pub(super) async fn tools(&self, driver: &Driver) -> Result<Value, String> {
        async fn version(
            driver: &Driver,
            name: impl AsRef<std::ffi::OsStr>,
            args: &[&str],
        ) -> Option<String> {
            let bytes = driver.run(name, args).await.ok()?;
            String::from_utf8_lossy(&bytes)
                .lines()
                .next()
                .map(|s| s.chars().take(100).collect())
        }
        let reader = Self::reader(driver)?.0;
        let reader_args = [reader.to_str().ok_or("Invalid tool path.")?, "--version"];
        let (node, adb, ffmpeg, installed) = tokio::join!(
            version(driver, "node", &["--version"]),
            async { version(driver, driver.adb_program().await.ok()?, &["version"]).await },
            version(driver, "ffmpeg", &["-version"]),
            version(driver, "node", &reader_args)
        );
        let mut tools = json!({"Node.js ≥22.12":node,"adb":adb,"FFmpeg":ffmpeg,(READER):installed});
        if let Ok(entry) = Self::entry(driver)
            && let Some(path) = entry.to_str()
        {
            tools[PACKAGE] = json!(version(driver, "node", &[path, "--version"]).await);
        }
        Ok(tools)
    }

    pub(super) async fn setup_reader(&self, driver: &Driver) -> Result<(), String> {
        let _lock = self.setup.lock().await;
        if driver
            .target
            .inherited("DOGCODES_PHONE_IOS_READER_PATH")
            .is_some()
        {
            return Err("Update your configured agent-device installation.".into());
        }
        let home = driver
            .target
            .inherited("HOME")
            .or_else(|| driver.target.inherited("USERPROFILE"))
            .ok_or("No home directory.")?;
        Self::install(
            driver,
            &driver.join(Path::new(&home), READER_DIRECTORY),
            READER,
        )
        .await?;
        let entry = Self::reader(driver)?.0;
        let actual = driver
            .run(
                "node",
                &[entry.to_str().ok_or("Invalid tool path.")?, "--version"],
            )
            .await?;
        if !String::from_utf8_lossy(&actual).contains("0.21.41") {
            return Err("Unexpected agent-device version.".into());
        }
        Ok(())
    }

    pub(super) async fn setup(&self, driver: &Driver) -> Result<(), String> {
        let _setup = self.setup.lock().await;
        // The element reader needs Node.js 22.12; without it snapshots fall back to
        // the input helper's tree, so input setup does not depend on it.
        if let Ok((entry, _)) = Self::reader(driver)
            && let Some(path) = entry.to_str()
            && driver.run("node", &[path, "--version"]).await.is_err()
            && driver
                .target
                .inherited("DOGCODES_PHONE_IOS_READER_PATH")
                .is_none()
            && let Some(home) = driver.target.inherited("HOME")
        {
            let _ = Self::install(
                driver,
                &driver.join(Path::new(&home), READER_DIRECTORY),
                READER,
            )
            .await;
        }
        let prefix = Self::prefix(driver)?;
        let entry = Self::entry(driver)?;
        if driver
            .run(
                "node",
                &[entry.to_str().ok_or("Invalid tool path.")?, "--version"],
            )
            .await
            .is_ok()
        {
            return Ok(());
        }
        if driver
            .target
            .inherited("DOGCODES_PHONE_IOS_TOOL_PATH")
            .is_some()
        {
            return Err("The configured iOS tool is unavailable.".into());
        }
        Self::install(driver, &prefix, PACKAGE).await?;
        driver
            .run(
                "node",
                &[entry.to_str().ok_or("Invalid tool path.")?, "--version"],
            )
            .await?;
        Ok(())
    }

    fn command(driver: &Driver, state: &Path) -> Result<agent_runtime::TargetCommand, String> {
        let mut command = driver.command("node");
        command.arg(Self::entry(driver)?).env("TMPDIR", state);
        Ok(command)
    }

    async fn start(&self, driver: &Driver, id: &str) -> Result<(PathBuf, u16), String> {
        self.ensure_helper(driver, id, None).await
    }

    pub(super) fn running(&self, id: &str) -> bool {
        self.helpers.try_lock().is_ok_and(|helpers| {
            helpers
                .get(id)
                .is_some_and(|helper| !helper.worker.is_finished())
        })
    }

    pub(super) async fn video_port(
        &self,
        driver: &Driver,
        id: &str,
        quality: Quality,
    ) -> Result<u16, String> {
        self.ensure_helper(driver, id, Some(quality))
            .await
            .map(|(_, port)| port)
    }

    async fn ensure_helper(
        &self,
        driver: &Driver,
        id: &str,
        requested: Option<Quality>,
    ) -> Result<(PathBuf, u16), String> {
        let mut helpers = self.helpers.lock().await;
        if let Some(helper) = helpers.get(id).filter(|helper| {
            !helper.worker.is_finished() && requested.is_none_or(|q| q == helper.quality)
        }) {
            return Ok((helper.state.clone(), helper.port));
        }
        let quality = match requested {
            Some(quality) => quality,
            None => driver.link.current(driver).await,
        };
        if let Some(old) = helpers.remove(id) {
            old.worker.abort();
            let _ = remove_target_directory(&driver.target, &old.state).await;
        }
        let state = create_target_directory(&driver.target)
            .await
            .map_err(|e| e.to_string())?;
        let start = async {
            let mut command = Self::command(driver, &state)?;
            // The pinned CLI normally launches this worker after installing optional
            // capabilities. Streaming and HID only need the worker itself.
            if driver
                .target
                .inherited("DOGCODES_PHONE_IOS_TOOL_PATH")
                .is_none()
            {
                command.env("SERVE_SIM_STREAM_HELPER", "1");
            } else {
                command.arg("--no-preview");
            }
            let (rate, fps, edge) = quality.settings();
            if quality != Quality::Local {
                command.args(["--video-bitrate", rate, "--video-fps", fps]);
            }
            command
                .args([
                    "--host",
                    "127.0.0.1",
                    "--port",
                    "3100",
                    "--mjpeg-fps",
                    "30",
                    "--max-dimension",
                    if quality == Quality::Local {
                        "1600"
                    } else {
                        edge
                    },
                    "-q",
                    id,
                ])
                .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
            let mut child = command.spawn().map_err(|e| e.to_string())?;
            let stdout = child.stdout.take().ok_or("No simulator startup output.")?;
            let mut lines = BufReader::new(stdout.take(16384)).lines();
            let port = tokio::time::timeout(Duration::from_secs(25), async {
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(value) = serde_json::from_str::<Value>(&line)
                        && value["device"] == id
                        && let Some(port) =
                            value["port"].as_u64().and_then(|p| u16::try_from(p).ok())
                        && port != 0
                    {
                        return Some(port);
                    }
                }
                None
            })
            .await
            .ok()
            .flatten()
            .ok_or("iOS input isn't ready. Set up the iOS controls on this device host.")?;
            Ok::<_, String>((
                port,
                tokio::spawn(async move {
                    let _stdout = lines;
                    let _ = child.wait().await;
                }),
            ))
        }
        .await;
        match start {
            Ok((port, worker)) => {
                helpers.insert(
                    id.into(),
                    Helper {
                        quality,
                        state: state.clone(),
                        port,
                        worker,
                    },
                );
                Ok((state, port))
            }
            Err(error) => {
                let _ = remove_target_directory(&driver.target, &state).await;
                Err(error)
            }
        }
    }

    pub(super) async fn close(&self, driver: &Driver, id: &str) {
        self.inputs.lock().await.remove(id);
        if let Some(helper) = self.helpers.lock().await.remove(id) {
            helper.worker.abort();
            let _ = remove_target_directory(&driver.target, &helper.state).await;
        }
        let mut readers = self.readers.lock().await;
        if readers.remove(id).is_some()
            && let Ok((entry, state)) = Self::reader_session(driver, id)
        {
            // `close` would quit the user's app; stopping the daemon only ends its sessions
            // and the XCUITest runner.
            let mut command = driver.command("node");
            command
                .arg(entry)
                .args(["daemon", "stop", "--clean", "--state-dir"])
                .arg(state);
            let _ = driver
                .run_with_deadline(&mut command, Duration::from_secs(20))
                .await;
        }
    }

    async fn read(driver: &Driver, id: &str, args: &[&str]) -> Result<Value, String> {
        Self::invoke_reader(driver, Platform::Ios, id, args).await
    }

    async fn invoke_reader(
        driver: &Driver,
        platform: Platform,
        id: &str,
        args: &[&str],
    ) -> Result<Value, String> {
        let (entry, state) = Self::reader_session(driver, id)?;
        let (platform, selector) = match platform {
            Platform::Ios => ("ios", "--udid"),
            Platform::Android => ("android", "--serial"),
        };
        let mut command = driver.command("node");
        command
            .arg(entry)
            .args(["--json", "--platform", platform, selector, id, "--session"])
            .arg(format!("dogcodes-{id}"))
            .arg("--state-dir")
            .arg(state)
            .args(args);
        // Failures are reported as JSON on stdout with a non-zero status.
        let child = driver
            .target
            .spawn(command.request().clone())
            .map_err(|e| e.to_string())?;
        let output = child
            .wait_with_output(16 * 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let value: Value = serde_json::from_slice(&output.stdout).map_err(|_| {
            let error = String::from_utf8_lossy(&output.stderr);
            if error.contains("Cannot find module") {
                "Set up iOS input on this device host to read app elements.".to_owned()
            } else {
                "The element reader is unavailable on this device host.".to_owned()
            }
        })?;
        if value["success"] == true {
            Ok(value["data"].clone())
        } else {
            Err(value["error"]["message"]
                .as_str()
                .unwrap_or("The element reader failed.")
                .chars()
                .take(600)
                .collect())
        }
    }

    pub(super) async fn interact(
        &self,
        driver: &Driver,
        device: &DeviceRef,
        args: &[&str],
    ) -> Result<(), String> {
        let mut readers = self.readers.lock().await;
        let id = match device.platform {
            Platform::Ios => device.ios_id()?,
            Platform::Android => device.android_id()?,
        };
        let ime =
            device.platform == Platform::Android && matches!(args.first(), Some(&"fill" | &"type"));
        let mode = readers.get(id).and_then(Option::as_deref);
        if mode.is_none() || (ime && mode != Some("ime")) {
            if device.platform == Platform::Ios {
                return Err("Prepare the inspector for the foreground app first.".into());
            }
            let (entry, _) = Self::reader(driver)?;
            if driver
                .run(
                    "node",
                    &[entry.to_str().ok_or("Invalid reader path.")?, "--version"],
                )
                .await
                .is_err()
            {
                if driver
                    .target
                    .inherited("DOGCODES_PHONE_IOS_READER_PATH")
                    .is_some()
                {
                    return Err("Configured device automation helper is unavailable.".into());
                }
                let home = driver
                    .target
                    .inherited("HOME")
                    .or_else(|| driver.target.inherited("USERPROFILE"))
                    .ok_or("No home directory for device automation.")?;
                Self::install(
                    driver,
                    &driver.join(Path::new(&home), READER_DIRECTORY),
                    READER,
                )
                .await?;
            }
            readers.insert(id.to_owned(), None);
            let open: &[&str] = if ime {
                &["open", "--test-ime"]
            } else {
                &["open"]
            };
            Self::invoke_reader(driver, device.platform, id, open).await?;
            readers.insert(
                id.to_owned(),
                Some(if ime { "ime".into() } else { String::new() }),
            );
        }
        drop(readers);
        tokio::time::timeout(
            Duration::from_secs(45),
            Self::invoke_reader(driver, device.platform, id, args),
        )
        .await
        .map_err(|_| "Device action timed out.")??;
        Ok(())
    }

    /// Open the reader only through an explicit, device-authorized write.
    pub(super) async fn prepare_inspector(
        &self,
        driver: &Driver,
        id: &str,
        app: &str,
    ) -> Result<(), String> {
        let mut readers = self.readers.lock().await;
        // Track the reader even if the command is interrupted after starting its daemon.
        readers.insert(id.to_owned(), None);
        // Stay below the MCP proxy deadline even during the first runner build.
        tokio::time::timeout(Duration::from_secs(135), async {
            Self::read(driver, id, &["open", app]).await?;
            // The normal snapshot can start the runner and activate its app.
            // Warm it here so later reads can require observation without activation.
            Self::read(driver, id, &["snapshot", "-i"]).await
        })
        .await
        .map_err(|_| "Preparing the app inspector timed out.")??;
        readers.insert(id.to_owned(), Some(app.to_owned()));
        Ok(())
    }

    pub(super) async fn snapshot(
        &self,
        driver: &Driver,
        id: &str,
        app: &str,
    ) -> Result<Value, String> {
        let readers = self.readers.lock().await;
        if readers.get(id).and_then(Option::as_deref) != Some(app) {
            return Err(
                "Prepare the inspector for this app before inspecting its full tree.".into(),
            );
        }
        tokio::time::timeout(
            Duration::from_mins(1),
            Self::read(driver, id, &["snapshot", "--observe-only"]),
        )
        .await
        .map_err(|_| "Reading the app's elements timed out.".to_owned())?
    }

    /// Deliver events over the helper's persistent input socket. `None` when this
    /// process cannot reach the helper directly; callers then use the CLI.
    async fn deliver(
        &self,
        driver: &Driver,
        id: &str,
        events: Vec<Event>,
        confirm: bool,
    ) -> Option<Result<(), String>> {
        if !driver.target.is_local() {
            return None;
        }
        let port = match self.start(driver, id).await {
            Ok((_, port)) => port,
            Err(error) => return Some(Err(error)),
        };
        let pending = {
            let mut inputs = self.inputs.lock().await;
            if !inputs
                .get(id)
                .is_some_and(|input| input.port == port && input.alive())
            {
                inputs.remove(id);
                inputs.insert(id.to_owned(), Input::connect(port, id).await.ok()?);
            }
            match inputs[id].send(events, confirm) {
                Ok(pending) => pending,
                Err(error) => {
                    inputs.remove(id);
                    return Some(Err(error));
                }
            }
        };
        Some(receipt(pending).await)
    }

    /// One phase of a touch that follows the user's pointer; `None` without a local helper.
    pub(super) async fn touch(
        &self,
        driver: &Driver,
        id: &str,
        phase: TouchPhase,
        point: Point,
    ) -> Option<Result<(), String>> {
        let (name, confirm) = match phase {
            TouchPhase::Begin => ("begin", false),
            TouchPhase::Move => ("move", false),
            TouchPhase::End => ("end", true),
        };
        let event = Event::touch(name, point.x, point.y, Duration::ZERO);
        self.deliver(driver, id, vec![event], confirm).await
    }

    async fn send(&self, driver: &Driver, id: &str, args: &[&str]) -> Result<(), String> {
        let (state, _) = self.start(driver, id).await?;
        let mut command = Self::command(driver, &state)?;
        command.args(args).args(["-d", id, "-q"]);
        driver.run_input(&mut command).await?;
        Ok(())
    }

    pub(super) async fn gesture(
        &self,
        driver: &Driver,
        id: &str,
        start: Point,
        end: Point,
        screen: (u32, u32),
        duration_ms: u16,
    ) -> Result<(), String> {
        let (x, y) = start.pixels(screen);
        let (ex, ey) = end.pixels(screen);
        if x.abs_diff(ex) <= 6 && y.abs_diff(ey) <= 6 {
            let events = vec![
                Event::touch("begin", start.x, start.y, Duration::ZERO),
                Event::touch("end", start.x, start.y, TAP_HOLD),
            ];
            if let Some(result) = self.deliver(driver, id, events, true).await {
                return result;
            }
            return self
                .send(
                    driver,
                    id,
                    &["tap", &start.x.to_string(), &start.y.to_string()],
                )
                .await;
        }
        let edge = if start.x < 0.02 && end.x > start.x {
            1
        } else if start.y < 0.02 && end.y > start.y {
            2
        } else if start.y > 0.98 && end.y < start.y {
            3
        } else if start.x > 0.98 && end.x < start.x {
            4
        } else {
            0
        };
        let mut events = vec![json!({"type":"begin","x":start.x,"y":start.y,"edge":edge})];
        for step in 1..=GESTURE_STEPS {
            let ratio = f64::from(step) / f64::from(GESTURE_STEPS);
            events.push(json!({"type":"move","x":start.x+(end.x-start.x)*ratio,"y":start.y+(end.y-start.y)*ratio}));
        }
        events.push(json!({"type":"end","x":end.x,"y":end.y}));
        // Spread the moves over the requested duration; the CLI spaces them 40ms apart.
        let step = Duration::from_millis(u64::from(duration_ms) / u64::from(GESTURE_STEPS));
        let paced = events
            .iter()
            .enumerate()
            .map(|(index, event)| {
                Event::touch_payload(event, if index == 0 { Duration::ZERO } else { step })
            })
            .collect();
        if let Some(result) = self.deliver(driver, id, paced, true).await {
            return result;
        }
        self.send(driver, id, &["gesture", &json!(events).to_string()])
            .await
    }

    pub(super) async fn rotate(
        &self,
        driver: &Driver,
        id: &str,
        value: Orientation,
    ) -> Result<(), String> {
        self.send(
            driver,
            id,
            &[
                "rotate",
                match value {
                    Orientation::Portrait => "portrait",
                    Orientation::Landscape => "landscape_left",
                },
            ],
        )
        .await
    }

    pub(super) async fn key(&self, driver: &Driver, id: &str, key: Key) -> Result<(), String> {
        match key {
            Key::Home => self.button(driver, id, "home").await,
            Key::Recents => self.button(driver, id, "app_switcher").await,
            Key::Lock => self.button(driver, id, "lock").await,
            Key::Back => {
                self.gesture(
                    driver,
                    id,
                    Point { x: 0.01, y: 0.5 },
                    Point { x: 0.45, y: 0.5 },
                    (1000, 1000),
                    300,
                )
                .await
            }
            Key::Enter => self.text(driver, id, "\n").await,
            // HID keyboard usages. The helper's CLI has no key command, so these need its socket.
            Key::Backspace => self.hid_key(driver, id, 42).await,
            Key::Tab => self.hid_key(driver, id, 43).await,
            Key::Delete => self.hid_key(driver, id, 76).await,
            Key::Right => self.hid_key(driver, id, 79).await,
            Key::Left => self.hid_key(driver, id, 80).await,
            Key::Down => self.hid_key(driver, id, 81).await,
            Key::Up => self.hid_key(driver, id, 82).await,
        }
    }

    async fn hid_key(&self, driver: &Driver, id: &str, usage: u8) -> Result<(), String> {
        self.deliver(driver, id, Event::key(usage).into(), true)
            .await
            .unwrap_or_else(|| Err("This key needs a simulator on this computer.".into()))
    }

    async fn button(&self, driver: &Driver, id: &str, name: &str) -> Result<(), String> {
        // Like the CLI, which closes its socket shortly after sending, a button is not confirmed.
        if let Some(result) = self
            .deliver(driver, id, vec![Event::button(name)], false)
            .await
        {
            return result;
        }
        self.send(driver, id, &["button", name]).await
    }

    pub(super) async fn text(&self, driver: &Driver, id: &str, text: &str) -> Result<(), String> {
        let (state, _) = self.start(driver, id).await?;
        let mut command = Self::command(driver, &state)?;
        command.args(["type", "-d", id, "-q", "--", text]);
        driver.run_input(&mut command).await?;
        Ok(())
    }

    pub(super) async fn preview_port(&self, driver: &Driver, id: &str) -> Result<u16, String> {
        self.start(driver, id).await.map(|(_, port)| port)
    }

    /// A one-shot helper command, such as `ui` or `permissions`, that needs no stream.
    pub(super) async fn tool(
        &self,
        driver: &Driver,
        id: &str,
        args: &[&str],
    ) -> Result<Vec<u8>, String> {
        let mut command = driver.command("node");
        command
            .arg(Self::entry(driver)?)
            .args(args)
            .args(["-d", id]);
        driver
            .run_with_deadline(&mut command, Duration::from_secs(15))
            .await
            .map_err(|error| {
                if error.contains("Cannot find module") {
                    "Set up iOS input on this device host first.".into()
                } else {
                    error
                }
            })
    }

    pub(super) async fn inspect(&self, driver: &Driver, id: &str) -> Result<Value, String> {
        // A read must not start a preview helper, which can boot a stopped simulator.
        let port = self
            .helpers
            .lock()
            .await
            .get(id)
            .filter(|helper| !helper.worker.is_finished())
            .map(|helper| helper.port)
            .ok_or("Open the simulator preview or prepare the app inspector first.")?;
        let bytes = driver
            .run(
                "curl",
                &[
                    "--noproxy",
                    "*",
                    "-fsS",
                    "--max-time",
                    "6",
                    &format!("http://127.0.0.1:{port}/helper/{id}/ax"),
                ],
            )
            .await?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone_use::{Call, DeviceRef, Platform, Session};
    use std::sync::Arc;

    #[tokio::test]
    async fn keeps_the_ios_helper_until_the_last_conversation_detaches() {
        let driver = Arc::new(Driver::new(agent_runtime::local_target()));
        let device = DeviceRef {
            platform: Platform::Ios,
            id: "01234567-ABCD-4321-8765-0123456789AB".into(),
        };
        let first = Session::default();
        let second = Session::default();
        let root = Path::new(".");
        for session in [&first, &second] {
            session
                .execute(
                    &driver,
                    root,
                    Call::Select {
                        device: device.clone(),
                    },
                    false,
                )
                .await
                .unwrap();
        }
        let directory = tempfile::tempdir().unwrap();
        let worker = tokio::spawn(std::future::pending());
        let lifetime = worker.abort_handle();
        driver.ios.helpers.lock().await.insert(
            device.id.clone(),
            Helper {
                quality: Quality::Local,
                state: directory.path().to_path_buf(),
                port: 1,
                worker,
            },
        );

        first
            .execute(&driver, root, Call::Close { shutdown: false }, false)
            .await
            .unwrap();
        assert!(driver.ios.helpers.lock().await.contains_key(&device.id));
        assert!(!lifetime.is_finished());

        second
            .execute(&driver, root, Call::Close { shutdown: false }, false)
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while !lifetime.is_finished() || directory.path().exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the last viewer releases the helper and its state");
    }
}
