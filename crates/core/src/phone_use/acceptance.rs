//! Trusted local builds only. A test may specify visible labels, never an app,
//! device, URL, build command, package path, coordinates, or shell arguments.
mod android;
mod ios;

use super::{DeviceRef, Driver, Platform, application, elements};
use process_scope::OwnedChild;
use serde::Deserialize;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    process::Command,
    time::{Instant, sleep, timeout},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Tap { text: String },
    Expect { text: String },
}
impl Step {
    fn text(&self) -> &str {
        match self {
            Self::Tap { text } | Self::Expect { text } => text,
        }
    }
}

fn parse(cases: &[Value]) -> Result<Vec<Case>, String> {
    let mut ids = std::collections::BTreeSet::new();
    if cases.is_empty() || cases.len() > 12 {
        return Err("Invalid phone case count".into());
    }
    let mut parsed = Vec::new();
    for value in cases {
        let case: Case = serde_json::from_value(value.clone())
            .map_err(|_| "Expected phone tap/expect steps with text")?;
        let valid_id = matches!(
            case.id.as_bytes(),
            [b'D', b'C', b'0', b'1'..=b'9'] | [b'D', b'C', b'1', b'0'..=b'2']
        );
        if !valid_id || !ids.insert(case.id.clone()) {
            return Err("Expected unique phone case IDs DC01–DC12".into());
        }
        if case.steps.is_empty() && crate::workflow::exploration::enabled(&case.id) {
            parsed.push(case);
            continue;
        }
        if !(2..=32).contains(&case.steps.len())
            || !case
                .steps
                .iter()
                .any(|step| matches!(step, Step::Tap { .. }))
            || !matches!(case.steps.last(), Some(Step::Expect { .. }))
            || case.steps.iter().any(|step| {
                let s = step.text();
                s.trim().is_empty() || s.chars().count() > 120 || s.chars().any(char::is_control)
            })
        {
            return Err(format!(
                "{} requires a tap and a final visible assertion",
                case.id
            ));
        }
        parsed.push(case);
    }
    Ok(parsed)
}

fn unavailable(reason: impl std::fmt::Display) -> String {
    format!("unavailable:Phone Use {reason}")
}

fn command(root: &Path, program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(root)
        .env_clear()
        .env("CI", "1")
        .env("FLUTTER_SUPPRESS_ANALYTICS", "true")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    for key in [
        "HOME",
        "PATH",
        "TMPDIR",
        "LANG",
        "USERPROFILE",
        "SystemRoot",
        "TEMP",
        "TMP",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "JAVA_HOME",
        "PUB_CACHE",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "DEVELOPER_DIR",
    ] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    if let Some(path) = agent_runtime::current_path() {
        cmd.env("PATH", path);
    }
    cmd
}

async fn output(mut cmd: Command, label: &str) -> Result<String, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = OwnedChild::spawn_without_terminal(cmd)
        .map_err(|_| unavailable(format!("{label} not installed")))?;
    let out = timeout(
        Duration::from_mins(8),
        child.quick_retirement().wait_with_output(4 * 1024 * 1024),
    )
    .await
    .map_err(|_| unavailable(format!("{label} timed out")))?
    .map_err(|_| unavailable(format!("{label} interrupted")))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let text = format!("{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        let tail = text
            .chars()
            .skip(text.chars().count().saturating_sub(1800))
            .collect::<String>();
        return Err(format!("{label} failed: {tail}"));
    }
    Ok(stdout.into_owned())
}

pub(crate) fn flutter() -> PathBuf {
    let program = if cfg!(windows) {
        "flutter.bat"
    } else {
        "flutter"
    };
    [
        std::env::var_os("FLUTTER_ROOT").map(PathBuf::from),
        std::env::var_os("HOME")
            .map(|p| PathBuf::from(p).join(".local/share/dogcodes-toolchains/flutter")),
    ]
    .into_iter()
    .flatten()
    .map(|d| d.join("bin").join(program))
    .find(|p| p.is_file())
    .unwrap_or_else(|| program.into())
}

fn native_project(root: &Path, ext: &str) -> Option<PathBuf> {
    let mut paths = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == ext) && p.is_dir() && !p.is_symlink());
    let first = paths.next()?;
    paths.next().is_none().then_some(first)
}

/// The plan must pin this result before the test author can contribute a case.
pub(crate) fn platform(root: &Path) -> Option<Platform> {
    if root.join("pubspec.yaml").is_file() {
        if root
            .join("android/app/src/main/AndroidManifest.xml")
            .is_file()
        {
            return Some(Platform::Android);
        }
        if root.join("ios/Runner.xcodeproj/project.pbxproj").is_file() {
            return Some(Platform::Ios);
        }
    }
    if root.join("app/src/main/AndroidManifest.xml").is_file()
        && ["settings.gradle.kts", "settings.gradle"]
            .iter()
            .any(|p| root.join(p).is_file())
    {
        return Some(Platform::Android);
    }
    let project = native_project(root, "xcodeproj")?;
    let manifest = std::fs::read_to_string(project.join("project.pbxproj")).ok()?;
    (manifest.contains("iphoneos") || manifest.contains("IPHONEOS_DEPLOYMENT_TARGET"))
        .then_some(Platform::Ios)
}

pub(crate) async fn verify(
    core: &crate::Core,
    root: &Path,
    cases: &[Value],
) -> Result<Vec<String>, String> {
    let driver = core.phone_use.driver(None).map_err(unavailable)?;
    run(&driver, root, cases).await
}

async fn checkout(root: &Path) -> Result<tempfile::TempDir, String> {
    let tmp = tempfile::tempdir().map_err(unavailable)?;
    let dir = tmp.path().canonicalize().map_err(unavailable)?;
    // Flutter and Gradle create additional files, even in a clean checkout.
    // Build only the verified index in a disposable copy.
    let mut copy = command(root, "git");
    copy.args(["checkout-index", "--all"])
        .arg(format!("--prefix={}/", dir.display()));
    output(copy, "checkout-index").await.map_err(unavailable)?;
    Ok(tmp)
}

pub(crate) async fn flutter_project(root: &Path) -> Result<tempfile::TempDir, String> {
    let tmp = checkout(root).await?;
    let dir = tmp.path();
    if !dir.join("pubspec.yaml").is_file() {
        return Err(unavailable("Missing Flutter project manifest"));
    }
    let mut deps = command(dir, flutter());
    deps.args(["pub", "get", "--offline"]);
    if dir.join("pubspec.lock").is_file() {
        deps.arg("--enforce-lockfile");
    }
    output(deps, "Flutter dependencies")
        .await
        .map_err(unavailable)?;
    Ok(tmp)
}

async fn run(driver: &Arc<Driver>, root: &Path, cases: &[Value]) -> Result<Vec<String>, String> {
    let cases = parse(cases)?;
    let is_flutter = root.join("pubspec.yaml").is_file();
    let tmp = if is_flutter {
        flutter_project(root).await?
    } else {
        checkout(root).await?
    };
    let dir = tmp.path().canonicalize().map_err(unavailable)?;
    let target = platform(&dir).ok_or_else(|| unavailable("Unknown mobile project"))?;
    if platform(root) != Some(target) {
        return Err(unavailable("Mobile target changed"));
    }
    match target {
        Platform::Android => android::execute(driver, &dir, root, &cases, is_flutter).await,
        Platform::Ios => ios::execute(driver, &dir, root, &cases, is_flutter).await,
    }
}

async fn observe(
    case: &Case,
    snapshot: &elements::Snapshot,
    history: &mut Vec<String>,
) -> Result<Step, String> {
    let mut options = vec![];
    for el in &snapshot.elements {
        if el.label.trim().is_empty() || el.role.contains("EditText") || el.role.contains("Field") {
            continue;
        }
        let text = el.label.clone();
        if locate(snapshot, &Step::Tap { text: text.clone() }).is_some() {
            options.push(("tap".into(), text.clone()));
        }
        if locate(snapshot, &Step::Expect { text: text.clone() }).is_some() {
            options.push(("expect".into(), text));
        }
    }
    let pick = crate::workflow::exploration::choose(&case.id, &options, history).await?;
    let (action, text) = options.swap_remove(pick);
    history.push(format!("{action} {text}"));
    Ok(if action == "tap" {
        Step::Tap { text }
    } else {
        Step::Expect { text }
    })
}

fn locate(snapshot: &elements::Snapshot, step: &Step) -> Option<super::Point> {
    let mut found = snapshot.elements.iter().filter(|el| {
        // Flutter exposes a full-screen iOS container for each labelled control.
        // It has no hit target of its own. Require the real bounded child.
        if el.role == "Other" && el.frame[2] >= 1.0 && el.frame[3] >= 1.0 {
            return false;
        }
        let matches = |s: &str| s == step.text();
        (matches(&el.label) || matches(&el.value))
            && (!el.disabled || matches!(step, Step::Expect { .. }))
    });
    let first = found.next()?;
    if matches!(step, Step::Tap { .. }) && found.next().is_some() {
        return None;
    }
    Some(first.center())
}

async fn screenshot(
    driver: &Driver,
    device: &DeviceRef,
    root: &Path,
    id: &str,
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let dir = root.join(".dogcodes-evidence");
    if dir.canonicalize().ok().as_ref() != Some(&dir) {
        return Err(unavailable("invalid evidence directory"));
    }
    let image = driver.screenshot(device).await.map_err(unavailable)?;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(format!("{id}.png")))
        .await
        .map_err(unavailable)?;
    file.write_all(&image).await.map_err(unavailable)?;
    file.flush().await.map_err(unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn cases_require_real_interaction_and_reject_extra_commands() {
        let mut case = json!({"id":"DC01","steps":[{"action":"tap","text":"Preferences"},{"action":"expect","text":"Appearance"}]});
        assert!(parse(&[case.clone()]).is_ok());
        assert!(parse(&[case.clone(), case.clone()]).is_err());
        case["steps"][0]["action"] = json!("expect");
        assert!(parse(&[case.clone()]).is_err());
        case["steps"][0] = json!({"action":"tap","text":"A","device":"emulator-5554"});
        assert!(parse(&[case.clone()]).is_err());
        case["steps"][0] = json!({"action":"tap","text":"A"});
        case["id"] = json!("../escape");
        assert!(parse(&[case]).is_err());
    }

    #[test]
    fn select_platform_from_files_not_cases() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let touch = |name: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, []).unwrap();
        };
        touch("pubspec.yaml");
        assert_eq!(platform(root), None);
        touch("ios/Runner.xcodeproj/project.pbxproj");
        assert_eq!(platform(root), Some(Platform::Ios));
        touch("android/app/src/main/AndroidManifest.xml");
        assert_eq!(platform(root), Some(Platform::Android));
        let forced = json!({"id":"DC01","platform":"ios","steps":[
            {"action":"tap","text":"Preferences"},{"action":"expect","text":"Appearance"}
        ]});
        assert!(parse(&[forced]).is_err());
    }

    #[test]
    fn taps_require_an_unambiguous_enabled_label_in_the_test_app() {
        let node = r#"<node package="app" text="Preferences" bounds="[10,10][40,40]"/>"#;
        let button = Step::Tap {
            text: "Preferences".into(),
        };
        let locate_in_app =
            |xml: &str| locate(&elements::android_for_app(xml, Some("app")), &button);
        assert!(locate_in_app(node).is_some());
        assert!(locate_in_app(&node.replace("app", "other")).is_none());
        assert!(locate_in_app(&node.replace("/>", r#" enabled="false"/>"#)).is_none());
        assert!(locate_in_app(&node.repeat(2)).is_none());
        assert!(locate_in_app(&node.replace("Preferences", "Preferences (preview)")).is_none());
    }

    #[test]
    fn ios_flutter_wrappers_are_neither_tap_targets_nor_evidence() {
        let mut tree = json!({"viewport":{"width":400,"height":800}, "nodes":[
            {"type":"Other","depth":1,"label":"Preferences",
             "rect":{"x":0,"y":0,"width":400,"height":800}},
            {"type":"Button","depth":2,"label":"Preferences",
             "rect":{"x":340,"y":50,"width":40,"height":40}}
        ]});
        let tap = Step::Tap {
            text: "Preferences".into(),
        };
        let point = locate(&elements::ios_reader(&tree), &tap).unwrap();
        assert!(point.x > 0.8 && point.y < 0.15);
        tree["nodes"].as_array_mut().unwrap().pop();
        let snapshot = elements::ios_reader(&tree);
        assert!(locate(&snapshot, &tap).is_none());
        assert!(
            locate(
                &snapshot,
                &Step::Expect {
                    text: "Preferences".into()
                }
            )
            .is_none()
        );
    }

    #[tokio::test]
    #[ignore = "builds an actual local Flutter app and starts a disposable simulator"]
    async fn dogcodes_app_navigation() {
        let root = PathBuf::from(std::env::var_os("DOGCODES_TEST_MOBILE_CHECKOUT").unwrap())
            .canonicalize()
            .unwrap();
        let driver = Arc::new(Driver::new(agent_runtime::local_target()));
        let cases = [json!({"id":"DC01","steps":[
            {"action":"tap","text":"Preferences"},
            {"action":"expect","text":"Appearance"}
        ]})];
        let rows = run(&driver, &root, &cases).await.unwrap();
        println!("{rows:?}");
        assert_eq!(rows.len(), 1);
        assert!(root.join(".dogcodes-evidence/DC01.png").is_file());
    }

    #[tokio::test]
    #[ignore = "negative control on the real app, expecting a failed assertion and a screenshot"]
    async fn dogcodes_app_missing_label() {
        let root = PathBuf::from(std::env::var_os("DOGCODES_TEST_MOBILE_CHECKOUT").unwrap())
            .canonicalize()
            .unwrap();
        let driver = Arc::new(Driver::new(agent_runtime::local_target()));
        let cases = [json!({"id":"DC02","steps":[
            {"action":"tap","text":"Preferences"},
            {"action":"expect","text":"Appearance"},
            {"action":"expect","text":"No such setting"}
        ]})];
        let error = run(&driver, &root, &cases).await.unwrap_err();
        println!("{error}");
        assert!(error.starts_with("DC02 ") && error.contains("step 3"));
        assert!(root.join(".dogcodes-evidence/DC02.png").is_file());
    }
}
