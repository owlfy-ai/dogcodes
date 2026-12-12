//! Shared by the desktop component manager and the long-lived browser daemon.
//! Read the selection on each launch so changes never require a daemon restart.
use super::chromium::{self, Browser};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::Semaphore;

#[derive(Clone)]
pub struct BrowserRuntime {
    root: PathBuf,
}

pub(super) fn runnable(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    {
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(any(windows, unix)))]
    {
        true
    }
}

#[must_use]
pub fn valid_version(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 4
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 8 && part.bytes().all(|b| b.is_ascii_digit())
        })
}

#[must_use]
pub fn shell_name() -> &'static str {
    if cfg!(windows) {
        "chrome-headless-shell.exe"
    } else {
        "chrome-headless-shell"
    }
}

impl BrowserRuntime {
    #[must_use]
    pub fn new(profiles: &Path) -> Self {
        Self {
            root: profiles.join("runtime"),
        }
    }
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
    #[must_use]
    pub fn custom(&self) -> Option<PathBuf> {
        serde_json::from_slice(&fs::read(self.root.join("custom.json")).ok()?).ok()
    }
    #[must_use]
    pub fn installed(&self) -> Option<String> {
        let version = fs::read_to_string(self.root.join("version")).ok()?;
        valid_version(&version).then_some(version)
    }
    #[must_use]
    pub fn managed(&self) -> Option<PathBuf> {
        let path = self.root.join(self.installed()?).join(shell_name());
        runnable(&path).then_some(path)
    }
    fn primary(&self) -> Option<(PathBuf, &'static str)> {
        self.custom()
            .filter(|p| runnable(p))
            .map(|path| (path, "custom"))
            .or_else(|| chromium::executable().map(|path| (path, "system")))
    }
    #[must_use]
    pub fn selected(&self) -> Option<(PathBuf, &'static str)> {
        self.primary()
            .or_else(|| self.managed().map(|path| (path, "managed")))
    }
    pub(super) fn native(&self) -> Option<(PathBuf, u64)> {
        let descriptor: Value =
            serde_json::from_slice(&fs::read(self.root.join("native.json")).ok()?).ok()?;
        let path = PathBuf::from(descriptor["path"].as_str()?);
        let relative = path.strip_prefix(&self.root).ok()?;
        if !relative
            .components()
            .all(|x| matches!(x, std::path::Component::Normal(_)))
            || !relative.to_str()?.starts_with("cef-")
            || !runnable(&path)
        {
            return None;
        }
        Some((path, descriptor["parent"].as_u64()?))
    }

    pub fn lock(&self) -> std::io::Result<File> {
        File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join("use.lock"))
    }
    pub(super) fn launch(&self) -> Result<(PathBuf, Option<File>), String> {
        if let Some((path, _)) = self.primary() {
            return Ok((path, None));
        }
        self.fallback()
    }
    pub(super) fn fallback(&self) -> Result<(PathBuf, Option<File>), String> {
        if self.installed().is_none() {
            return Err("Browser component missing.".into());
        }
        let lock = self.lock().map_err(|e| e.to_string())?;
        lock.try_lock_shared()
            .map_err(|_| "Browser component is being updated.")?;
        Ok((
            self.managed().ok_or("Browser component missing.")?,
            Some(lock),
        ))
    }

    #[must_use]
    pub fn status(&self) -> Value {
        let selected = self.selected();
        json!({"available":selected.is_some(),"path":selected.as_ref().map(|(path,_)|path),
            "source":selected.as_ref().map(|(_,source)|source),"custom":self.custom(),
            "installed":self.installed(),"intact":self.managed().is_some()})
    }

    /// Inspect the same executable a new tab would actually use, including launch fallback.
    pub async fn inspect(&self) -> Value {
        let mut status = self.status();
        if self.selected().is_none() {
            return status;
        }
        let slots = Arc::new(Semaphore::new(1));
        let Ok(permit) = slots.try_acquire_owned() else {
            return status;
        };
        let Ok(browser) = Browser::start_local(permit, None, Some(self)).await else {
            status["failed"] = json!(true);
            return status;
        };
        if browser.runtime_lock.is_some() {
            status["source"] = json!("managed");
            status["path"] = json!(self.managed());
        }
        match Self::version(browser).await {
            Ok(version) => status["version"] = json!(version),
            Err(_) => status["failed"] = json!(true),
        }
        status
    }

    /// Validate using the real CDP transport and a fresh disposable profile.
    pub async fn probe(path: PathBuf) -> Result<String, String> {
        if !runnable(&path) {
            return Err("Browser executable unavailable.".into());
        }
        let slot = Arc::new(Semaphore::new(1))
            .try_acquire_owned()
            .map_err(|e| e.to_string())?;
        Self::version(Browser::start_binary(Arc::new(slot), None, path).await?).await
    }

    async fn version(mut browser: Browser) -> Result<String, String> {
        let result = browser.call("Browser.getVersion", json!({})).await;
        browser.close().await;
        let version = result?["product"].as_str().unwrap_or_default().to_owned();
        if version.is_empty() {
            return Err("No browser version returned.".into());
        }
        Ok(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires an installed Chromium"]
    async fn failed_primary_uses_and_locks_managed_browser() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let runtime = BrowserRuntime::new(root.path());
        let version = "1.2.3.4";
        let directory = runtime.root().join(version);
        fs::create_dir_all(&directory).unwrap();
        fs::write(runtime.root().join("version"), version).unwrap();
        fs::write(runtime.root().join("custom.json"), br#""/usr/bin/false""#).unwrap();
        // Launch the browser at its original path so it finds its adjacent libraries.
        let launcher = directory.join(shell_name());
        let binary = chromium::executable().unwrap();
        let quoted = binary.to_str().unwrap().replace('\'', "'\\''");
        fs::write(&launcher, format!("#!/bin/sh\nexec '{quoted}' \"$@\"\n")).unwrap();
        fs::set_permissions(launcher, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(runtime.selected().unwrap().1, "custom");
        let slots = Arc::new(Semaphore::new(1));
        let permit = slots.clone().try_acquire_owned().unwrap();
        let mut browser = Browser::start_local(permit, None, Some(&runtime))
            .await
            .unwrap();
        assert!(browser.screenshot().await.unwrap().starts_with("/9j/"));
        assert_eq!(slots.available_permits(), 0);
        assert!(runtime.lock().unwrap().try_lock().is_err());
        browser.close().await;
        assert_eq!(slots.available_permits(), 1);
        assert_eq!(runtime.inspect().await["source"], "managed");
        runtime.lock().unwrap().try_lock().unwrap();
    }

    #[test]
    fn selection_and_lock_are_shared_between_desktop_and_daemon() {
        let root = tempfile::tempdir().unwrap();
        let runtime = BrowserRuntime::new(root.path());
        fs::create_dir_all(runtime.root()).unwrap();
        for value in ["../Chrome", "..", "/tmp/test", "123.45.6", "1.2.3.4/.."] {
            fs::write(runtime.root().join("version"), value).unwrap();
            assert!(runtime.installed().is_none());
        }
        let path = std::env::current_exe().unwrap();
        fs::write(
            runtime.root().join("custom.json"),
            serde_json::to_vec(&path).unwrap(),
        )
        .unwrap();
        let daemon = BrowserRuntime::new(root.path());
        assert_eq!(daemon.selected(), Some((path, "custom")));
        let lock = runtime.lock().unwrap();
        lock.try_lock_shared().unwrap();
        assert!(daemon.lock().unwrap().try_lock().is_err());
    }
}
