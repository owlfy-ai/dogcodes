//! Desktop-only management. Neither agents nor paired clients can install or select executables.
use crate::service_diagnostics::DiagnosticDirectory;
use agent_core::browser_runtime::{BrowserRuntime, shell_name};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::ipc::Channel;
use tauri_plugin_dialog::DialogExt;
use tokio::io::AsyncWriteExt;

// Chrome for Testing Stable. Update the version, lengths and digests together.
const VERSION: &str = "159.0.8154.59";
struct Asset {
    platform: &'static str,
    bytes: u64,
    sha256: &'static str,
}
fn asset() -> Option<Asset> {
    let (platform, bytes, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "mac-arm64",
            105_776_399,
            "ecc6d4de24a3b0319fd1c6b7c284d05c6798ce4649c4b74a7d657fd6ad1b4c3b",
        ),
        ("macos", "x86_64") => (
            "mac-x64",
            112_067_380,
            "a4d6ed656087e7465f2a72a59878680497b3b1771c38fa10292b576bd0bc6566",
        ),
        ("linux", "aarch64") => (
            "linux-arm64",
            130_026_028,
            "d5ab64c278bdc6902aa45101a5b35901436e6f1334c4792a5272a1f1976f1359",
        ),
        ("linux", "x86_64") => (
            "linux64",
            131_910_365,
            "175781202ddace36fc99c5f7ea3d610bb43a6e0bebe318ac61fd4480b0d3f693",
        ),
        ("windows", "x86") => (
            "win32",
            119_841_972,
            "58a760dbb4bae464bb958794513ba2dc583d0d54c7ed90633403c4ceba3139c0",
        ),
        ("windows", "x86_64" | "aarch64") => (
            "win64",
            130_024_795,
            "634e2d077112b1e86f8cdea50aaecd6c47e53c247009fe9c200c54aa281f2ea2",
        ),
        _ => return None,
    };
    Some(Asset {
        platform,
        bytes,
        sha256,
    })
}

fn save(root: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(root)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(root.join(name))?;
    Ok(())
}

fn exclusive(runtime: &BrowserRuntime) -> Result<File> {
    let lock = runtime.lock()?;
    lock.try_lock().context("browser_busy")?;
    Ok(lock)
}

fn extract(file: &Path, directory: &Path, platform: &str) -> Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(file)?)?;
    let prefix = format!("chrome-headless-shell-{platform}");
    let mut remaining = 768 * 1024 * 1024_u64;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.enclosed_name().context("Invalid component entry")?;
        let relative = name.strip_prefix(&prefix)?;
        ensure!(!entry.is_symlink(), "Invalid component link");
        let path = directory.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(path)?;
            continue;
        }
        remaining = remaining
            .checked_sub(entry.size())
            .context("Component exceeds extraction limit")?;
        fs::create_dir_all(path.parent().context("Missing parent")?)?;
        let mut output = File::create_new(&path)?;
        let copied = std::io::copy(&mut entry, &mut output)?;
        ensure!(copied == entry.size(), "Incomplete component entry");
        #[cfg(unix)]
        if entry.unix_mode().is_some_and(|mode| mode & 0o111 != 0) {
            use std::os::unix::fs::PermissionsExt;
            output.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    ensure!(
        directory.join(shell_name()).is_file(),
        "Missing browser executable"
    );
    Ok(())
}

async fn download(asset: &Asset, zip: &Path, progress: Option<&Channel<u64>>) -> Result<()> {
    let platform = asset.platform;
    let url = format!(
        "https://storage.googleapis.com/chrome-for-testing-public/{VERSION}/{platform}/chrome-headless-shell-{platform}.zip"
    );
    let client = reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(45))
        .build()?;
    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut file = tokio::fs::File::create_new(zip).await?;
    let mut digest = Sha256::new();
    let mut size = 0_u64;
    let mut next = 0;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len() as u64;
        ensure!(size <= asset.bytes, "browser_integrity");
        digest.update(&chunk);
        file.write_all(&chunk).await?;
        if size >= next || size == asset.bytes {
            if let Some(channel) = progress {
                let _ = channel.send(size);
            }
            next = size + 1024 * 1024;
        }
    }
    file.flush().await?;
    ensure!(
        size == asset.bytes && hex::encode(digest.finalize()) == asset.sha256,
        "browser_integrity"
    );
    Ok(())
}

async fn install(runtime: &BrowserRuntime, progress: Option<&Channel<u64>>) -> Result<()> {
    let asset = asset().context("Unsupported platform")?;
    // Prevent simultaneous downloads without blocking the running browser.
    let operation = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(runtime.root().join("install.lock"))?;
    operation.try_lock().context("browser_busy")?;
    drop(exclusive(runtime)?);
    let stage = tempfile::tempdir_in(runtime.root())?;
    let archive = stage.path().join("component.zip");
    let prepared = stage.path().join("prepared");
    download(&asset, &archive, progress).await?;
    let destination = prepared.clone();
    tokio::task::spawn_blocking(move || extract(&archive, &destination, asset.platform)).await??;
    let version = BrowserRuntime::probe(prepared.join(shell_name()))
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(version.ends_with(VERSION), "browser_integrity");
    let _lease = exclusive(runtime)?;
    let previous = runtime.installed();
    let final_dir = runtime.root().join(VERSION);
    let backup = stage.path().join("old");
    if final_dir.exists() {
        fs::rename(&final_dir, &backup)?;
    }
    if let Err(error) = fs::rename(&prepared, &final_dir) {
        if backup.exists() {
            fs::rename(&backup, &final_dir)?;
        }
        return Err(error.into());
    }
    if let Err(error) = save(runtime.root(), "version", VERSION.as_bytes()) {
        fs::rename(&final_dir, &prepared)?;
        if backup.exists() {
            fs::rename(&backup, &final_dir)?;
        }
        return Err(error);
    }
    if let Some(old) = previous.filter(|old| old != VERSION) {
        let _ = fs::remove_dir_all(runtime.root().join(old));
    }
    Ok(())
}

fn remove(runtime: &BrowserRuntime) -> Result<()> {
    let operation = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(runtime.root().join("install.lock"))?;
    operation.try_lock().context("browser_busy")?;
    let _lease = exclusive(runtime)?;
    if let Some(old) = runtime.installed() {
        let path = runtime.root().join(old);
        if path.exists() {
            fs::remove_dir_all(path)?;
        }
        fs::remove_file(runtime.root().join("version"))?;
    }
    Ok(())
}

async fn choose(window: &tauri::WebviewWindow) -> Result<Option<PathBuf>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(window)
        .pick_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(file) = rx.await? else {
        return Ok(None);
    };
    let path = file.into_path()?;
    #[cfg(target_os = "macos")]
    let path = if path.extension().is_some_and(|x| x == "app") {
        let bin = path.join("Contents/MacOS");
        let name = path.file_stem().context("Missing application name")?;
        bin.join(name)
    } else {
        path
    };
    Ok(Some(path.canonicalize()?))
}

async fn manage(
    window: &tauri::WebviewWindow,
    runtime: BrowserRuntime,
    action: &str,
    progress: Option<&Channel<u64>>,
) -> Result<Value> {
    if !matches!(action, "status" | "inspect") {
        fs::create_dir_all(runtime.root())?;
    }
    match action {
        "install" => install(&runtime, progress).await?,
        "remove" => remove(&runtime)?,
        "choose" => {
            if let Some(path) = choose(window).await? {
                ensure!(
                    !path.starts_with(runtime.root()),
                    "Select an external browser."
                );
                BrowserRuntime::probe(path.clone())
                    .await
                    .map_err(anyhow::Error::msg)?;
                save(runtime.root(), "custom.json", &serde_json::to_vec(&path)?)?;
            }
        }
        "reset" => save(runtime.root(), "custom.json", b"null")?,
        "inspect" | "status" => {}
        _ => anyhow::bail!("Unknown browser component operation"),
    }
    let mut status = if action == "status" {
        runtime.status()
    } else {
        runtime.inspect().await
    };
    status["release"] = json!(VERSION);
    status["bytes"] = json!(asset().map(|a| a.bytes));
    Ok(status)
}

#[tauri::command]
pub async fn core_browser_component(
    window: tauri::WebviewWindow,
    directory: tauri::State<'_, DiagnosticDirectory>,
    action: String,
    progress: Channel<u64>,
) -> Result<Value, String> {
    crate::require_main_artifact_window(window.label())?;
    let runtime = BrowserRuntime::new(&directory.0.join("browser-profiles"));
    manage(&window, runtime, &action, Some(&progress))
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "downloads the pinned Chrome for Testing package"]
    async fn browser_component_install_probe_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = BrowserRuntime::new(dir.path());
        fs::create_dir_all(runtime.root()).unwrap();
        install(&runtime, None).await.unwrap();
        assert_eq!(runtime.installed().as_deref(), Some(VERSION));
        let executable = runtime.managed().unwrap();
        assert!(
            BrowserRuntime::probe(executable.clone())
                .await
                .unwrap()
                .ends_with(VERSION)
        );
        let lock = runtime.lock().unwrap();
        lock.try_lock_shared().unwrap();
        assert!(remove(&runtime).is_err());
        drop(lock);
        remove(&runtime).unwrap();
        assert!(!executable.exists());
        assert!(runtime.installed().is_none());
    }
}
