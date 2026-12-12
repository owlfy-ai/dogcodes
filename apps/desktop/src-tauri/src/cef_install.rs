//! Install only the pinned CEF distribution. Downloading must never launch
//! Chromium, open a profile, ask for the keychain, or block the UI thread.
use anyhow::{Context, Result, ensure};
use raw_window_handle::HasWindowHandle;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::Manager;
use tokio::io::AsyncWriteExt;

const LAUNCHER: &[u8] = include_bytes!(env!("DOGCODES_CEF_HOST"));
const VERSION: &str = "156.0.34+g69a489b+chromium-156.0.8078.129";
#[derive(Clone, Copy)]
struct Asset {
    platform: &'static str,
    size: u64,
    hash: &'static str,
}
fn asset() -> Option<Asset> {
    let (platform, size, hash) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "macosarm64",
            105_560_236,
            "f291e1b93b4ed514fb44882061d5f68082bb6e45eedb3e99767120d859df8331",
        ),
        ("macos", "x86_64") => (
            "macosx64",
            117_426_628,
            "0f751bd87937c4513f67214bab5b580f734662dad7e13d16d5ab69b5ec97181f",
        ),
        ("windows", "x86_64") => (
            "windows64",
            142_979_580,
            "fe7827c942d14b1871d21b25cc787650bfa8eb4c3f4b4f9e50a5c8b66642936e",
        ),
        ("windows", "aarch64") => (
            "windowsarm64",
            130_187_820,
            "68e1334d5e1e2c254e8ae710427d9326c8e767037b4304fcf04c3d919126e107",
        ),
        ("linux", "x86_64") => (
            "linux64",
            262_417_292,
            "4569bd3ff21934932f1790e341f8e475434eac8b6acf6aad9e846f0010740ca9",
        ),
        ("linux", "aarch64") => (
            "linuxarm64",
            320_494_276,
            "525e5f4d8b2abf81f44d82ebf4b91c72be8899845321b7d5884ac94204617ade",
        ),
        _ => return None,
    };
    Some(Asset {
        platform,
        size,
        hash,
    })
}
#[derive(Clone, Serialize)]
pub struct Progress {
    phase: &'static str,
    received: u64,
    total: u64,
}
#[derive(Clone)]
pub struct Installer {
    status: Arc<Mutex<Progress>>,
    root: PathBuf,
    parent: u64,
}
impl Installer {
    fn report(&self, phase: &'static str, received: u64) {
        let mut status = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        status.phase = phase;
        status.received = received;
    }
    fn launch(&self) {
        let mut state = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !matches!(state.phase, "idle" | "failed") {
            return;
        }
        state.phase = "checking";
        drop(state);
        let installer = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = installer.install().await {
                eprintln!("CEF installation failed: {error}");
                installer.report("failed", 0);
            }
        });
    }
    async fn install(&self) -> Result<()> {
        let asset = asset().context("Unsupported CEF platform")?;
        ensure!(self.parent != 0, "Native window unavailable");
        fs::create_dir_all(&self.root)?;
        let lock = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(self.root.join("cef.lock"))?;
        lock.try_lock()?;
        let dir = self.root.join(format!("cef-{VERSION}"));
        let build = hex::encode(Sha256::digest(LAUNCHER));
        let active = self.root.join("native.json");
        let _ = fs::remove_file(&active);
        if !framework(&dir).join(cef_view::LIB).is_file()
            || fs::read_to_string(dir.join("verified")).ok().as_deref() != Some(asset.hash)
        {
            let archive = self.root.join(format!("{}.part", asset.hash));
            let mut success = false;
            for delay in [0, 2, 8] {
                tokio::time::sleep(Duration::from_secs(delay)).await;
                match self.download(asset, &archive).await {
                    Ok(()) => {
                        success = true;
                        break;
                    }
                    Err(error) => eprintln!("CEF download: {error}"),
                }
            }
            ensure!(success, "Download did not complete");
            self.report("installing", asset.size);
            let stage = tempfile::tempdir_in(&self.root)?;
            let prepared = stage.path().join("cef");
            let dest = prepared.clone();
            let zip = archive.clone();
            tokio::task::spawn_blocking(move || extract(&zip, &dest, asset)).await??;
            fs::write(prepared.join("verified"), asset.hash)?;
            if dir.exists() {
                fs::rename(&dir, stage.path().join("incomplete"))?;
            }
            fs::rename(&prepared, &dir)?;
            let _ = fs::remove_file(archive);
        }
        if fs::read_to_string(dir.join("build")).ok().as_ref() != Some(&build)
            || !dir.join(cef_view::HOST).is_file()
            || !framework(&dir).join(cef_view::HELPER).is_file()
        {
            self.report("installing", asset.size);
            let dest = dir.clone();
            tokio::task::spawn_blocking(move || stage_host(&dest, &build)).await??;
        }
        let host = dir.join(cef_view::HOST);
        ensure!(
            host.is_file() && framework(&dir).join(cef_view::LIB).is_file(),
            "Missing runtime"
        );
        let state =
            serde_json::json!({"path":host,"parent":self.parent,"owner":std::process::id()});
        let temp = self.root.join("native.tmp");
        fs::write(&temp, serde_json::to_vec(&state)?)?;
        fs::rename(temp, active)?;
        self.report("ready", asset.size);
        Ok(())
    }
    async fn download(&self, asset: Asset, path: &Path) -> Result<()> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(45))
            .build()?;
        let url = format!(
            "https://cef-builds.spotifycdn.com/cef_binary_{VERSION}_{}_minimal.tar.xz",
            asset.platform
        );
        let mut size = fs::metadata(path).map_or(0, |m| m.len());
        if size >= asset.size {
            size = 0;
        }
        self.report("downloading", size);
        let mut request = client.get(url);
        if size != 0 {
            request = request.header("Range", format!("bytes={size}-"));
        }
        let mut response = request.send().await?.error_for_status()?;
        if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            size = 0;
        }
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(size != 0)
            .truncate(size == 0)
            .open(path)
            .await?;
        while let Some(bytes) = response.chunk().await? {
            size += bytes.len() as u64;
            ensure!(size <= asset.size, "Unexpected download size");
            file.write_all(&bytes).await?;
            self.report("downloading", size);
        }
        file.flush().await?;
        ensure!(size == asset.size, "Incomplete CEF download");
        Ok(())
    }
}
fn framework(dir: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        dir.join("DogCodes Chromium.app/Contents/Frameworks")
    } else {
        dir.to_owned()
    }
}
fn extract(path: &Path, dir: &Path, asset: Asset) -> Result<()> {
    let mut digest = Sha256::new();
    let mut file = File::open(path)?;
    ensure!(
        std::io::copy(&mut file, &mut digest)? == asset.size
            && hex::encode(digest.finalize()) == asset.hash,
        "Invalid CEF download"
    );
    let stream = lzma_rust2::XzReader::new_mem_limit(
        std::io::BufReader::new(File::open(path)?),
        false,
        256 * 1024,
    );
    let mut archive = tar::Archive::new(stream);
    let root = framework(dir);
    let mut remaining = 4 * 1024 * 1024 * 1024_u64;
    for item in archive.entries()? {
        let mut item = item?;
        if !item.header().entry_type().is_file() {
            continue;
        }
        let name = item.path()?;
        ensure!(
            name.components().all(|c| matches!(c, Component::Normal(_))),
            "Invalid CEF file"
        );
        let mut parts = name.iter().skip(1);
        let Some(first) = parts.next() else { continue };
        let dest = match first.to_str() {
            Some("Release" | "Resources") => root.join(parts.collect::<PathBuf>()),
            Some("LICENSE.txt" | "CREDITS.html") => dir.join(first),
            _ => continue,
        };
        if matches!(
            dest.extension().and_then(|x| x.to_str()),
            Some("lib" | "a" | "pdb" | "exp")
        ) {
            continue;
        }
        remaining = remaining
            .checked_sub(item.size())
            .context("CEF archive exceeds limit")?;
        fs::create_dir_all(dest.parent().context("Missing directory")?)?;
        let mut out = File::create_new(&dest)?;
        let size = std::io::copy(&mut item, &mut out)?;
        ensure!(size == item.size(), "Truncated file");
        #[cfg(unix)]
        if item.header().mode()? & 0o111 != 0 {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    ensure!(root.join(cef_view::LIB).is_file(), "Missing CEF library");
    Ok(())
}
fn stage_host(dir: &Path, build: &str) -> Result<()> {
    let host = dir.join(cef_view::HOST);
    let helper = framework(dir).join(cef_view::HELPER);
    for path in [&host, &helper] {
        fs::create_dir_all(path.parent().context("Missing binary parent")?)?;
        if path.exists() {
            fs::remove_file(path)?;
        }
    }
    fs::write(&host, LAUNCHER)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&host, fs::Permissions::from_mode(0o755))?;
    }
    if fs::hard_link(&host, &helper).is_err() {
        fs::copy(&host, &helper)?;
    }
    #[cfg(target_os = "macos")]
    for (path, name, id) in [
        (&host, "DogCodes Chromium", "cef"),
        (&helper, "DogCodes Helper", "helper"),
    ] {
        let info = path
            .ancestors()
            .nth(2)
            .context("Missing Contents")?
            .join("Info.plist");
        fs::write(
            info,
            format!(
                r#"<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>codes.dog.desktop.{id}</string><key>CFBundleExecutable</key><string>{name}</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>"#
            ),
        )?;
    }
    fs::write(dir.join("build"), build)?;
    Ok(())
}
pub fn start(app: &tauri::App, dir: &Path) {
    let parent = app
        .get_webview_window("main")
        .and_then(|w| {
            w.window_handle()
                .ok()
                .map(|h| cef_view::window_number(h.as_raw()))
        })
        .unwrap_or_default();
    let installer = Installer {
        root: dir.join("browser-profiles/runtime"),
        parent,
        status: Arc::new(Mutex::new(Progress {
            phase: "idle",
            received: 0,
            total: asset().map_or(0, |a| a.size),
        })),
    };
    app.manage(installer.clone());
    installer.launch();
}
#[tauri::command]
pub fn core_cef_status(window: tauri::WebviewWindow, retry: bool) -> Result<Progress, String> {
    crate::require_main_artifact_window(window.label())?;
    let Some(installer) = window.try_state::<Installer>() else {
        #[cfg(feature = "review-acceptance")]
        return Ok(Progress {
            phase: "legacy",
            received: 0,
            total: 0,
        });
        #[cfg(not(feature = "review-acceptance"))]
        return Err("Missing CEF installer".into());
    };
    if retry {
        installer.launch();
    }
    Ok(installer.status.lock().map_err(|e| e.to_string())?.clone())
}

#[tauri::command]
pub async fn core_cef_layout(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::DesktopState>,
    task_id: agent_domain::TaskId,
    tab: String,
    rect: [i32; 4],
    scale: f64,
) -> Result<bool, String> {
    crate::require_main_artifact_window(window.label())?;
    let density = if cfg!(target_os = "macos") {
        window.scale_factor().map_err(|e| e.to_string())?
    } else {
        1.0
    };
    #[allow(clippy::cast_possible_truncation)]
    let mut bounds = rect.map(|pixel| (f64::from(pixel) * scale / density).round() as i32);
    #[cfg(target_os = "macos")]
    {
        let pos = window
            .inner_position()
            .map_err(|e| e.to_string())?
            .to_logical::<i32>(density);
        bounds[0] = bounds[0].saturating_add(pos.x);
        bounds[1] = bounds[1].saturating_add(pos.y);
    }
    let result = state.core.browser_use(&task_id, serde_json::json!({
        "type": "native_layout", "expectedTab": tab, "rect": bounds, "owner": std::process::id()
    })).await?;
    Ok(result["visible"].as_bool().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_failure_does_not_extract_any_files() {
        let root = tempfile::tempdir().unwrap();
        let blob = root.path().join("archive");
        fs::write(&blob, b"corrupt").unwrap();
        let asset = Asset {
            platform: "test",
            size: 7,
            hash: "bad",
        };
        let dest = root.path().join("engine");
        assert!(extract(&blob, &dest, asset).is_err());
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn installed_component_does_not_redownload_or_launch_a_browser() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let Some(asset) = asset() else { return };
        let dir = root.join(format!("cef-{VERSION}"));
        let lib = framework(&dir).join(cef_view::LIB);
        fs::create_dir_all(lib.parent().unwrap()).unwrap();
        fs::write(&lib, b"test").unwrap();
        fs::write(dir.join("verified"), asset.hash).unwrap();
        let installer = Installer {
            root: root.clone(),
            parent: 1,
            status: Arc::new(Mutex::new(Progress {
                phase: "checking",
                received: 0,
                total: asset.size,
            })),
        };
        installer.install().await.unwrap();
        let marker = dir.join(cef_view::HOST);
        let timestamp = fs::metadata(&marker).unwrap().modified().unwrap();
        installer.install().await.unwrap();
        assert_eq!(fs::metadata(marker).unwrap().modified().unwrap(), timestamp);
        assert_eq!(installer.status.lock().unwrap().phase, "ready");
        assert!(root.join("native.json").is_file());
    }
}
