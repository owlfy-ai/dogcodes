//! Local simulator control. The frontend can only address simulators, not attached phones.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{ffi::OsString, path::PathBuf, time::Duration};
use tokio::process::Command;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Platform {
    Ios,
    Android,
}

#[derive(Serialize)]
struct Device {
    platform: Platform,
    id: String,
    name: String,
    ready: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub(crate) enum PhoneCall {
    List,
    Boot {
        id: String,
    },
    Frame {
        platform: Platform,
        id: String,
    },
    Gesture {
        id: String,
        start: Point,
        end: Point,
    },
}

#[derive(Deserialize)]
pub(crate) struct Point {
    x: u32,
    y: u32,
}

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

async fn run(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = Command::new(program);
    command.args(args).kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(15), command.output())
        .await
        .map_err(|_| "Simulator command timed out.")?
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

fn adb() -> OsString {
    let tool = if cfg!(windows) { "adb.exe" } else { "adb" };
    let sdk_tool = |root: OsString| PathBuf::from(root).join("platform-tools").join(tool);
    ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(sdk_tool)
        .chain(std::env::var_os("HOME").map(|home| {
            sdk_tool(
                PathBuf::from(home)
                    .join("Library/Android/sdk")
                    .into_os_string(),
            )
        }))
        .chain(
            std::env::var_os("LOCALAPPDATA")
                .map(|home| sdk_tool(PathBuf::from(home).join("Android/Sdk").into_os_string())),
        )
        .find(|path| path.is_file())
        .map(PathBuf::into_os_string)
        .unwrap_or_else(|| tool.into())
}

fn emulator_id(id: &str) -> bool {
    id.strip_prefix("emulator-")
        .is_some_and(|port| port.parse::<u16>().is_ok() && port.bytes().all(|c| c.is_ascii_digit()))
}

fn ios_devices(bytes: &[u8]) -> Result<Vec<Device>, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let runtimes = value["devices"].as_object().ok_or("No iOS runtimes.")?;
    Ok(runtimes
        .iter()
        .filter(|(runtime, _)| runtime.starts_with("com.apple.CoreSimulator.SimRuntime.iOS-"))
        .flat_map(|(_, devices)| devices.as_array().into_iter().flatten())
        .filter(|device| device["isAvailable"].as_bool() == Some(true))
        .filter_map(|device| {
            Some(Device {
                platform: Platform::Ios,
                id: device["udid"].as_str()?.into(),
                name: device["name"].as_str()?.into(),
                ready: device["state"].as_str()? == "Booted",
            })
        })
        .collect())
}

fn android_devices(bytes: &[u8]) -> Vec<Device> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let id = fields.next()?;
            if !emulator_id(id) || fields.next()? != "device" {
                return None;
            }
            let name = fields
                .find_map(|field| field.strip_prefix("model:"))
                .unwrap_or(id)
                .replace('_', " ");
            Some(Device {
                platform: Platform::Android,
                id: id.into(),
                name,
                ready: true,
            })
        })
        .collect()
}

async fn ios_list() -> Result<Vec<Device>, String> {
    if !cfg!(target_os = "macos") {
        return Err("iOS Simulator requires macOS.".into());
    }
    ios_devices(
        &run(
            "xcrun",
            &["simctl", "list", "devices", "available", "--json"],
        )
        .await?,
    )
}

async fn android_list() -> Result<Vec<Device>, String> {
    Ok(android_devices(&run(adb(), &["devices", "-l"]).await?))
}

fn validate_ios(id: &str) -> Result<(), String> {
    if !cfg!(target_os = "macos") || uuid::Uuid::parse_str(id).is_err() {
        return Err("Invalid iOS simulator.".into());
    }
    Ok(())
}

async fn screenshot(platform: Platform, id: &str) -> Result<Value, String> {
    let bytes = match platform {
        Platform::Ios => {
            validate_ios(id)?;
            let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
            let path = dir.path().join("screen.png");
            run(
                "xcrun",
                &[
                    "simctl",
                    "io",
                    id,
                    "screenshot",
                    "--type=png",
                    path.to_str().ok_or("Invalid screenshot path.")?,
                ],
            )
            .await?;
            if std::fs::metadata(&path)
                .map_err(|error| error.to_string())?
                .len()
                > MAX_FRAME_BYTES as u64
            {
                return Err("Simulator screenshot is too large.".into());
            }
            std::fs::read(path).map_err(|error| error.to_string())?
        }
        Platform::Android => {
            if !emulator_id(id) {
                return Err("Invalid Android emulator.".into());
            }
            run(adb(), &["-s", id, "exec-out", "screencap", "-p"]).await?
        }
    };
    if bytes.len() > MAX_FRAME_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Simulator screenshot is unavailable.".into());
    }
    Ok(json!({"image": STANDARD.encode(bytes)}))
}

pub(crate) async fn call(call: PhoneCall) -> Result<Value, String> {
    match call {
        PhoneCall::List => {
            let (ios, android) = tokio::join!(ios_list(), android_list());
            let available = ios.is_ok() || android.is_ok();
            let mut devices = ios.unwrap_or_default();
            devices.extend(android.unwrap_or_default());
            devices.sort_by_key(|device| {
                (!device.ready, device.name.to_lowercase(), device.id.clone())
            });
            Ok(json!({"devices":devices,"available":available}))
        }
        PhoneCall::Boot { id } => {
            validate_ios(&id)?;
            run("xcrun", &["simctl", "boot", &id]).await?;
            Ok(Value::Null)
        }
        PhoneCall::Frame { platform, id } => screenshot(platform, &id).await,
        PhoneCall::Gesture { id, start, end } => {
            if !emulator_id(&id)
                || [start.x, start.y, end.x, end.y]
                    .into_iter()
                    .any(|coordinate| coordinate > 8191)
            {
                return Err("Invalid Android gesture.".into());
            }
            let (x, y) = (start.x.to_string(), start.y.to_string());
            if start.x.abs_diff(end.x) <= 6 && start.y.abs_diff(end.y) <= 6 {
                run(adb(), &["-s", &id, "shell", "input", "tap", &x, &y]).await?;
            } else {
                run(
                    adb(),
                    &[
                        "-s",
                        &id,
                        "shell",
                        "input",
                        "swipe",
                        &x,
                        &y,
                        &end.x.to_string(),
                        &end.y.to_string(),
                        "300",
                    ],
                )
                .await?;
            }
            Ok(Value::Null)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_authorized_emulators() {
        let devices = android_devices(b"List of devices attached\nemulator-5554 device model:Pixel_9\nemulator-5556 offline\nUSBserial device model:Phone\n");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "Pixel 9");
        assert!(!emulator_id("emulator-+5554"));
    }

    #[test]
    fn lists_available_ios_devices_and_boot_state() {
        let devices = ios_devices(br#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-27-0":[{"isAvailable":true,"udid":"a","name":"iPhone","state":"Booted"},{"isAvailable":false,"udid":"b","name":"Unavailable","state":"Shutdown"}],"com.apple.CoreSimulator.SimRuntime.tvOS-27-0":[{"isAvailable":true,"udid":"c","name":"TV","state":"Booted"}]}}"#).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "a");
        assert!(devices[0].ready);
    }
}
