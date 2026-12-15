//! Only freshly allocated `CoreSimulator` UDIDs are eligible for acceptance.
//! Reuse the same per-UDID Phone Use inspector, gesture and screenshot paths.
use super::{
    Case, DeviceRef, Driver, Duration, Instant, Path, PathBuf, Platform, Step, application,
    command, elements, locate, native_project, output, screenshot, sleep, unavailable,
};
use serde_json::Value;
use std::sync::Arc;

async fn build(dir: &Path, is_flutter: bool) -> Result<(PathBuf, String), String> {
    let products = if is_flutter {
        let mut cmd = command(dir, super::flutter());
        cmd.args(["build", "ios", "--debug", "--simulator", "--no-pub"]);
        crate::workflow::journey::flutter(&mut cmd, false);
        output(cmd, "Flutter iOS simulator build").await?;
        dir.join("build/ios/iphonesimulator")
    } else {
        let project = native_project(dir, "xcodeproj").ok_or("Require one iOS project")?;
        let scheme = project
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.starts_with('-'))
            .ok_or("Invalid iOS scheme")?;
        let derived = dir.join(".dogcodes-derived");
        std::fs::create_dir(&derived).map_err(unavailable)?;
        let mut cmd = command(dir, "xcodebuild");
        cmd.arg("-project")
            .arg(&project)
            .args([
                "-scheme",
                scheme,
                "-configuration",
                "Debug",
                "-destination",
                "generic/platform=iOS Simulator",
                "-derivedDataPath",
            ])
            .arg(&derived)
            .args([
                "-disableAutomaticPackageResolution",
                "CODE_SIGNING_ALLOWED=NO",
                "build",
            ]);
        output(cmd, "Xcode simulator build").await?;
        derived.join("Build/Products/Debug-iphonesimulator")
    };
    let app = native_project(&products, "app").ok_or("Require one built simulator app")?;
    if app.canonicalize().ok().as_ref() != Some(&app) {
        return Err("Invalid simulator bundle".into());
    }
    let mut plist = command(dir, "/usr/bin/plutil");
    plist
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(app.join("Info.plist"));
    let bundle = output(plist, "Check simulator app bundle")
        .await?
        .trim()
        .to_owned();
    application(&bundle)?;
    Ok((app, bundle))
}

struct Simulator {
    driver: Arc<Driver>,
    device: DeviceRef,
    released: bool,
}

async fn release(driver: &Driver, id: &str) -> Result<(), String> {
    driver.ios.close(driver, id).await;
    let _ = driver.simctl(&["shutdown", id]).await;
    driver.simctl(&["delete", id]).await.map_err(unavailable)?;
    Ok(())
}

impl Drop for Simulator {
    fn drop(&mut self) {
        if !self.released
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            let driver = self.driver.clone();
            let id = self.device.id.clone();
            handle.spawn(async move {
                let _ = release(&driver, &id).await;
            });
        }
    }
}

impl Simulator {
    async fn create(driver: &Arc<Driver>) -> Result<Self, String> {
        let listing = driver
            .simctl(&["list", "runtimes", "available", "--json"])
            .await?;
        let data: Value =
            serde_json::from_slice(&listing).map_err(|_| "Invalid runtime listing")?;
        let (runtime, model) = data["runtimes"]
            .as_array()
            .into_iter()
            .flatten()
            .rev()
            .find_map(|entry| {
                let runtime = entry["identifier"]
                    .as_str()?
                    .strip_prefix("com.apple.CoreSimulator.SimRuntime.iOS-")?;
                let model = entry["supportedDeviceTypes"]
                    .as_array()?
                    .iter()
                    .find_map(|m| {
                        m["identifier"].as_str().filter(|id| {
                            id.starts_with("com.apple.CoreSimulator.SimDeviceType.iPhone-")
                        })
                    })?;
                Some((
                    format!("com.apple.CoreSimulator.SimRuntime.iOS-{runtime}"),
                    model,
                ))
            })
            .ok_or("No installed iOS Simulator runtime for iPhone")?;
        let name = format!("DogCodes-{}", uuid::Uuid::new_v4().simple());
        let udid = driver.simctl(&["create", &name, model, &runtime]).await?;
        let id = String::from_utf8_lossy(&udid).trim().to_owned();
        let device = DeviceRef {
            platform: Platform::Ios,
            id,
        }
        .normalized()?;
        Ok(Self {
            driver: driver.clone(),
            device,
            released: false,
        })
    }

    async fn exercise(
        &self,
        dir: &Path,
        root: &Path,
        cases: &[Case],
        app: &Path,
        bundle: &str,
    ) -> Result<Vec<String>, String> {
        let driver = &self.driver;
        let device = &self.device;
        let id = device.ios_id()?;
        let access = driver.access(device);
        let _operations = access.operations.lock().await;
        let mut changes = access
            .authorize(uuid::Uuid::new_v4(), true, false)
            .map_err(unavailable)?;
        let work = async {
            let mut boot = command(dir, "xcrun");
            boot.args(["simctl", "bootstatus", id, "-b"]);
            output(boot, "Boot dedicated iOS Simulator")
                .await
                .map_err(unavailable)?;
            driver.install(device, app).await.map_err(unavailable)?;
            let mut results = vec![];
            for case in cases {
                driver
                    .simctl(&["launch", "--terminate-running-process", id, bundle])
                    .await
                    .map_err(|_| format!("{} Failed to launch {bundle}", case.id))?;
                let result = async {
                    driver
                        .ios
                        .prepare_inspector(driver, id, bundle)
                        .await
                        .map_err(unavailable)?;
                    let mut history = vec![];
                    let exploring = case.steps.is_empty();
                    for i in 0..if exploring {
                        crate::workflow::exploration::MAX_ACTIONS
                    } else {
                        case.steps.len()
                    } {
                        let selected;
                        let step = if exploring {
                            let until = Instant::now() + Duration::from_secs(30);
                            let snapshot = loop {
                                sleep(Duration::from_millis(700)).await;
                                let current = driver
                                    .ios
                                    .snapshot(driver, id, bundle)
                                    .await
                                    .map(|tree| elements::ios_reader(&tree));
                                if let Ok(snapshot) = current
                                    && snapshot.elements.iter().any(|e| !e.label.trim().is_empty())
                                {
                                    break snapshot;
                                }
                                if Instant::now() >= until {
                                    return Err(unavailable(
                                        "No labelled controls in foreground app",
                                    ));
                                }
                            };
                            selected = super::observe(case, &snapshot, &mut history).await?;
                            &selected
                        } else {
                            &case.steps[i]
                        };
                        let deadline = Instant::now() + Duration::from_secs(25);
                        loop {
                            let tree = driver
                                .ios
                                .snapshot(driver, id, bundle)
                                .await
                                .map_err(unavailable)?;
                            let snapshot = elements::ios_reader(&tree);
                            if let Some(point) = locate(&snapshot, step) {
                                if matches!(step, Step::Tap { .. }) {
                                    driver
                                        .gesture(device, point, point, snapshot.screen, 40)
                                        .await
                                        .map_err(unavailable)?;
                                    sleep(Duration::from_millis(400)).await;
                                }
                                break;
                            }
                            if Instant::now() >= deadline {
                                return Err(format!(
                                    "{} iOS step {}: missing or ambiguous visible label {:?}",
                                    case.id,
                                    i + 1,
                                    step.text()
                                ));
                            }
                            sleep(Duration::from_millis(400)).await;
                        }
                        if matches!(step, Step::Expect { .. })
                            && (exploring || i + 1 == case.steps.len())
                        {
                            return Ok(if exploring {
                                history.join(" → ")
                            } else {
                                format!("{} steps · visible: {}", case.steps.len(), step.text())
                            });
                        }
                    }
                    Err(format!("{} exploration exhausted: {history:?}", case.id))
                }
                .await;
                screenshot(driver, device, root, &case.id).await?;
                let trace = result?;
                results.push(format!("{} iOS · {bundle} · {trace}", case.id));
            }
            Ok(results)
        };
        tokio::select! {
            biased;
            _=changes.changed()=>Err(unavailable("User took control")),
            result=work=>result,
        }
    }
}

pub(super) async fn execute(
    driver: &Arc<Driver>,
    dir: &Path,
    root: &Path,
    cases: &[Case],
    is_flutter: bool,
) -> Result<Vec<String>, String> {
    let status = super::super::ios::Hid::status(driver).await;
    if status["reader"] != true || status["input"] != true {
        return Err(unavailable(
            "Install or repair iOS components in Device sources",
        ));
    }
    let (app, bundle) = build(dir, is_flutter).await?;
    let mut sim = Simulator::create(driver).await.map_err(unavailable)?;
    let result = sim.exercise(dir, root, cases, &app, &bundle).await;
    release(driver, &sim.device.id).await?;
    sim.released = true;
    result
}
