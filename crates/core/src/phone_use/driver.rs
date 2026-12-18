use super::{
    Appearance, Decision, Device, DeviceRef, Key, Orientation, Permission, Platform, Point,
    Setting, TextSize, TouchPhase, access::DeviceAccess, android_input::Line,
};
use agent_runtime::{
    Pipe, SharedTarget, TargetCommand, create_target_directory, remove_target_directory,
    write_target_file,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StdMutex, PoisonError, Weak},
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    sync::{Mutex, OnceCell},
    task::JoinHandle,
};

const MAX_OUTPUT: usize = 12 * 1024 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
const EMULATOR_PORTS: std::ops::RangeInclusive<u16> = 5554..=5682;
/// Moves in a gesture between its first and last touch.
pub(super) const GESTURE_STEPS: u16 = 12;
/// How long a tap holds.
pub(super) const TAP_HOLD: Duration = Duration::from_millis(40);

pub(super) struct Driver {
    pub target: SharedTarget,
    // Keep children started in DogCodes alive after closing the panel.
    android: Mutex<BTreeMap<String, Emulator>>,
    adb: OnceCell<OsString>,
    devices: StdMutex<BTreeMap<DeviceRef, Weak<DeviceAccess>>>,
    pub ios: super::ios::Hid,
    pub android_input: super::android_input::Inputs,
    pub streams: super::stream::Streams,
    pub link: super::quality::Link,
    pub videos: super::video::Videos,
    /// Where a touch began on a device without live input, replayed as one gesture on release.
    touch_starts: StdMutex<BTreeMap<DeviceRef, Point>>,
}

struct Emulator {
    port: u16,
    worker: JoinHandle<()>,
}

impl Drop for Emulator {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl Driver {
    pub(super) fn new(target: SharedTarget) -> Self {
        Self {
            target,
            android: Mutex::default(),
            adb: OnceCell::new(),
            devices: StdMutex::default(),
            ios: super::ios::Hid::default(),
            android_input: super::android_input::Inputs::default(),
            streams: super::stream::Streams::default(),
            link: super::quality::Link::default(),
            videos: super::video::Videos::default(),
            touch_starts: StdMutex::default(),
        }
    }

    pub(super) fn access(&self, device: &DeviceRef) -> Arc<DeviceAccess> {
        let mut devices = self.devices.lock().unwrap_or_else(PoisonError::into_inner);
        devices.retain(|_, access| access.strong_count() != 0);
        let access = devices.entry(device.clone()).or_default();
        if let Some(existing) = access.upgrade() {
            return existing;
        }
        let fresh = Arc::new(DeviceAccess::default());
        *access = Arc::downgrade(&fresh);
        fresh
    }

    pub(super) fn join(&self, base: &Path, suffix: &str) -> PathBuf {
        join_host_path(self.target.is_local(), base, suffix)
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> TargetCommand {
        let mut command = TargetCommand::new(self.target.clone(), program);
        for variable in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "LOCALAPPDATA",
            "TMPDIR",
            "TEMP",
            "DEVELOPER_DIR",
            "ANDROID_HOME",
            "ANDROID_SDK_ROOT",
            "ANDROID_USER_HOME",
            "ANDROID_AVD_HOME",
            "ANDROID_EMULATOR_HOME",
            "DISPLAY",
            "XAUTHORITY",
            "LANG",
            "LC_ALL",
        ] {
            command.inherit(variable);
        }
        command
            .stdio(Pipe::Null, Pipe::Piped, Pipe::Piped)
            .without_terminal();
        command
    }

    pub(super) async fn run(
        &self,
        program: impl AsRef<OsStr>,
        args: &[&str],
    ) -> Result<Vec<u8>, String> {
        self.run_with_deadline(self.command(program).args(args), COMMAND_TIMEOUT)
            .await
    }

    pub(super) async fn run_with_deadline(
        &self,
        command: &mut TargetCommand,
        timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        let program = Path::new(&command.request().program)
            .file_name()
            .and_then(OsStr::to_str);
        let quick = matches!(program, Some("adb" | "ffmpeg" | "xcrun" | "curl"));
        self.collect(command, timeout, quick).await
    }

    pub(super) async fn run_input(&self, command: &mut TargetCommand) -> Result<Vec<u8>, String> {
        // The persistent simulator helper is owned separately from its CLI client.
        self.collect(command, COMMAND_TIMEOUT, true).await
    }

    async fn collect(
        &self,
        command: &mut TargetCommand,
        timeout: Duration,
        quick: bool,
    ) -> Result<Vec<u8>, String> {
        let child = self
            .target
            .spawn(command.request().clone())
            .map_err(|e| e.to_string())?;
        let child = if quick {
            child.quick_retirement()
        } else {
            child
        };
        let output = tokio::time::timeout(timeout, child.wait_with_output(MAX_OUTPUT))
            .await
            .map_err(|_| "Device operation timed out. Check the screen before retrying.")?
            .map_err(|e| e.to_string())?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            Err(if error.trim().is_empty() {
                "Device operation failed.".into()
            } else {
                error.trim().chars().take(1200).collect()
            })
        }
    }

    fn android_paths(&self, directory: &str, name: &str) -> Vec<OsString> {
        let windows = self.target.is_local() && cfg!(windows);
        let executable = if windows {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        let mut roots: Vec<_> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
            .into_iter()
            .filter_map(|variable| self.target.inherited(variable))
            .map(PathBuf::from)
            .collect();
        if let Some(home) = self.target.inherited("HOME") {
            let home = PathBuf::from(home);
            roots.extend([
                self.join(&home, "Library/Android/sdk"),
                self.join(&home, "Android/Sdk"),
            ]);
        }
        if let Some(home) = self.target.inherited("LOCALAPPDATA") {
            roots.push(self.join(Path::new(&home), "Android/Sdk"));
        }
        roots
            .into_iter()
            .map(|root| {
                self.join(&root, &format!("{directory}/{executable}"))
                    .into_os_string()
            })
            .chain(std::iter::once(executable.clone().into()))
            .collect()
    }

    async fn android_tool(&self, directory: &str, name: &str, check: &str) -> Option<OsString> {
        for path in self.android_paths(directory, name) {
            if self.run(&path, &[check]).await.is_ok() {
                return Some(path);
            }
        }
        None
    }

    pub(super) async fn adb_program(&self) -> Result<&OsString, String> {
        self.adb
            .get_or_try_init(|| async {
                self.android_tool("platform-tools", "adb", "version")
                    .await
                    .ok_or_else(|| {
                        "Android SDK Platform-Tools are unavailable on this host.".to_owned()
                    })
            })
            .await
    }

    async fn adb(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        self.run(self.adb_program().await?, args).await
    }

    pub async fn simctl(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let args: Vec<_> = std::iter::once("simctl")
            .chain(args.iter().copied())
            .collect();
        self.run("xcrun", &args).await
    }

    pub(super) async fn list(&self) -> Value {
        let (ios, android) = tokio::join!(
            self.simctl(&["list", "devices", "available", "--json"]),
            self.android_inventory(),
        );
        let (mut devices, android_available, avds) = android;
        let ios_available = ios.is_ok();
        if let Ok(bytes) = ios {
            let used = self.used_simulators(&bytes).await;
            devices.extend(ios_devices(&bytes, used.as_ref()));
        }
        devices.sort_by_key(|device| {
            (
                !device.ready,
                device.name.to_lowercase(),
                device.reference.id.clone(),
            )
        });
        json!({"devices":devices,"available":ios_available || android_available || avds,
            "iosAvailable":ios_available,"androidAvailable":android_available})
    }

    /// The stopped simulators that `CoreSimulator` has a use or boot time for, read on the
    /// target in one command. None when that cannot be read, so every simulator is listed.
    async fn used_simulators(&self, listing: &[u8]) -> Option<BTreeSet<String>> {
        let plists = stopped_simulator_plists(listing);
        if plists.is_empty() {
            return Some(BTreeSet::new());
        }
        // Both XML and binary plists keep their keys as plain text. A missing
        // file only means that simulator was never used.
        let mut args = vec![
            "-c",
            "grep -l -a -s -E 'lastUsedAt|lastBootedAt' \"$@\"; exit 0",
            "sh",
        ];
        args.extend(plists.iter().map(String::as_str));
        let output = self.run("sh", &args).await.ok()?;
        Some(used_simulator_ids(&output))
    }

    async fn android_inventory(&self) -> (Vec<Device>, bool, bool) {
        let (output, emulator) = tokio::join!(
            self.adb(&["devices", "-l"]),
            self.android_tool("emulator", "emulator", "-version"),
        );
        let available = output.is_ok();
        let mut devices = output
            .map(|bytes| android_devices(&bytes))
            .unwrap_or_default();
        let mut running_names = BTreeSet::new();
        for device in &mut devices {
            let id = &device.reference.id;
            if device.physical {
                // A shell joins its arguments, so one call reads all three properties.
                if let Ok(answer) = self
                    .adb(&["-s", id, "shell", "getprop ro.product.manufacturer; getprop ro.product.model; getprop ro.build.version.release"])
                    .await
                {
                    let (name, version) = phone_identity(&answer);
                    device.name = name.unwrap_or_else(|| device.name.clone());
                    device.version = version;
                }
                continue;
            }
            if let Ok(answer) = self.adb(&["-s", id, "emu", "avd", "name"]).await
                && let Some(name) = String::from_utf8_lossy(&answer)
                    .lines()
                    .next()
                    .filter(|name| avd_name(name))
            {
                running_names.insert(name.to_owned());
                device.name = name.replace('_', " ");
                device.avd = Some(name.to_owned());
            }
        }
        let Some(emulator) = emulator else {
            return (devices, available, false);
        };
        if let Ok(names) = self.run(emulator, &["-list-avds"]).await {
            let starting = self.android.lock().await;
            devices.extend(
                String::from_utf8_lossy(&names)
                    .lines()
                    .filter(|name| avd_name(name) && !running_names.contains(*name))
                    .map(|name| Device {
                        reference: DeviceRef {
                            platform: Platform::Android,
                            id: format!("avd:{name}"),
                        },
                        name: name.replace('_', " "),
                        ready: false,
                        starting: starting
                            .get(name)
                            .is_some_and(|child| !child.worker.is_finished()),
                        avd: Some(name.into()),
                        physical: false,
                        version: None,
                    }),
            );
        }
        (devices, available, true)
    }

    pub(super) async fn boot(&self, device: &DeviceRef) -> Result<(), String> {
        if device.platform == Platform::Ios {
            let id = device.ios_id()?;
            self.simctl(&["boot", id]).await?;
            return Ok(());
        }
        let name = device
            .id
            .strip_prefix("avd:")
            .filter(|name| avd_name(name))
            .ok_or("Choose a stopped Android virtual device.")?;
        let emulator = self
            .android_tool("emulator", "emulator", "-version")
            .await
            .ok_or("Android Emulator is not installed on this host.")?;
        let inventory = self.android_inventory().await.0;
        if !inventory.iter().any(|entry| entry.reference == *device) {
            return Err("The Android virtual device is no longer available.".into());
        }
        let mut children = self.android.lock().await;
        children.retain(|_, child| !child.worker.is_finished());
        if children.contains_key(name) {
            return Ok(());
        }
        let claimed: BTreeSet<_> = children
            .values()
            .map(|child| child.port)
            .chain(
                inventory
                    .iter()
                    .filter_map(|entry| emulator_port(&entry.reference.id)),
            )
            .collect();
        let port = EMULATOR_PORTS
            .step_by(2)
            .find(|port| !claimed.contains(port))
            .ok_or("No Android emulator port is available.")?;
        let mut command = self.command(&emulator);
        // No graphics window is required on either machine. Keep the emulator's AVD data.
        command
            .args([
                "-avd",
                name,
                "-port",
                &port.to_string(),
                "-no-window",
                "-no-audio",
            ])
            .stdio(Pipe::Null, Pipe::Null, Pipe::Null);
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) && self.target.is_local() {
            // A headless AVD otherwise defaults to SwiftShader on Apple Silicon.
            command.args(["-gpu", "host"]);
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let worker = tokio::spawn(async move {
            let _ = child.wait().await;
        });
        children.insert(name.into(), Emulator { port, worker });
        Ok(())
    }

    pub(super) async fn stop(&self, device: &DeviceRef) -> Result<(), String> {
        match device.platform {
            Platform::Ios => {
                self.ios.close(self, &device.id).await;
                self.simctl(&["shutdown", device.ios_id()?]).await?;
            }
            Platform::Android if device.physical() => {
                return Err("A connected phone cannot be stopped from here.".into());
            }
            Platform::Android => {
                self.ios.close(self, device.android_id()?).await;
                self.adb(&["-s", device.android_id()?, "emu", "kill"])
                    .await?;
            }
        }
        Ok(())
    }

    pub(super) async fn screenshot(&self, device: &DeviceRef) -> Result<Vec<u8>, String> {
        let bytes = match device.platform {
            Platform::Ios if self.target.is_local() => {
                // A live frame can win the race at any await. Scope the file to
                // this future so cancellation also removes the screenshot.
                let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
                let path = directory.path().join("screen.png");
                self.simctl(&[
                    "io",
                    device.ios_id()?,
                    "screenshot",
                    "--type=png",
                    path.to_str().ok_or("Invalid screenshot path.")?,
                ])
                .await?;
                let file = tokio::fs::File::open(path)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut bytes = Vec::new();
                file.take(MAX_OUTPUT as u64 + 1)
                    .read_to_end(&mut bytes)
                    .await
                    .map_err(|e| e.to_string())?;
                bytes
            }
            Platform::Ios => {
                let id = device.ios_id()?;
                let directory = create_target_directory(&self.target)
                    .await
                    .map_err(|e| e.to_string())?;
                let result = async {
                    let path = self.join(&directory, "screen.png");
                    let path = path.to_str().ok_or("Invalid screenshot path.")?;
                    self.simctl(&["io", id, "screenshot", "--type=png", path])
                        .await?;
                    self.run("cat", &[path]).await
                }
                .await;
                let _ = remove_target_directory(&self.target, &directory).await;
                result?
            }
            Platform::Android => {
                self.adb(&["-s", device.android_id()?, "exec-out", "screencap", "-p"])
                    .await?
            }
        };
        if bytes.len() > MAX_OUTPUT || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() < 24
        {
            return Err("Simulator screenshot is unavailable.".into());
        }
        Ok(bytes)
    }

    pub(super) async fn shell(&self, device: &DeviceRef, args: &[&str]) -> Result<Vec<u8>, String> {
        // adb joins arguments and passes them to the guest shell. Quote every value
        // once for that shell even though the host uses structured argv.
        let line = args
            .iter()
            .map(|arg| shell_arg(arg))
            .collect::<Vec<_>>()
            .join(" ");
        self.adb(&["-s", device.android_id()?, "shell", &line])
            .await
    }

    pub(super) async fn android_xml(&self, device: &DeviceRef) -> Result<String, String> {
        let file = format!("/data/local/tmp/dogcodes-{}.xml", uuid::Uuid::new_v4());
        self.shell(device, &["uiautomator", "dump", &file]).await?;
        let xml = self.shell(device, &["cat", &file]).await;
        let _ = self.shell(device, &["rm", "-f", &file]).await;
        Ok(String::from_utf8_lossy(&xml?).into_owned())
    }

    pub(super) async fn gesture(
        &self,
        device: &DeviceRef,
        start: Point,
        end: Point,
        screen: (u32, u32),
        duration_ms: u16,
    ) -> Result<(), String> {
        if device.platform == Platform::Ios {
            return self
                .ios
                .gesture(self, device.ios_id()?, start, end, screen, duration_ms)
                .await;
        }
        let (x, y) = start.pixels(screen);
        let (ex, ey) = end.pixels(screen);
        let tap = x.abs_diff(ex) <= 6 && y.abs_diff(ey) <= 6;
        let lines = if tap {
            vec![
                Line::touch('d', (x, y), Duration::ZERO),
                Line::touch('u', (x, y), TAP_HOLD),
            ]
        } else {
            // Spread the moves over the requested duration, as `input swipe` does.
            let step = Duration::from_millis(u64::from(duration_ms) / u64::from(GESTURE_STEPS));
            let mut lines = vec![Line::touch('d', (x, y), Duration::ZERO)];
            for index in 1..=GESTURE_STEPS {
                let ratio = f64::from(index) / f64::from(GESTURE_STEPS);
                let at = Point {
                    x: start.x + (end.x - start.x) * ratio,
                    y: start.y + (end.y - start.y) * ratio,
                };
                lines.push(Line::touch('m', at.pixels(screen), step));
            }
            lines.push(Line::touch('u', (ex, ey), Duration::ZERO));
            lines
        };
        if let Some(result) = self
            .android_input
            .send(self, device.android_id()?, lines, true)
            .await
        {
            return result;
        }
        if tap {
            self.shell(device, &["input", "tap", &x.to_string(), &y.to_string()])
                .await?;
        } else {
            self.shell(
                device,
                &[
                    "input",
                    "swipe",
                    &x.to_string(),
                    &y.to_string(),
                    &ex.to_string(),
                    &ey.to_string(),
                    &duration_ms.to_string(),
                ],
            )
            .await?;
        }
        Ok(())
    }

    /// One phase of a touch that follows the user's pointer. A device without live
    /// input receives the whole touch as one gesture when it ends.
    pub(super) async fn touch(
        &self,
        device: &DeviceRef,
        phase: TouchPhase,
        point: Point,
        screen: Option<(u32, u32)>,
    ) -> Result<(), String> {
        let live = match device.platform {
            Platform::Ios => self.ios.touch(self, device.ios_id()?, phase, point).await,
            Platform::Android => {
                let screen = screen.ok_or("Capture the screen before sending a gesture.")?;
                let (code, confirm) = match phase {
                    TouchPhase::Begin => ('d', false),
                    TouchPhase::Move => ('m', false),
                    TouchPhase::End => ('u', true),
                };
                let line = Line::touch(code, point.pixels(screen), Duration::ZERO);
                self.android_input
                    .send(self, device.android_id()?, vec![line], confirm)
                    .await
            }
        };
        if let Some(result) = live {
            return result;
        }
        let start = {
            let mut starts = self
                .touch_starts
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match phase {
                TouchPhase::Begin => {
                    starts.insert(device.clone(), point);
                    return Ok(());
                }
                TouchPhase::Move => return Ok(()),
                TouchPhase::End => starts.remove(device).unwrap_or(point),
            }
        };
        let screen = screen.ok_or("Capture the screen before sending a gesture.")?;
        self.gesture(device, start, point, screen, 160).await
    }

    pub(super) async fn android_key(&self, device: &DeviceRef, key: Key) -> Result<(), String> {
        let (code, name) = match key {
            Key::Home => (3, "KEYCODE_HOME"),
            Key::Back => (4, "KEYCODE_BACK"),
            Key::Recents => (187, "KEYCODE_APP_SWITCH"),
            Key::Lock => (26, "KEYCODE_POWER"),
            Key::Enter => (66, "KEYCODE_ENTER"),
            Key::Backspace => (67, "KEYCODE_DEL"),
            Key::Delete => (112, "KEYCODE_FORWARD_DEL"),
            Key::Tab => (61, "KEYCODE_TAB"),
            Key::Left => (21, "KEYCODE_DPAD_LEFT"),
            Key::Right => (22, "KEYCODE_DPAD_RIGHT"),
            Key::Up => (19, "KEYCODE_DPAD_UP"),
            Key::Down => (20, "KEYCODE_DPAD_DOWN"),
        };
        if let Some(result) = self
            .android_input
            .send(self, device.android_id()?, vec![Line::key(code)], true)
            .await
        {
            return result;
        }
        self.shell(device, &["input", "keyevent", name]).await?;
        Ok(())
    }

    /// ASCII text through the virtual keyboard map.
    pub(super) async fn android_text(&self, device: &DeviceRef, text: &str) -> Result<(), String> {
        if let Some(result) = self
            .android_input
            .send(self, device.android_id()?, vec![Line::text(text)], true)
            .await
        {
            return result;
        }
        self.shell(device, &["input", "text", &text.replace(' ', "%s")])
            .await?;
        Ok(())
    }

    pub(super) async fn rotate(
        &self,
        device: &DeviceRef,
        value: Orientation,
    ) -> Result<(), String> {
        if device.platform == Platform::Ios {
            return self.ios.rotate(self, device.ios_id()?, value).await;
        }
        self.shell(
            device,
            &["settings", "put", "system", "accelerometer_rotation", "0"],
        )
        .await?;
        self.shell(
            device,
            &[
                "settings",
                "put",
                "system",
                "user_rotation",
                match value {
                    Orientation::Portrait => "0",
                    Orientation::Landscape => "1",
                },
            ],
        )
        .await?;
        Ok(())
    }

    pub(super) async fn appearance(
        &self,
        device: &DeviceRef,
        value: Appearance,
    ) -> Result<(), String> {
        match device.platform {
            Platform::Ios => {
                self.simctl(&[
                    "ui",
                    device.ios_id()?,
                    "appearance",
                    match value {
                        Appearance::Light => "light",
                        Appearance::Dark => "dark",
                    },
                ])
                .await?;
            }
            Platform::Android => {
                self.shell(
                    device,
                    &[
                        "cmd",
                        "uimode",
                        "night",
                        match value {
                            Appearance::Light => "no",
                            Appearance::Dark => "yes",
                        },
                    ],
                )
                .await?;
            }
        }
        Ok(())
    }

    pub(super) async fn text_size(&self, device: &DeviceRef, size: TextSize) -> Result<(), String> {
        match device.platform {
            Platform::Ios => {
                let category = match size {
                    TextSize::Small => "small",
                    TextSize::Default => "large",
                    TextSize::Large => "extra-extra-large",
                    TextSize::ExtraLarge => "accessibility-large",
                };
                self.simctl(&["ui", device.ios_id()?, "content_size", category])
                    .await?;
            }
            Platform::Android => {
                let scale = match size {
                    TextSize::Small => "0.85",
                    TextSize::Default => "1.0",
                    TextSize::Large => "1.15",
                    TextSize::ExtraLarge => "1.3",
                };
                self.shell(device, &["settings", "put", "system", "font_scale", scale])
                    .await?;
            }
        }
        Ok(())
    }

    pub(super) async fn location(
        &self,
        device: &DeviceRef,
        position: Option<(f64, f64)>,
    ) -> Result<(), String> {
        match (device.platform, position) {
            (Platform::Ios, Some((latitude, longitude))) => {
                let place = format!("{latitude},{longitude}");
                self.simctl(&["location", device.ios_id()?, "set", &place])
                    .await?;
            }
            (Platform::Ios, None) => {
                self.simctl(&["location", device.ios_id()?, "clear"])
                    .await?;
            }
            (Platform::Android, Some(_)) if device.physical() => {
                return Err("Only the Android Emulator can set a location.".into());
            }
            // The emulator console takes longitude first.
            (Platform::Android, Some((latitude, longitude))) => {
                self.adb(&[
                    "-s",
                    device.android_id()?,
                    "emu",
                    "geo",
                    "fix",
                    &longitude.to_string(),
                    &latitude.to_string(),
                ])
                .await?;
            }
            (Platform::Android, None) => {
                return Err(
                    "The Android Emulator keeps its last location. Set another one instead.".into(),
                );
            }
        }
        Ok(())
    }

    pub(super) async fn permission(
        &self,
        device: &DeviceRef,
        app: &str,
        permission: Permission,
        decision: Decision,
    ) -> Result<(), String> {
        if device.platform == Platform::Ios {
            let id = device.ios_id()?;
            let verb = match decision {
                Decision::Grant => "grant",
                Decision::Revoke => "revoke",
                Decision::Reset => "reset",
            };
            // simctl cannot change notification permission; the iOS helper edits it.
            if permission == Permission::Notifications {
                self.ios
                    .tool(self, id, &["permissions", verb, "notifications", app])
                    .await?;
                return Ok(());
            }
            let service = match permission {
                Permission::Camera => "camera",
                Permission::Microphone => "microphone",
                Permission::Photos => "photos",
                Permission::Contacts => "contacts",
                Permission::Calendar => "calendar",
                Permission::Reminders => "reminders",
                Permission::Location => "location",
                Permission::Motion => "motion",
                Permission::MediaLibrary => "media-library",
                Permission::Faceid => "faceid",
                Permission::Notifications => unreachable!("handled above"),
            };
            self.simctl(&["privacy", id, verb, service, app]).await?;
            return Ok(());
        }
        let names: &[&str] = match permission {
            Permission::Camera => &["android.permission.CAMERA"],
            Permission::Microphone => &["android.permission.RECORD_AUDIO"],
            Permission::Photos => &[
                "android.permission.READ_MEDIA_IMAGES",
                "android.permission.READ_EXTERNAL_STORAGE",
            ],
            Permission::Contacts => &[
                "android.permission.READ_CONTACTS",
                "android.permission.WRITE_CONTACTS",
            ],
            Permission::Calendar => &[
                "android.permission.READ_CALENDAR",
                "android.permission.WRITE_CALENDAR",
            ],
            Permission::Location => &[
                "android.permission.ACCESS_FINE_LOCATION",
                "android.permission.ACCESS_COARSE_LOCATION",
            ],
            Permission::Notifications => &["android.permission.POST_NOTIFICATIONS"],
            Permission::Motion => &["android.permission.ACTIVITY_RECOGNITION"],
            Permission::Reminders | Permission::MediaLibrary | Permission::Faceid => {
                return Err("Android has no such permission.".into());
            }
        };
        // Android resets a runtime permission by revoking it.
        let verb = match decision {
            Decision::Grant => "grant",
            Decision::Revoke | Decision::Reset => "revoke",
        };
        // `pm` rejects a permission the app does not declare, and Photos names both the
        // current and the older storage permission, so fail only if none applied.
        let mut failure = None;
        let mut applied = false;
        for name in names {
            match self.shell(device, &["pm", verb, app, name]).await {
                Ok(_) => applied = true,
                Err(error) => failure = Some(error),
            }
        }
        match failure {
            Some(error) if !applied => Err(error),
            _ => Ok(()),
        }
    }

    pub(super) async fn push(
        &self,
        device: &DeviceRef,
        app: &str,
        payload: &str,
    ) -> Result<(), String> {
        if device.platform != Platform::Ios {
            return Err(
                "Send test notifications from the app's server to an Android emulator.".into(),
            );
        }
        let id = device.ios_id()?;
        let directory = create_target_directory(&self.target)
            .await
            .map_err(|e| e.to_string())?;
        let result = async {
            let path = self.join(&directory, "payload.apns");
            let path = path.to_str().ok_or("Invalid notification path.")?;
            write_target_file(&self.target, path, payload.as_bytes())
                .await
                .map_err(|e| e.to_string())?;
            self.simctl(&["push", id, app, path]).await
        }
        .await;
        let _ = remove_target_directory(&self.target, &directory).await;
        result.map(drop)
    }

    pub(super) async fn setting(
        &self,
        device: &DeviceRef,
        setting: Setting,
        enabled: bool,
    ) -> Result<(), String> {
        if device.platform == Platform::Ios {
            let id = device.ios_id()?;
            if let Setting::IncreaseContrast = setting {
                let value = if enabled { "enabled" } else { "disabled" };
                self.simctl(&["ui", id, "increase_contrast", value]).await?;
                return Ok(());
            }
            let option = match setting {
                Setting::ReduceMotion => "reduce-motion",
                Setting::ReduceTransparency => "reduce-transparency",
                Setting::ShowBorders => "show-borders",
                Setting::VoiceOver => "voiceover",
                Setting::IncreaseContrast => unreachable!("handled above"),
                Setting::Network => {
                    return Err("The iOS Simulator shares this computer's network.".into());
                }
            };
            let value = if enabled { "on" } else { "off" };
            self.ios.tool(self, id, &["ui", option, value]).await?;
            return Ok(());
        }
        match setting {
            Setting::ReduceMotion => {
                let scale = if enabled { "0" } else { "1" };
                for key in [
                    "animator_duration_scale",
                    "transition_animation_scale",
                    "window_animation_scale",
                ] {
                    self.shell(device, &["settings", "put", "global", key, scale])
                        .await?;
                }
            }
            Setting::Network => {
                let state = if enabled { "enable" } else { "disable" };
                self.shell(device, &["svc", "wifi", state]).await?;
                self.shell(device, &["svc", "data", state]).await?;
            }
            _ => return Err("This setting is available on iOS Simulators.".into()),
        }
        Ok(())
    }

    /// The settings the Device panel shows as switches, as far as this host can read them.
    pub(super) async fn settings(&self, device: &DeviceRef) -> Result<Value, String> {
        if device.platform == Platform::Ios {
            let id = device.ios_id()?;
            let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).trim().to_lowercase();
            if let Ok(bytes) = self.ios.tool(self, id, &["ui", "status", "--json"]).await
                && let Ok(status) = serde_json::from_slice::<Value>(&bytes)
            {
                let on = |key: &str| status[key] == "on";
                return Ok(json!({
                    "appearance": status["appearance"],
                    "textSize": status["text-size"].as_str().map(ios_text_size),
                    "reduceMotion": on("reduce-motion"),
                    "increaseContrast": on("increase-contrast"),
                    "reduceTransparency": on("reduce-transparency"),
                    "showBorders": on("show-borders"),
                    "voiceOver": on("voiceover"),
                }));
            }
            // Without the iOS helper, simctl still reads these.
            let (appearance, size, contrast) = (
                ["ui", id, "appearance"],
                ["ui", id, "content_size"],
                ["ui", id, "increase_contrast"],
            );
            let (appearance, size, contrast) = tokio::join!(
                self.simctl(&appearance),
                self.simctl(&size),
                self.simctl(&contrast),
            );
            return Ok(json!({
                "appearance": appearance.ok().map(text),
                "textSize": size.ok().map(text).as_deref().map(ios_text_size),
                "increaseContrast": contrast.ok().map(text).map(|value| value == "enabled"),
            }));
        }
        let read = |namespace: &'static str, key: &'static str| async move {
            self.shell(device, &["settings", "get", namespace, key])
                .await
                .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
        };
        let (scale, animation, wifi, night) = tokio::join!(
            read("system", "font_scale"),
            read("global", "animator_duration_scale"),
            read("global", "wifi_on"),
            self.shell(device, &["cmd", "uimode", "night"]),
        );
        let night = night.map(|bytes| String::from_utf8_lossy(&bytes).to_lowercase());
        Ok(json!({
            "appearance": night.ok().map(|mode| if mode.contains("yes") { "dark" } else { "light" }),
            "textSize": scale.ok().and_then(|scale| scale.parse::<f64>().ok()).map(|scale| {
                if scale <= 0.9 { "small" } else if scale >= 1.25 { "extraLarge" } else if scale >= 1.1 { "large" } else { "default" }
            }),
            "reduceMotion": animation.ok().map(|scale| scale == "0" || scale == "0.0"),
            "network": wifi.ok().map(|state| state != "0"),
        }))
    }

    pub(super) async fn install(&self, device: &DeviceRef, path: &Path) -> Result<(), String> {
        let path = path.to_str().ok_or("Invalid app path.")?;
        match device.platform {
            Platform::Ios => {
                self.simctl(&["install", device.ios_id()?, path]).await?;
            }
            Platform::Android => {
                self.adb(&["-s", device.android_id()?, "install", "-r", path])
                    .await?;
            }
        }
        Ok(())
    }
}

/// The panel's four sizes for one of iOS's twelve content-size categories.
fn ios_text_size(category: &str) -> &'static str {
    match category {
        "extra-small" | "small" | "medium" => "small",
        "large" => "default",
        category if category.starts_with("accessibility") => "extraLarge",
        _ => "large",
    }
}

pub(super) fn emulator_port(id: &str) -> Option<u16> {
    let port = id.strip_prefix("emulator-")?;
    port.bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| port.parse().ok())
        .flatten()
}

/// An adb serial of a connected phone: a USB serial, `host:port` over Wi-Fi, or an
/// mDNS service name. Never an option or an AVD reference.
pub(super) fn android_serial(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && !id.starts_with("avd:")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
}

/// The "Manufacturer Model" name and "Android 12.0" release from three getprop lines.
fn phone_identity(output: &[u8]) -> (Option<String>, Option<String>) {
    let text = String::from_utf8_lossy(output);
    let mut lines = text.lines().map(str::trim);
    let (manufacturer, model, release) = (
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
    );
    let name = (!model.is_empty()).then(|| {
        if manufacturer.is_empty()
            || model
                .to_lowercase()
                .starts_with(&manufacturer.to_lowercase())
        {
            model.to_owned()
        } else {
            format!("{manufacturer} {model}")
        }
    });
    let version = (!release.is_empty()).then(|| {
        if release.bytes().all(|c| c.is_ascii_digit()) {
            format!("Android {release}.0")
        } else {
            format!("Android {release}")
        }
    });
    (name, version)
}

pub(super) fn avd_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}

/// The device.plist of each stopped iOS simulator, beside its data folder.
fn stopped_simulator_plists(bytes: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    value["devices"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(runtime, _)| runtime.starts_with("com.apple.CoreSimulator.SimRuntime.iOS-"))
        .flat_map(|(_, devices)| devices.as_array().into_iter().flatten())
        .filter(|device| device["state"].as_str() == Some("Shutdown"))
        .filter_map(|device| {
            let data = device["dataPath"].as_str()?;
            let folder = data.strip_suffix("/data")?;
            Some(format!("{folder}/device.plist"))
        })
        .collect()
}

/// The simulator ids named by the device.plist paths grep printed.
fn used_simulator_ids(output: &[u8]) -> BTreeSet<String> {
    String::from_utf8_lossy(output)
        .lines()
        .filter_map(|line| line.strip_suffix("/device.plist")?.rsplit('/').next())
        .map(str::to_owned)
        .collect()
}

/// Lists the iOS simulators, leaving out stopped ones never used, as the device hub does,
/// so Xcode's default set of simulators does not crowd the list. `used` is None when
/// their use is unknown.
fn ios_devices(bytes: &[u8], used: Option<&BTreeSet<String>>) -> Vec<Device> {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return vec![];
    };
    value["devices"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(runtime, devices)| {
            let release = runtime.strip_prefix("com.apple.CoreSimulator.SimRuntime.iOS-")?;
            Some((format!("iOS {}", release.replace('-', ".")), devices))
        })
        .flat_map(|(version, devices)| {
            devices
                .as_array()
                .into_iter()
                .flatten()
                .map(move |device| (version.clone(), device))
        })
        .filter(|(_, device)| device["isAvailable"].as_bool() == Some(true))
        .filter(|(_, device)| {
            device["state"].as_str() != Some("Shutdown")
                || used.is_none_or(|used| {
                    device["udid"]
                        .as_str()
                        .is_some_and(|udid| used.contains(udid))
                })
        })
        .filter_map(|(version, device)| {
            Some(Device {
                reference: DeviceRef {
                    platform: Platform::Ios,
                    id: device["udid"].as_str()?.into(),
                },
                name: device["name"].as_str()?.into(),
                ready: device["state"].as_str()? == "Booted",
                starting: device["state"].as_str()? == "Booting",
                avd: None,
                physical: false,
                version: Some(version),
            })
        })
        .collect()
}

fn android_devices(bytes: &[u8]) -> Vec<Device> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let id = fields.next()?;
            let physical = emulator_port(id).is_none();
            if (physical && !android_serial(id)) || fields.next()? != "device" {
                return None;
            }
            let name = fields
                .find_map(|field| field.strip_prefix("model:"))
                .unwrap_or(id)
                .replace('_', " ");
            Some(Device {
                reference: DeviceRef {
                    platform: Platform::Android,
                    id: id.into(),
                },
                name,
                ready: true,
                starting: false,
                avd: None,
                physical,
                version: None,
            })
        })
        .collect()
}

// SSH execution targets use POSIX paths. The controller can be Windows.
fn join_host_path(local: bool, base: &Path, suffix: &str) -> PathBuf {
    if local {
        return base.join(suffix);
    }
    let mut path = base.as_os_str().to_owned();
    if !base.as_os_str().to_string_lossy().ends_with('/') {
        path.push("/");
    }
    path.push(suffix);
    path.into()
}

fn shell_arg(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\"'\"'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_paths_in_the_execution_hosts_format() {
        let root = Path::new("/Users/Example/Library/Android/sdk/");
        let sdk_tool = join_host_path(false, root, "platform-tools/adb");
        assert_eq!(
            sdk_tool.as_os_str(),
            "/Users/Example/Library/Android/sdk/platform-tools/adb"
        );
        let remote_project = Path::new("/home/example/project");
        let artifact = join_host_path(false, remote_project, "build/Example.apk");
        assert_eq!(
            artifact.as_os_str(),
            "/home/example/project/build/Example.apk"
        );
        let local = Path::new("sdk");
        assert_eq!(
            join_host_path(true, local, "emulator"),
            local.join("emulator")
        );
    }

    #[test]
    fn lists_only_ready_android_emulators() {
        let devices = android_devices(b"List of devices attached\nemulator-5554 device model:Pixel_9\nemulator-5556 offline\nUSBserial device model:Phone\nOTHER unauthorized\n-bad device model:X\n");
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].name, "Pixel 9");
        assert!(!devices[0].physical);
        // A phone connected over USB is listed too, but not one awaiting authorization.
        assert_eq!(devices[1].reference.id, "USBserial");
        assert!(devices[1].physical);
        assert!(emulator_port("emulator-+5554").is_none());
        assert!(!avd_name("../Pixel"));
        assert_eq!(shell_arg("a'; echo b"), "'a'\"'\"'; echo b'");
    }

    #[test]
    fn names_the_ios_release_of_each_simulator() {
        let devices = ios_devices(br#"{"devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-27-0": [{"udid": "A", "name": "iPhone 17e", "state": "Booted", "isAvailable": true}],
            "com.apple.CoreSimulator.SimRuntime.watchOS-12-0": [{"udid": "B", "name": "Watch", "state": "Shutdown", "isAvailable": true}]
        }}"#, None);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].version.as_deref(), Some("iOS 27.0"));
        assert!(devices[0].ready);
    }

    #[test]
    fn maps_ios_text_sizes_to_panel_sizes() {
        for (category, size) in [
            ("small", "small"),
            ("large", "default"),
            ("extra-extra-large", "large"),
            ("accessibility-large", "extraLarge"),
        ] {
            assert_eq!(ios_text_size(category), size);
        }
    }

    #[test]
    fn lists_only_available_ios_devices() {
        let devices = ios_devices(br#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-27-0":[{"isAvailable":true,"udid":"a","name":"iPhone","state":"Booted"},{"isAvailable":false,"udid":"b","name":"Unavailable","state":"Shutdown"}],"com.apple.CoreSimulator.SimRuntime.tvOS-27-0":[{"isAvailable":true,"udid":"c","name":"TV","state":"Booted"}]}}"#, None);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].reference.id, "a");
        assert!(devices[0].ready);
    }

    #[test]
    fn names_a_connected_phone_from_its_properties() {
        assert_eq!(
            phone_identity(b"HUAWEI\nBRE-AL80\n12\n"),
            (Some("HUAWEI BRE-AL80".into()), Some("Android 12.0".into()))
        );
        assert_eq!(
            phone_identity(b"Google\nGoogle Pixel 9\n15.1\n"),
            (Some("Google Pixel 9".into()), Some("Android 15.1".into()))
        );
        assert_eq!(phone_identity(b""), (None, None));
        assert!(android_serial("4GJBB24C19038725"));
        assert!(android_serial("192.168.1.5:5555"));
        assert!(!android_serial("avd:Pixel"));
        assert!(!android_serial("-s"));
        assert!(!android_serial("a b"));
    }

    #[test]
    fn leaves_out_stopped_simulators_never_used() {
        let root = "/Users/me/Library/Developer/CoreSimulator/Devices";
        let listing = format!(
            r#"{{"devices":{{"com.apple.CoreSimulator.SimRuntime.iOS-27-0":[
            {{"isAvailable":true,"udid":"booted","name":"Running","state":"Booted","dataPath":"{root}/booted/data"}},
            {{"isAvailable":true,"udid":"used","name":"Used","state":"Shutdown","dataPath":"{root}/used/data"}},
            {{"isAvailable":true,"udid":"fresh","name":"Fresh","state":"Shutdown","dataPath":"{root}/fresh/data"}}
            ]}}}}"#
        );
        assert_eq!(
            stopped_simulator_plists(listing.as_bytes()),
            [
                format!("{root}/used/device.plist"),
                format!("{root}/fresh/device.plist")
            ]
        );
        let used = used_simulator_ids(format!("{root}/used/device.plist\n").as_bytes());
        let names = |used| {
            ios_devices(listing.as_bytes(), used)
                .into_iter()
                .map(|device| device.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(Some(&used)), ["Running", "Used"]);
        // When use cannot be read, every simulator is still listed.
        assert_eq!(names(None), ["Running", "Used", "Fresh"]);
    }
}
