//! Independent UI checks for a built Electron candidate. All input uses fresh,
//! window-bound accessibility reads. Never send global keys or screen coordinates.
use super::{Endpoint, Endpoints};
use crate::Core;
use agent_domain::TaskId;
use base64::Engine as _;
use process_scope::OwnedChild;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

const INTERRUPTED: &str = "unavailable: Computer Use interrupted or disabled";
const NO_DRIVER: &str = "unavailable: Computer Use driver not installed";
const NO_ELECTRON: &str = "unavailable: local Electron runtime required";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Click { text: String },
    Fill { text: String, value: String },
    Expect { text: String },
}

impl Step {
    fn text(&self) -> &str {
        match self {
            Self::Click { text } | Self::Expect { text } | Self::Fill { text, .. } => text,
        }
    }
    fn matches(&self, node: &Value) -> bool {
        // Only renderer elements. Exclude window chrome and accessibility
        // elements with no rendered area, including off-window virtual rows.
        if node["in_web_content"] != true || node["hidden"] == true {
            return false;
        }
        let text = self.text();
        match self {
            Self::Expect { .. } => {
                matches!(
                    node["role"].as_str(),
                    Some(
                        "AXStaticText"
                            | "AXButton"
                            | "AXHeading"
                            | "AXLink"
                            | "AXCheckBox"
                            | "AXRadioButton"
                            | "AXTab"
                    )
                ) && node["label"] == text
                    || matches!(
                        node["role"].as_str(),
                        Some("AXTextField" | "AXTextArea" | "AXStaticText")
                    ) && node["value"] == text
            }
            Self::Click { .. } => {
                node["label"] == text
                    && node["enabled"] == true
                    && node["actions"].as_array().is_some_and(|actions| {
                        actions.iter().any(|a| a == "AXPress" || a == "press")
                    })
            }
            Self::Fill { .. } => {
                node["label"] == text
                    && node["enabled"] == true
                    && matches!(node["role"].as_str(), Some("AXTextField" | "AXTextArea"))
                    && node["subrole"] != "AXSecureTextField"
            }
        }
    }
}

fn parse(cases: &[Value]) -> Result<Vec<Case>, String> {
    let mut ids = BTreeSet::new();
    if !(1..=12).contains(&cases.len()) {
        return Err("Expected 1–12 desktop cases".into());
    }
    cases.iter().map(|case| {
        let c: Case = serde_json::from_value(case.clone()).map_err(|_| "Invalid desktop UI case")?;
        if !(1..=12).any(|num| c.id == format!("DC{num:02}")) || !ids.insert(c.id.clone())
            {return Err("Invalid desktop case id".into())}
        if c.steps.is_empty() && crate::workflow::exploration::enabled(&c.id){return Ok(c)}
        if !(2..=32).contains(&c.steps.len())
            || !matches!(c.steps.last(),Some(Step::Expect{..}))
            || c.steps.iter().all(|s| matches!(s,Step::Expect{..}))
            || c.steps.iter().any(|s| s.text().trim().is_empty() || s.text().len()>512 ||
                matches!(s,Step::Fill{value,..} if value.is_empty() || value.len()>1024 || value.chars().any(char::is_control))) {
            return Err("Require unique DCnn, bounded click/fill and final expect".into());
        }
        Ok(c)
    }).collect()
}

fn local_file(root: &Path, file: &str) -> Option<PathBuf> {
    let path = root.join(file).canonicalize().ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

fn command(root: &Path, executable: &Path) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(executable);
    cmd.current_dir(root)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for var in [
        "PATH",
        "LANG",
        "SystemRoot",
        "TMPDIR",
        "TMP",
        "TEMP",
        "DISPLAY",
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
    ] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    if let Some(path) = agent_runtime::current_path() {
        cmd.env("PATH", path);
    }
    cmd
}

// @electron/get keys the download cache by mirror URL. An offline machine
// may already have the exact release from a different mirror. Seed a private
// cache, keeping the installer and its package-provided SHA256 checks intact.
fn seed_cache(root: &Path, tmp: &Path) -> Option<()> {
    let version = std::fs::read(local_file(root, "node_modules/electron/package.json")?).ok()?;
    let package = serde_json::from_slice::<Value>(&version).ok()?;
    let version = package["version"].as_str()?;
    if version.len() > 64
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return None;
    }
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return None,
    };
    let cache = PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches/electron");
    let name = format!("electron-v{version}-darwin-{arch}.zip");
    let checksums =
        std::fs::read(local_file(root, "node_modules/electron/checksums.json")?).ok()?;
    let checksums = serde_json::from_slice::<Value>(&checksums).ok()?;
    let expected = checksums.get(&name)?.as_str()?;
    let zip = std::fs::read_dir(cache)
        .ok()?
        .flatten()
        .take(512)
        .map(|entry| entry.path().join(&name))
        .find(|path| path.is_file())?;
    let dir = tmp.join(hex::encode(Sha256::digest(format!(
        "https://github.com/electron/electron/releases/download/v{version}"
    ))));
    // Verify the staged bytes before exposing them to the installer. Do not
    // rely on the cache directory name (a URL hash, not a content digest).
    let staged = tmp.join("candidate.zip");
    let mut archive = std::fs::File::open(zip).ok()?;
    let mut output = std::fs::File::create_new(&staged).ok()?;
    let mut digest = Sha256::new();
    let mut chunk = [0_u8; 16384];
    loop {
        let n = archive.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        digest.update(&chunk[..n]);
        output.write_all(&chunk[..n]).ok()?;
    }
    drop(output);
    if hex::encode(digest.finalize()) != expected {
        return None;
    }
    std::fs::create_dir(&dir).ok()?;
    std::fs::rename(staged, dir.join(name)).ok()?;
    Some(())
}

async fn electron(root: &Path) -> Result<PathBuf, String> {
    let package = local_file(root, "package.json")
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .ok_or("Missing Electron package.json")?;
    if !["dependencies", "devDependencies"]
        .iter()
        .any(|key| package[key]["electron"].is_string())
    {
        return Err("Expected an Electron project".into());
    }
    if package["main"]
        .as_str()
        .and_then(|file| local_file(root, file))
        .is_none()
    {
        return Err("Missing built Electron entry point".into());
    }
    let bin = if cfg!(target_os = "macos") {
        "node_modules/electron/dist/Electron.app/Contents/MacOS/Electron"
    } else if cfg!(windows) {
        "node_modules/electron/dist/electron.exe"
    } else {
        "node_modules/electron/dist/electron"
    };
    if let Some(path) = local_file(root, bin) {
        return Ok(path);
    }
    // Dependency preparation deliberately uses --ignore-scripts. Run only the
    // pinned Electron distribution's installer, never a case-supplied command.
    let installer = local_file(root, "node_modules/electron/install.js").ok_or(NO_ELECTRON)?;
    let mut cmd = command(root, Path::new("node"));
    cmd.arg(installer);
    let home = tempfile::tempdir().map_err(|_| NO_ELECTRON)?;
    cmd.env("HOME", home.path()).env("USERPROFILE", home.path());
    if cfg!(target_os = "macos") {
        let dir = home.path().to_owned();
        let source = root.to_owned();
        let _ = tokio::task::spawn_blocking(move || seed_cache(&source, &dir)).await;
        cmd.env("electron_config_cache", home.path());
    }
    let mut child = OwnedChild::spawn_without_terminal(cmd).map_err(|_| NO_ELECTRON)?;
    if !matches!(tokio::time::timeout(Duration::from_secs(70),child.wait()).await,Ok(Ok(status)) if status.success())
    {
        let _ = child.terminate().await;
        return Err(NO_ELECTRON.into());
    }
    local_file(root, bin).ok_or_else(|| NO_ELECTRON.into())
}

// Register with the regular host so Stop, manual takeover and the global
// switch interrupt this verifier as well, even if the future is dropped.
struct Session {
    endpoint: Arc<Endpoint>,
    registry: Endpoints,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.endpoint.revoke();
        let registry = self.registry.clone();
        let endpoint = self.endpoint.clone();
        tokio::spawn(async move {
            registry.lock().await.remove(&endpoint.task);
            endpoint.close().await;
        });
    }
}

impl Session {
    async fn open(core: &Core) -> Result<Self, String> {
        let host = &core.computer_use;
        let _lock = host.settings.lock().await;
        let config = host
            .config
            .as_ref()
            .filter(|c| c.driver.is_file())
            .ok_or(NO_DRIVER)?;
        if !core
            .repository
            .computer_use_enabled()
            .await
            .map_err(|_| INTERRUPTED)?
            || host.external_input.load(Ordering::Acquire) > 0
        {
            return Err(INTERRUPTED.into());
        }
        let permit = host
            .desktop
            .clone()
            .try_lock_owned()
            .map_err(|_| "unavailable: desktop busy")?;
        let task = TaskId::new();
        let endpoint = Endpoint::new(
            (task.clone(), "acceptance".into()),
            config.clone(),
            core.repository.clone(),
            core.events.clone(),
            host.desktop.clone(),
            host.external_input.clone(),
            host.activity.clone(),
        )
        .await
        .map_err(|_| NO_DRIVER)?;
        *endpoint.desktop_owner.lock().expect("desktop owner") = Some(permit);
        endpoint.active.store(true, Ordering::Release);
        host.endpoints.lock().await.insert(task, endpoint.clone());
        Ok(Self {
            endpoint,
            registry: host.endpoints.clone(),
        })
    }

    async fn call(&self, name: &str, args: Value) -> Result<Value, String> {
        let frame = json!({"client":"acceptance","request":{"id":uuid::Uuid::new_v4().to_string(),"method":"tools/call","params":{"name":name,"arguments":args}}});
        let response = self
            .endpoint
            .handle(&frame, &mut None)
            .await
            .map_err(|_| INTERRUPTED)?;
        if response["isError"] == true {
            // Do not surface unrelated desktop text or raw native error payloads.
            return Err(format!(
                "unavailable: Computer Use {name} rejected, verify host permissions and target window"
            ));
        }
        Ok(response)
    }
    async fn window(&self, pid: u32) -> Result<u64, String> {
        for _ in 0..60 {
            let result = self
                .call("list_windows", json!({"pid":pid,"on_screen_only":true}))
                .await?;
            let mut candidates = result["structuredContent"]["windows"]
                .as_array()
                .ok_or("unavailable: window list missing")?
                .iter()
                .filter(|w| w["pid"] == pid && w["layer"] == 0 && w["is_on_screen"] == true)
                .filter_map(|w| w["window_id"].as_u64());
            if let Some(id) = candidates.next()
                && candidates.next().is_none()
            {
                return Ok(id);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Err("unavailable: expected a single visible Electron window".into())
    }
    async fn execute(&self, pid: u32, root: &Path, case: &Case) -> Result<String, String> {
        let window = self.window(pid).await?;
        let exploring = case.steps.is_empty();
        let mut history = vec![];
        for index in 0..if exploring {
            crate::workflow::exploration::MAX_ACTIONS
        } else {
            case.steps.len()
        } {
            let selected;
            let step = if exploring {
                tokio::time::sleep(Duration::from_millis(if index == 0 { 1600 } else { 500 }))
                    .await;
                let result = self
                    .call(
                        "get_window_state",
                        json!({
                            "pid":pid, "window_id":window, "tree_format":"elements",
                            "full_output":true, "max_elements":4000, "max_depth":75,
                            "timeout_ms":3000, "include_screenshot":true
                        }),
                    )
                    .await?;
                let state = &result["structuredContent"];
                if state["pid"] != pid
                    || state["window_id"] != window
                    || state["screenshot_frame_valid"] != true
                {
                    return Err("unavailable: Electron window identity changed".into());
                }
                let nodes = state["elements"]
                    .as_array()
                    .ok_or("unavailable: accessibility tree missing")?;

                let mut options = vec![];
                for n in nodes.iter().filter(|n| {
                    visible(n, state) && n["in_web_content"] == true && n["hidden"] != true
                }) {
                    let Some(text) = n["label"].as_str().or_else(|| {
                        (n["role"] == "AXStaticText")
                            .then(|| n["value"].as_str())
                            .flatten()
                    }) else {
                        continue;
                    };
                    let text = text.to_owned();
                    if (Step::Fill {
                        text: text.clone(),
                        value: String::new(),
                    })
                    .matches(n)
                    {
                        options.push(("fill".into(), text));
                    } else {
                        if matches!(
                            n["role"].as_str(),
                            Some("AXTab" | "AXButton" | "AXCheckBox" | "AXRadioButton")
                        ) && (Step::Click { text: text.clone() }).matches(n)
                        {
                            options.push(("click".into(), text.clone()));
                        }
                        if !matches!(n["role"].as_str(), Some("AXTextField" | "AXTextArea"))
                            && (Step::Expect { text: text.clone() }).matches(n)
                        {
                            options.push(("expect".into(), text));
                        }
                    }
                }
                let pick = match crate::workflow::exploration::choose(&case.id, &options, &history)
                    .await
                {
                    Ok(i) => i,
                    Err(e) => {
                        save_image(root, &case.id, &result)?;
                        return Err(e);
                    }
                };
                let (action, text) = options.swap_remove(pick);
                history.push(format!("{action} {text}"));
                selected = match action.as_str() {
                    "fill" => Step::Fill {
                        text,
                        value: crate::workflow::journey::search(),
                    },
                    "click" => Step::Click { text },
                    _ => Step::Expect { text },
                };
                &selected
            } else {
                &case.steps[index]
            };
            let mut done = false;
            let mut seen = false;
            let mut typed = false;
            for attempt in 0..25 {
                let result = self
                    .call(
                        "get_window_state",
                        json!({
                            "pid":pid, "window_id":window, "tree_format":"elements",
                            "full_output":true, "max_elements":4000, "max_depth":75,
                            "timeout_ms":3000, "include_screenshot":true
                        }),
                    )
                    .await?;
                let state = &result["structuredContent"];
                if state["pid"] != pid
                    || state["window_id"] != window
                    || state["screenshot_frame_valid"] != true
                {
                    return Err("unavailable: Electron window identity changed".into());
                }
                let nodes = state["elements"]
                    .as_array()
                    .ok_or("unavailable: accessibility tree missing")?;
                let mut found = nodes
                    .iter()
                    .filter(|node| step.matches(node) && visible(node, state));
                let node = found.next();
                // Wait for two consecutive visible observations. A renderer can
                // briefly show the expected state before rolling back an edit.
                if let Some(node) = node.filter(|node| match step {
                    Step::Fill { value, .. } if typed => node["value"] == *value,
                    Step::Expect { .. } => seen,
                    _ => true,
                }) {
                    if matches!(step, Step::Expect { .. }) {
                        if exploring || index + 1 == case.steps.len() {
                            save_image(root, &case.id, &result)?;
                        }
                    } else {
                        if found.next().is_some() || !complete(state, nodes.len()) {
                            save_image(root, &case.id, &result)?;
                            return Err(format!(
                                "{} step {}: ambiguous or incomplete accessibility match",
                                case.id,
                                index + 1
                            ));
                        }
                        if typed {
                            done = true;
                            break;
                        }
                        let token = node["element_token"]
                            .as_str()
                            .ok_or("unavailable: element handle missing")?;
                        let args = match step {
                            Step::Click { .. } => (
                                "click",
                                json!({"pid":pid,"element_token":token,"delivery_mode":"background"}),
                            ),
                            Step::Fill { value, .. } => {
                                // AXValue does not dispatch React input events. Electron on
                                // macOS requires a window-local target for background typing.
                                let (x, y) = center(node, state)
                                    .ok_or("unavailable: field center outside Electron window")?;
                                (
                                    "type_text",
                                    json!({"pid":pid,"window_id":window,"x":x,"y":y,"text":value,"delivery_mode":"background"}),
                                )
                            }
                            Step::Expect { .. } => unreachable!(),
                        };
                        if let Err(error) = self.call(args.0, args.1).await {
                            // The input may have been delivered. Keep the last
                            // verified target, never repeat the operation.
                            save_image(root, &case.id, &result)?;
                            return Err(error);
                        }
                        if matches!(step, Step::Fill { .. }) {
                            typed = true;
                            continue;
                        }
                    }
                    done = true;
                    break;
                }
                seen = node.is_some();
                if attempt == 24 {
                    save_image(root, &case.id, &result)?;
                    if !complete(state, nodes.len())
                        || !nodes.iter().any(|n| n["in_web_content"] == true)
                    {
                        return Err("unavailable: incomplete Electron accessibility tree".into());
                    }
                }
                tokio::time::sleep(Duration::from_millis(180)).await;
            }
            if !done {
                return Err(format!(
                    "{} step {}: visible control/text not found: {}",
                    case.id,
                    index + 1,
                    step.text()
                ));
            }
            if exploring && matches!(step, Step::Expect { .. }) {
                return Ok(format!(
                    "{} Computer Use · Electron · {}",
                    case.id,
                    history.join(" → ")
                ));
            }
        }
        if exploring {
            return Err(format!("{} exploration exhausted: {history:?}", case.id));
        }
        Ok(format!(
            "{} Computer Use · Electron · {} steps, visible assertion and PNG",
            case.id,
            case.steps.len()
        ))
    }
}

fn complete(state: &Value, len: usize) -> bool {
    // Electron can report elements_complete=false even when the entire
    // requested window walk finished and all returned rows are present.
    state["truncated"] == false
        && (state["elements_complete"] == true
            || (state["nodes_pending"] == 0
                && state["truncation_reason"].is_null()
                && state["total_element_count"] == len
                && state["returned_element_count"] == len))
}

fn center(node: &Value, state: &Value) -> Option<(f64, f64)> {
    let frame = &node["screenshot_frame"];
    let x = frame["x"].as_f64()? + frame["w"].as_f64()? / 2.;
    let y = frame["y"].as_f64()? + frame["h"].as_f64()? / 2.;
    ((0. ..state["screenshot_width"].as_f64()?).contains(&x)
        && (0. ..state["screenshot_height"].as_f64()?).contains(&y))
    .then_some((x, y))
}

fn visible(node: &Value, state: &Value) -> bool {
    let frame = &node["screenshot_frame"];
    let number = |field: &Value| field.as_f64().unwrap_or(f64::NAN);
    let x = number(&frame["x"]);
    let y = number(&frame["y"]);
    let w = number(&frame["w"]);
    let h = number(&frame["h"]);
    w > 0.
        && h > 0.
        && x + w > 0.
        && y + h > 0.
        && x < number(&state["screenshot_width"])
        && y < number(&state["screenshot_height"])
}

fn save_image(root: &Path, id: &str, result: &Value) -> Result<(), String> {
    let error = "unavailable: window screenshot missing or invalid";
    let data = result["content"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|i| i["type"] == "image" && i["mimeType"] == "image/png")
        })
        .and_then(|img| img["data"].as_str())
        .ok_or(error)?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| error)?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n")
        || png.len() < 32
        || result["structuredContent"]["screenshot_frame_valid"] == false
    {
        return Err(error.into());
    }
    let dir = root.join(".dogcodes-evidence");
    let io = "unavailable: cannot save desktop screenshot";
    if dir.canonicalize().ok().as_ref() != Some(&dir) {
        return Err(io.into());
    }
    let mut file = std::fs::File::create_new(dir.join(format!("{id}.png"))).map_err(|_| io)?;
    file.write_all(&png).map_err(|_| io.into())
}

async fn run(session: &Session, root: &Path, cases: &[Case]) -> Result<Vec<String>, String> {
    let executable = electron(root).await?;
    let mut rows = vec![];
    for case in cases {
        let profile = tempfile::tempdir().map_err(|_| "unavailable: isolated desktop profile")?;
        let mut cmd = command(root, &executable);
        crate::workflow::journey::configure(&mut cmd);
        cmd.env("HOME", profile.path())
            .env("USERPROFILE", profile.path())
            .env("APPDATA", profile.path())
            .env("LOCALAPPDATA", profile.path())
            .env("XDG_CONFIG_HOME", profile.path())
            .env("XDG_DATA_HOME", profile.path())
            .args([
                "--force-renderer-accessibility",
                "--disable-background-networking",
                "--host-resolver-rules=MAP * ~NOTFOUND",
            ])
            .arg(format!(
                "--user-data-dir={}",
                profile.path().join("profile").display()
            ))
            .arg(".");
        let guard =
            session
                .endpoint
                .activity
                .begin(&session.endpoint.task, "launch_app", &json!({}));
        guard.before_input().await.map_err(|_| INTERRUPTED)?;
        let mut child = OwnedChild::spawn_without_terminal(cmd).map_err(|_| NO_ELECTRON)?;
        drop(guard);
        let pid = child.id().ok_or(NO_ELECTRON)?;
        let result = tokio::select! {
            biased;
            _ = child.wait()=>Err(format!("{} Electron exited before completing UI check",case.id)),
            result=session.execute(pid,root,case)=>result,
        };
        child
            .terminate()
            .await
            .map_err(|_| "unavailable: Electron cleanup incomplete")?;
        rows.push(result?);
    }
    Ok(rows)
}

pub(crate) async fn verify(
    core: &Core,
    root: &Path,
    cases: &[Value],
) -> Result<Vec<String>, String> {
    let cases = parse(cases)?;
    let root = root
        .canonicalize()
        .map_err(|_| "Missing desktop checkout")?;
    let session = Session::open(core).await?;
    let mut cancelled = session.endpoint.cancel.subscribe();
    if *cancelled.borrow() != 0 || session.endpoint.external_input.load(Ordering::Acquire) != 0 {
        return Err(INTERRUPTED.into());
    }
    let result = tokio::select! {
        biased;
        _ = cancelled.changed()=>Err(INTERRUPTED.into()),
        result=run(&session,&root,&cases)=>result,
    };
    session.endpoint.revoke();
    session.endpoint.close().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::MemoryRepository;

    fn example() -> Value {
        json!({"id":"DC01","steps":[{"action":"click","text":"Add"},{"action":"expect","text":"Done"}]})
    }

    #[test]
    fn only_accept_typed_cases_with_bounded_ui_operations() {
        assert!(parse(&[example()]).is_ok());
        assert!(parse(&[example(), example()]).is_err());
        let mut bad = example();
        bad["id"] = json!("../user");
        assert!(parse(&[bad]).is_err());
        let mut bad = example();
        bad["steps"][0]["pid"] = json!(123);
        assert!(parse(&[bad]).is_err());
        let mut bad = example();
        bad["steps"][0]["action"] = json!("expect");
        assert!(parse(&[bad]).is_err());
        let mut bad = example();
        bad["steps"][1]["action"] = json!("click");
        assert!(parse(&[bad]).is_err());
    }

    #[test]
    fn only_real_buttons_in_the_app_viewport_can_be_clicked() {
        let action = Step::Click { text: "Add".into() };
        let mut element = json!({"in_web_content":true,"enabled":true,"actions":["AXPress"],"label":"Add","screenshot_frame":{"x":10,"y":20,"w":40,"h":25}});
        let frame = json!({"screenshot_width":500,"screenshot_height":200});
        assert!(action.matches(&element) && visible(&element, &frame));
        element["screenshot_frame"]["y"] = json!(-40);
        assert!(!visible(&element, &frame));
        element["in_web_content"] = json!(false);
        assert!(!action.matches(&element));
    }

    #[tokio::test]
    async fn desktop_obeys_the_shared_switch_and_manual_takeover() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let core = Core::new(Arc::new(MemoryRepository::default())).with_computer_use(
            exe.clone(),
            exe,
            dir.path().join("cua"),
        );
        let session = Session::open(&core).await.unwrap();
        assert!(Session::open(&core).await.is_err());
        let mut interrupt = session.endpoint.cancel.subscribe();
        let input = core.begin_computer_use_manual_input().await;
        assert!(interrupt.has_changed().unwrap());
        interrupt.borrow_and_update();
        assert!(Session::open(&core).await.is_err());
        drop(input);
        core.computer_use_control(json!({"type":"set","enabled":false}))
            .await
            .unwrap();
        assert!(interrupt.has_changed().unwrap());
        assert!(Session::open(&core).await.is_err());
    }

    #[tokio::test]
    #[ignore = "requires built isolated Electron checkout, local cua-driver and desktop permissions"]
    async fn real_electron_case() {
        let dir = tempfile::tempdir().unwrap();
        let root = PathBuf::from(std::env::var_os("DOGCODES_TEST_ELECTRON_ROOT").unwrap());
        let driver = PathBuf::from(std::env::var_os("DOGCODES_TEST_CUA_DRIVER").unwrap());
        let cases: Vec<Value> =
            serde_json::from_str(&std::env::var("DOGCODES_TEST_ELECTRON_CASES").unwrap()).unwrap();
        let core = Core::new(Arc::new(MemoryRepository::default())).with_computer_use(
            std::env::current_exe().unwrap(),
            driver,
            dir.path().join("cua"),
        );
        let rows = verify(&core, &root, &cases).await.unwrap();
        assert_eq!(rows.len(), cases.len());
        for case in cases {
            let file = root
                .join(".dogcodes-evidence")
                .join(format!("{}.png", case["id"].as_str().unwrap()));
            let bytes = std::fs::read(file).unwrap();
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
        println!("{rows:?}");
    }
}
