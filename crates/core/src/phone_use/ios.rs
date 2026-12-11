//! The Expo simulator helper handles the `SimulatorKit` input path used by T3.
//! Run its loopback-only mode and keep its discovery state private to this host connection.
use super::{Key, Orientation, Point, driver::Driver};
use agent_runtime::{Pipe, create_target_directory, remove_target_directory};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{sync::Mutex, task::JoinHandle};

const PACKAGE: &str = "@expo/serve-sim@0.14.6";
const ENTRY: &str = "node_modules/@expo/serve-sim/dist/serve-sim.js";

#[derive(Default)]
pub(super) struct Hid {
    helpers: Mutex<BTreeMap<String, Helper>>,
    setup: Mutex<()>,
}

struct Helper {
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
            .map(|home| PathBuf::from(home).join(".dogcodes/phone-use/serve-sim-0.14.6"))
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
        Ok(Self::prefix(driver)?.join(ENTRY))
    }

    pub(super) async fn setup(&self, driver: &Driver) -> Result<(), String> {
        let _setup = self.setup.lock().await;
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
        let mut command = driver.command("npm");
        command
            .args([
                "install",
                "--no-audit",
                "--no-fund",
                "--ignore-scripts",
                "--prefix",
            ])
            .arg(&prefix)
            .arg(PACKAGE);
        driver
            .run_with_deadline(&mut command, Duration::from_secs(150))
            .await?;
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
        let mut helpers = self.helpers.lock().await;
        if let Some(helper) = helpers
            .get(id)
            .filter(|helper| !helper.worker.is_finished())
        {
            return Ok((helper.state.clone(), helper.port));
        }
        if let Some(old) = helpers.remove(id) {
            let _ = remove_target_directory(&driver.target, &old.state).await;
        }
        let state = create_target_directory(&driver.target)
            .await
            .map_err(|e| e.to_string())?;
        let start = async {
            let mut command = Self::command(driver, &state)?;
            command
                .args([
                    "--no-preview",
                    "--host",
                    "127.0.0.1",
                    "--mjpeg-fps",
                    "15",
                    "-q",
                    id,
                ])
                .stdio(Pipe::Null, Pipe::Null, Pipe::Null);
            let mut child = command.spawn().map_err(|e| e.to_string())?;
            // If the caller cancels during startup, dropping this child retires the helper.
            for _ in 0..24 {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let mut query = Self::command(driver, &state)?;
                query.args(["--list", id, "-q"]);
                let result = driver
                    .run_with_deadline(&mut query, Duration::from_secs(2))
                    .await;
                if let Ok(bytes) = result
                    && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
                    && value["device"] == id
                    && value["running"] == true
                    && let Some(port) = value["port"]
                        .as_u64()
                        .and_then(|port| u16::try_from(port).ok())
                {
                    return Ok((
                        port,
                        tokio::spawn(async move {
                            let _ = child.wait().await;
                        }),
                    ));
                }
                if matches!(
                    tokio::time::timeout(Duration::ZERO, child.wait()).await,
                    Ok(Ok(_))
                ) {
                    break;
                }
            }
            Err("iOS input isn't ready. Set up the iOS controls on this device host.".to_owned())
        }
        .await;
        match start {
            Ok((port, worker)) => {
                helpers.insert(
                    id.into(),
                    Helper {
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
        if let Some(helper) = self.helpers.lock().await.remove(id) {
            helper.worker.abort();
            let _ = remove_target_directory(&driver.target, &helper.state).await;
        }
    }

    async fn send(&self, driver: &Driver, id: &str, args: &[&str]) -> Result<(), String> {
        let (state, _) = self.start(driver, id).await?;
        let mut command = Self::command(driver, &state)?;
        command.args(args).args(["-d", id, "-q"]);
        driver
            .run_with_deadline(&mut command, Duration::from_secs(15))
            .await?;
        Ok(())
    }

    pub(super) async fn gesture(
        &self,
        driver: &Driver,
        id: &str,
        start: Point,
        end: Point,
        screen: (u32, u32),
    ) -> Result<(), String> {
        let (x, y) = start.pixels(screen);
        let (ex, ey) = end.pixels(screen);
        if x.abs_diff(ex) <= 6 && y.abs_diff(ey) <= 6 {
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
        for step in 1..=12 {
            let ratio = f64::from(step) / 12.0;
            events.push(json!({"type":"move","x":start.x+(end.x-start.x)*ratio,"y":start.y+(end.y-start.y)*ratio}));
        }
        events.push(json!({"type":"end","x":end.x,"y":end.y}));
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
            Key::Home => self.send(driver, id, &["button", "home"]).await,
            Key::Recents => self.send(driver, id, &["button", "app_switcher"]).await,
            Key::Lock => self.send(driver, id, &["button", "lock"]).await,
            Key::Back => {
                self.gesture(
                    driver,
                    id,
                    Point { x: 0.01, y: 0.5 },
                    Point { x: 0.45, y: 0.5 },
                    (1000, 1000),
                )
                .await
            }
            Key::Enter => self.text(driver, id, "\n").await,
        }
    }

    pub(super) async fn text(&self, driver: &Driver, id: &str, text: &str) -> Result<(), String> {
        let (state, _) = self.start(driver, id).await?;
        let mut command = Self::command(driver, &state)?;
        command.args(["type", "-d", id, "-q", "--", text]);
        driver
            .run_with_deadline(&mut command, Duration::from_secs(15))
            .await?;
        Ok(())
    }

    pub(super) async fn preview_port(&self, driver: &Driver, id: &str) -> Result<u16, String> {
        self.start(driver, id).await.map(|(_, port)| port)
    }

    /// A one-shot helper command, such as `ui` or `permissions`, that needs no stream.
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
        let (_, port) = self.start(driver, id).await?;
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
