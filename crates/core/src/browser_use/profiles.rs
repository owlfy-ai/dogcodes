use std::{
    fs::File,
    path::{Path, PathBuf},
};

pub(super) struct Profile {
    pub path: PathBuf,
    _lock: File,
}

pub(super) fn named_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.len() > 40
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(
            "Use up to 40 lowercase letters, digits, or hyphens for the profile name.".into(),
        );
    }
    Ok(root.join(format!("profile-{name}")))
}

pub(super) async fn list(root: &Path) -> Result<Vec<String>, String> {
    create_directory(root).await?;
    let mut entries = tokio::fs::read_dir(root)
        .await
        .map_err(|error| error.to_string())?;
    let mut names = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| error.to_string())?
    {
        if entry
            .file_type()
            .await
            .map_err(|error| error.to_string())?
            .is_dir()
            && let Some(name) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("profile-"))
            && named_path(root, name).is_ok()
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

pub(super) async fn create_directory(path: &Path) -> Result<(), String> {
    let mut builder = tokio::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder
        .create(path)
        .await
        .map_err(|error| error.to_string())
}

impl Profile {
    pub(super) async fn claim(path: PathBuf) -> Result<Self, String> {
        create_directory(&path).await?;
        tokio::task::spawn_blocking(move || {
            if !std::fs::symlink_metadata(&path).is_ok_and(|info| info.is_dir()) {
                return Err("Browser profile path is not a directory.".into());
            }
            let lock = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(path.join(".dogcodes-profile-lock"))
                .map_err(|error| error.to_string())?;
            lock.try_lock().map_err(
                |_| "This profile is in use in another conversation. Close that page first.",
            )?;
            let endpoint = path.join("DevToolsActivePort");
            match std::fs::remove_file(endpoint) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            Ok(Self { path, _lock: lock })
        })
        .await
        .map_err(|error| error.to_string())?
    }
}
