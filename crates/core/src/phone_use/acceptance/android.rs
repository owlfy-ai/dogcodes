use super::{
    Case, DeviceRef, Driver, Duration, Instant, OwnedChild, Path, PathBuf, Platform, Stdio, Step,
    application, command, elements, locate, output, screenshot, sleep, timeout, unavailable,
};
use std::{fs, net::TcpListener};
use uuid::Uuid;

fn system_image(sdk: &Path) -> Result<(String, &'static str, &'static str), String> {
    let abi = if cfg!(target_arch = "aarch64") {
        "arm64-v8a"
    } else {
        "x86_64"
    };
    let images = sdk.join("system-images");
    // A fresh AVD uses only SDK system images, never an existing user's data disk.
    let mut versions = fs::read_dir(&images)
        .map_err(|_| unavailable("Android system images missing"))?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let api = name
                .strip_prefix("android-")?
                .split('.')
                .map(|n| n.parse::<u16>().ok())
                .collect::<Option<Vec<_>>>()?;
            Some((api, name))
        })
        .collect::<Vec<_>>();
    versions.sort_unstable_by(|a, b| b.cmp(a));
    for flavor in ["google_apis", "default", "google_apis_playstore"] {
        for (_, v) in &versions {
            if images
                .join(v)
                .join(flavor)
                .join(abi)
                .join("system.img")
                .is_file()
            {
                return Ok((v.clone(), flavor, abi));
            }
        }
    }
    Err(unavailable("No compatible Android system image"))
}

async fn build(
    sdk: &Path,
    dir: &Path,
    is_flutter: bool,
) -> Result<(PathBuf, String, String), String> {
    let mut cmd = if is_flutter {
        let mut c = command(dir, super::flutter());
        c.args([
            "build",
            "apk",
            "--debug",
            "--no-pub",
            "--target-platform",
            if cfg!(target_arch = "aarch64") {
                "android-arm64"
            } else {
                "android-x64"
            },
        ]);
        crate::workflow::journey::flutter(&mut c, true);
        c
    } else {
        let mut c = command(
            dir,
            dir.join(if cfg!(windows) {
                "gradlew.bat"
            } else {
                "gradlew"
            }),
        );
        c.args(["--no-daemon", "--offline", ":app:assembleDebug"]);
        c
    };
    cmd.env("ANDROID_HOME", sdk).env("ANDROID_SDK_ROOT", sdk);
    let java = Path::new("/Applications/Android Studio.app/Contents/jbr/Contents/Home");
    if java.is_dir() && std::env::var_os("JAVA_HOME").is_none() {
        cmd.env("JAVA_HOME", java);
    }
    output(cmd, "Android debug build").await?;
    let apk = dir.join(if is_flutter {
        "build/app/outputs/flutter-apk/app-debug.apk"
    } else {
        "app/build/outputs/apk/debug/app-debug.apk"
    });
    if !apk.is_file() || apk.canonicalize().ok().as_ref() != Some(&apk) {
        return Err("Android build did not produce a local app-debug.apk".into());
    }
    let aapt = fs::read_dir(sdk.join("build-tools"))
        .map_err(unavailable)?
        .flatten()
        .map(|e| {
            e.path()
                .join(if cfg!(windows) { "aapt.exe" } else { "aapt" })
        })
        .filter(|p| p.is_file())
        .max()
        .ok_or_else(|| unavailable("Android build-tools missing"))?;
    let mut inspect = command(dir, aapt);
    inspect.args(["dump", "badging"]).arg(&apk);
    let manifest = output(inspect, "Android APK inspection").await?;
    let entry = |key: &str| -> Result<String, String> {
        let value = manifest
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|s| s.split_once('\''))
            .ok_or("Missing APK launcher")?
            .0;
        application(value)?;
        Ok(value.into())
    };
    Ok((
        apk,
        entry("package: name='")?,
        entry("launchable-activity: name='")?,
    ))
}

struct Avd {
    device: DeviceRef,
    name: String,
    _home: tempfile::TempDir,
}

impl Avd {
    fn start(sdk: &Path) -> Result<(Self, OwnedChild), String> {
        let (target, tag, abi) = system_image(sdk)?;
        let arch = if abi == "arm64-v8a" {
            "arm64"
        } else {
            "x86_64"
        };
        let home = tempfile::tempdir().map_err(unavailable)?;
        let name = format!("DogCodes-{}", Uuid::new_v4().simple());
        let path = home.path().join(format!("{name}.avd"));
        fs::create_dir(&path).map_err(unavailable)?;
        fs::write(
            home.path().join(format!("{name}.ini")),
            format!(
                "avd.ini.encoding=UTF-8\npath={}\ntarget={target}\n",
                path.display()
            ),
        )
        .map_err(unavailable)?;
        fs::write(
            path.join("config.ini"),
            format!(
                "avd.ini.encoding=UTF-8
AvdId={name}
avd.ini.displayname={name}
abi.type={abi}
hw.cpu.arch={arch}
hw.cpu.ncore=2
hw.ramSize=2048
hw.lcd.density=320
hw.lcd.width=720
hw.lcd.height=1440
hw.gpu.enabled=yes
hw.gpu.mode=auto
hw.keyboard=yes
image.sysdir.1=system-images/{target}/{tag}/{abi}/
tag.id={tag}
target={target}
disk.dataPartition.size=3G
"
            ),
        )
        .map_err(unavailable)?;
        let port = (5554..=5682u16)
            .step_by(2)
            .find(|p| {
                TcpListener::bind(("127.0.0.1", *p)).is_ok()
                    && TcpListener::bind(("127.0.0.1", p + 1)).is_ok()
            })
            .ok_or_else(|| unavailable("No free emulator port"))?;
        let mut launch = command(
            home.path(),
            sdk.join(if cfg!(windows) {
                "emulator/emulator.exe"
            } else {
                "emulator/emulator"
            }),
        );
        launch
            .env("ANDROID_HOME", sdk)
            .env("ANDROID_AVD_HOME", home.path())
            .args([
                "-avd",
                &name,
                "-port",
                &port.to_string(),
                "-no-window",
                "-no-audio",
                "-no-snapshot",
                "-no-boot-anim",
                "-camera-back",
                "none",
                "-camera-front",
                "none",
                "-no-metrics",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            launch.args(["-gpu", "host"]);
        }
        let child = OwnedChild::spawn_without_terminal(launch).map_err(unavailable)?;
        Ok((
            Self {
                device: DeviceRef {
                    platform: Platform::Android,
                    id: format!("emulator-{port}"),
                },
                name,
                _home: home,
            },
            child,
        ))
    }

    async fn owned(&self, driver: &Driver) -> Result<(), String> {
        let response = driver
            .run(
                driver.adb_program().await?,
                &["-s", &self.device.id, "emu", "avd", "name"],
            )
            .await?;
        if String::from_utf8_lossy(&response).lines().next() != Some(&self.name) {
            return Err("Unexpected emulator identity".into());
        }
        Ok(())
    }

    async fn boot(&self, driver: &Driver) -> Result<(), String> {
        let wait = async {
            loop {
                if let Ok(()) = self.owned(driver).await
                    && let Ok(bytes) = driver
                        .shell(&self.device, &["getprop", "sys.boot_completed"])
                        .await
                    && String::from_utf8_lossy(&bytes).trim() == "1"
                {
                    return;
                }
                sleep(Duration::from_secs(1)).await;
            }
        };
        timeout(Duration::from_mins(2), wait)
            .await
            .map_err(|_| unavailable("Dedicated Android emulator did not boot"))
    }

    async fn exercise(
        &self,
        driver: &Driver,
        root: &Path,
        cases: &[Case],
        apk: &Path,
        app: &str,
        activity: &str,
    ) -> Result<Vec<String>, String> {
        let device = &self.device;
        let access = driver.access(device);
        let _operations = access.operations.lock().await;
        let session = Uuid::new_v4();
        let mut changes = access
            .authorize(session, true, false)
            .map_err(unavailable)?;
        let work = async {
            self.owned(driver).await.map_err(unavailable)?;
            driver.install(device, apk).await.map_err(unavailable)?;
            driver
                .shell(device, &["input", "keyevent", "KEYCODE_WAKEUP"])
                .await
                .map_err(unavailable)?;
            driver
                .shell(device, &["wm", "dismiss-keyguard"])
                .await
                .map_err(unavailable)?;
            let mut results = Vec::new();
            for case in cases {
                let id = &case.id;
                self.owned(driver).await.map_err(unavailable)?;
                driver
                    .shell(
                        device,
                        &["am", "start", "-S", "-n", &format!("{app}/{activity}")],
                    )
                    .await
                    .map_err(|_| format!("{id} unable to launch {app}"))?;
                let result = self.steps(driver, case, app).await;
                self.owned(driver).await.map_err(unavailable)?;
                screenshot(driver, device, root, id).await?;
                let trace = result?;
                results.push(format!("{} Android · {app} · {trace}", case.id));
            }
            Ok(results)
        };
        tokio::select! {
            biased;
            _=changes.changed()=> Err(unavailable("User took control")),
            result=work=>result,
        }
    }

    async fn steps(&self, driver: &Driver, case: &Case, app: &str) -> Result<String, String> {
        let mut history = vec![];
        let exploring = case.steps.is_empty();
        for index in 0..if exploring {
            crate::workflow::exploration::MAX_ACTIONS
        } else {
            case.steps.len()
        } {
            let selected;
            let step = if exploring {
                let until = Instant::now() + Duration::from_secs(30);
                let snapshot = loop {
                    sleep(Duration::from_millis(700)).await;
                    self.owned(driver).await.map_err(unavailable)?;
                    let current = driver
                        .android_xml(&self.device)
                        .await
                        .map(|xml| elements::android_for_app(&xml, Some(app)));
                    if let Ok(snapshot) = current
                        && snapshot.elements.iter().any(|e| !e.label.trim().is_empty())
                    {
                        break snapshot;
                    }
                    if Instant::now() >= until {
                        return Err(unavailable("No labelled controls in foreground app"));
                    }
                };
                selected = super::observe(case, &snapshot, &mut history).await?;
                &selected
            } else {
                &case.steps[index]
            };
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                self.owned(driver).await.map_err(unavailable)?;
                if let Ok(xml) = driver.android_xml(&self.device).await {
                    let snapshot = elements::android_for_app(&xml, Some(app));
                    if let Some(point) = locate(&snapshot, step) {
                        if matches!(step, Step::Tap { .. }) {
                            self.owned(driver).await.map_err(unavailable)?;
                            driver
                                .gesture(&self.device, point, point, snapshot.screen, 40)
                                .await
                                .map_err(unavailable)?;
                            sleep(Duration::from_millis(350)).await;
                        }
                        break;
                    }
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{} Android step {}: missing or ambiguous visible label {:?}",
                        case.id,
                        index + 1,
                        step.text()
                    ));
                }
                sleep(Duration::from_millis(400)).await;
            }
            if matches!(step, Step::Expect { .. }) && (exploring || index + 1 == case.steps.len()) {
                return Ok(if exploring {
                    history.join(" → ")
                } else {
                    format!("{} steps · visible: {}", case.steps.len(), step.text())
                });
            }
        }
        Err(format!("{} exploration exhausted: {history:?}", case.id))
    }
}

pub(super) async fn execute(
    driver: &Driver,
    dir: &Path,
    root: &Path,
    cases: &[Case],
    is_flutter: bool,
) -> Result<Vec<String>, String> {
    let sdk_path = PathBuf::from(driver.adb_program().await.map_err(unavailable)?);
    let sdk = sdk_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| unavailable("Android SDK missing"))?;
    system_image(sdk)?;
    let (apk, app, activity) = build(sdk, dir, is_flutter).await?;
    let (avd, mut child) = Avd::start(sdk)?;
    let work = async {
        avd.boot(driver).await?;
        avd.exercise(driver, root, cases, &apk, &app, &activity)
            .await
    };
    let result = tokio::select! {
        biased;
        _ = child.wait() => Err(unavailable("Dedicated Android emulator exited")),
        result = work => result,
    };
    driver.android_input.close(&avd.device.id).await;
    child.terminate().await.map_err(unavailable)?;
    result
}
