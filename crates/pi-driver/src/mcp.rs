use agent_runtime::SharedTarget;
use driver_api::{AppMcp, DriverError};
use std::{fmt::Write as _, path::PathBuf};

/// Pi loads an extension for this process only. Never modify project or user mcp.json.
pub(super) struct Extension {
    pub path: PathBuf,
    _local: Option<tempfile::TempDir>,
    remote: Option<(SharedTarget, PathBuf)>,
}

impl Extension {
    pub async fn prepare(
        target: &SharedTarget,
        servers: &[AppMcp],
    ) -> Result<Option<Self>, DriverError> {
        if servers.is_empty() {
            return Ok(None);
        }
        let error = |err: std::io::Error| {
            DriverError::CapabilityUnavailable(format!("Could not stage Pi device tools: {err}"))
        };
        let mut source = String::from("export default function (pi) {\n");
        for server in servers {
            let mut config = server.server_config();
            config["exposure"] = "direct".into();
            config["timeout"] = 150.into();
            let _ = writeln!(
                source,
                "  pi.registerMcpServer({}, {});",
                serde_json::json!(server.name),
                config
            );
        }
        source.push_str("}\n");
        if target.is_local() {
            let mut builder = tempfile::Builder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                builder.permissions(std::fs::Permissions::from_mode(0o700));
            }
            let dir = builder.prefix("dogcodes-pi-").tempdir().map_err(error)?;
            let path = dir.path().join("devices.mjs");
            std::fs::write(&path, source).map_err(error)?;
            return Ok(Some(Self {
                path,
                _local: Some(dir),
                remote: None,
            }));
        }
        let dir = agent_runtime::create_target_directory(target)
            .await
            .map_err(error)?;
        let path = format!("{}/devices.mjs", dir.display());
        let extension = Self {
            path: PathBuf::from(&path),
            _local: None,
            remote: Some((target.clone(), dir)),
        };
        agent_runtime::write_target_file(target, &path, source.as_bytes())
            .await
            .map_err(error)?;
        Ok(Some(extension))
    }
}
impl Drop for Extension {
    fn drop(&mut self) {
        if let Some((target, dir)) = self.remote.take() {
            tokio::spawn(async move {
                let _ = agent_runtime::remove_target_directory(&target, &dir).await;
            });
        }
    }
}
