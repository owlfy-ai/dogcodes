//! Unscoped metadata can reuse the readiness control channel. Other helpers are
//! serialized through physical retirement, including when their caller leaves.
use super::{
    AsyncBufReadExt, AsyncWriteExt, BufReader, ClaudeDriver, ClaudeLaunch, DriverError,
    PROBE_TIMEOUT, Value, native::NativeProcess, spawn,
};
use driver_api::{ModelCatalog, ModelOption, ThinkingOption};
use futures::FutureExt;
use std::panic::AssertUnwindSafe;
use tokio::io::AsyncReadExt;

pub(super) async fn read(
    driver: &ClaudeDriver,
    workspace: Option<&str>,
) -> Result<ModelCatalog, DriverError> {
    read_with_auto(driver, workspace)
        .await
        .map(|(catalog, _)| catalog)
}

pub(super) async fn read_with_auto(
    driver: &ClaudeDriver,
    workspace: Option<&str>,
) -> Result<(ModelCatalog, bool), DriverError> {
    // A cancelled waiter never starts a helper. This gate is separate from
    // live sessions, so reading a menu cannot wait behind a running prompt.
    let admission = driver.catalog_probe.clone().lock_owned().await;
    let prepared = driver.ready_connection.lock().await.take();
    let ready_slot = driver.ready_connection.clone();
    let executable = driver.executable.clone();
    let native_version = driver.native_version.clone();
    let workspace = workspace.map(str::to_owned);
    let (observer, mut owner) = tokio::sync::watch::channel(false);
    let result = tokio::spawn(async move {
        let _admission = admission;
        if owner.has_changed().is_err() {
            if let Some(connection) = prepared {
                connection.retire().await;
            }
            return Err(DriverError::Disconnected(
                "Claude catalog observer ended".into(),
            ));
        }
        let prepared = if let Some(connection) = prepared {
            if workspace.is_none() && !connection.native.stopping() {
                Some(connection)
            } else {
                connection.retire().await;
                None
            }
        } else {
            None
        };
        if owner.has_changed().is_err() {
            if let Some(connection) = prepared {
                connection.retire().await;
            }
            return Err(DriverError::Disconnected(
                "Claude catalog observer ended".into(),
            ));
        }
        let keep_ready = prepared.is_some();
        let mut connection = if let Some(connection) = prepared {
            connection
        } else {
            let temp_directory = executable.target.temp_directory();
            let child = spawn(
                &ClaudeLaunch { executable, native_version },
                &uuid::Uuid::new_v4().to_string(),
                false,
                Some(workspace.as_deref().unwrap_or(&temp_directory.to_string_lossy())),
            ).await?;
            // Reuse the business-session supervisor: drain both pipes and retain
            // the original OS scope independently of this observer's lifetime.
            let (native, stdin, stdout) = NativeProcess::start(child.child)?;
            super::readiness::ReadyConnection {
                desktop_auth: child.desktop_auth,
                native,
                stdin,
                stdout: BufReader::new(stdout),
            }
        };
        let result = tokio::select! {
            biased;
            _ = owner.changed() => Err(DriverError::Disconnected("Claude catalog observer ended".into())),
            result = async { AssertUnwindSafe(tokio::time::timeout(
            PROBE_TIMEOUT,
            read_catalog(&mut connection.stdin, &mut connection.stdout, connection.desktop_auth.as_mut()),
        ))
        .catch_unwind()
        .await
        .unwrap_or_else(|_| {
            Ok(Err(DriverError::Disconnected(
                "Claude catalog worker ended unexpectedly".into(),
            )))
        })
        .map_err(|_| DriverError::Disconnected("backendText.m5b7ea04d".into()))
        .and_then(std::convert::identity) } => result,
        };
        if keep_ready && result.is_ok() && owner.has_changed().is_ok() && !connection.native.stopping() {
            *ready_slot.lock().await = Some(connection);
            return result;
        }
        connection.retire().await;
        result
    })
    .await
    .map_err(|_| {
        DriverError::Disconnected("Claude catalog worker ended without a result".into())
    })?;
    drop(observer);
    result
}

async fn read_catalog(
    stdin: &mut agent_runtime::ProcessInput,
    stdout: &mut BufReader<tokio::io::DuplexStream>,
    mut desktop_auth: Option<&mut super::desktop_auth::Lease>,
) -> Result<(ModelCatalog, bool), DriverError> {
    stdin.write_all(b"{\"type\":\"control_request\",\"request_id\":\"model-catalog\",\"request\":{\"subtype\":\"initialize\",\"hooks\":{}}}\n").await.map_err(|_| DriverError::Disconnected("Claude model request failed".into()))?;
    stdin
        .flush()
        .await
        .map_err(|_| DriverError::Disconnected("Claude model request failed".into()))?;
    let mut reader = stdout.take(1024 * 1024);
    let mut line = String::new();
    loop {
        line.clear();
        if reader
            .read_line(&mut line)
            .await
            .map_err(|_| DriverError::Protocol("Claude model response unavailable".into()))?
            == 0
        {
            break;
        }
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if super::desktop_auth::respond(desktop_auth.as_deref_mut(), &value, stdin)
            .await
            .map_err(|_| DriverError::Disconnected("Claude auth callback unavailable".into()))?
        {
            continue;
        }
        if value["type"] != "control_response" || value["response"]["request_id"] != "model-catalog"
        {
            continue;
        }
        return catalog(&value["response"]["response"]);
    }
    Err(DriverError::Protocol(
        "Claude model response ended early".into(),
    ))
}

fn resolved_model_label(model: &str) -> Option<String> {
    let (model, context) = match model.split_once('[') {
        Some((model, context)) => (model, Some(context.strip_suffix(']')?)),
        None => (model, None),
    };
    let (family, version) = model.strip_prefix("claude-")?.split_once('-')?;
    let family = match family {
        "opus" => "Opus",
        "sonnet" => "Sonnet",
        "haiku" => "Haiku",
        "fable" => "Fable",
        _ => return None,
    };
    let version = version
        .rsplit_once('-')
        .filter(|(_, date)| date.len() == 8 && date.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(version, |(version, _)| version);
    if !version
        .split('-')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let mut label = format!("{family} {}", version.replace('-', "."));
    if let Some(context) = context {
        use std::fmt::Write as _;
        let _ = write!(label, " ({} context)", context.to_ascii_uppercase());
    }
    Some(label)
}

pub(super) fn catalog(value: &Value) -> Result<(ModelCatalog, bool), DriverError> {
    let rows = value
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(|| DriverError::CapabilityUnavailable("backendText.mb1a5d447".into()))?;
    let mut catalog = ModelCatalog::default();
    for row in rows {
        let Some(id) = row["value"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        if catalog.models.iter().any(|m| m.id == id) {
            continue;
        }
        let label = if id == "default" {
            None
        } else {
            row["resolvedModel"].as_str().and_then(resolved_model_label)
        };
        let label = label
            .as_deref()
            .or(row["displayName"].as_str())
            .unwrap_or(id);
        let mut model = ModelOption::new(id, label);
        model.thinking_options = ["off", "auto", "low", "medium", "high", "xhigh", "max"]
            .iter()
            .map(|id| ThinkingOption {
                id: (*id).into(),
                label: (*id).into(),
            })
            .collect();
        model.default_thinking = Some("auto".into());
        catalog.models.push(model);
    }
    if catalog.models.is_empty() {
        return Err(DriverError::CapabilityUnavailable(
            "backendText.mb4bec615".into(),
        ));
    }
    catalog.default_model = catalog.models.first().map(|model| model.id.clone());
    // Multiple selectors can resolve to the same display name.
    let labels: Vec<_> = catalog.models.iter().map(|m| m.label.clone()).collect();
    for model in &mut catalog.models {
        if labels.iter().filter(|label| **label == model.label).count() > 1 {
            model.label = format!("{} ({})", model.label, model.id);
        }
    }
    Ok((catalog, rows.iter().any(|r| r["supportsAutoMode"] == true)))
}

#[cfg(test)]
mod installed_tests {
    use super::*;
    #[test]
    fn catalog_preserves_native_order_without_inserting_a_default_model() {
        let (catalog, _) = catalog(&serde_json::json!({"models":[
            {"value":"first","displayName":"First"},
            {"value":"second","displayName":"Second"}
        ]}))
        .unwrap();
        assert_eq!(
            catalog
                .models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert_eq!(catalog.default_model.as_deref(), Some("first"));
    }

    #[test]
    fn catalog_names_models_by_resolved_version_and_preserves_native_selectors() {
        for (opus_name, fable_id, fable_name) in [
            ("Opus", "claude-fable-5-2[1m]", "Fable"),
            ("Opus 5.5", "fable", "Fable 5.2"),
        ] {
            let (catalog, _) = catalog(&serde_json::json!({"models": [
                {"value":"default", "displayName":"Default (recommended)", "resolvedModel":"claude-opus-5-5"},
                {"value":"opus", "displayName":opus_name, "resolvedModel":"claude-opus-5-5"},
                {"value":fable_id, "displayName":fable_name, "resolvedModel":"claude-fable-5-2"},
                {"value":"haiku", "displayName":"Haiku", "resolvedModel":"claude-haiku-4-5-20251001"},
                {"value":"sonnet[1m]", "displayName":"Sonnet", "resolvedModel":"claude-sonnet-5[1m]"},
                {"value":"router", "displayName":"My gateway", "resolvedModel":"provider/claude-opus-5-5"},
                {"value":"legacy", "displayName":"Legacy"},
                {"value":"unnamed"}
            ]}))
            .unwrap();

            let models: Vec<_> = catalog
                .models
                .iter()
                .map(|model| (model.id.as_str(), model.label.as_str()))
                .collect();
            assert_eq!(
                models,
                [
                    ("default", "Default (recommended)"),
                    ("opus", "Opus 5.5"),
                    (fable_id, "Fable 5.2"),
                    ("haiku", "Haiku 4.5"),
                    ("sonnet[1m]", "Sonnet 5 (1M context)"),
                    ("router", "My gateway"),
                    ("legacy", "Legacy"),
                    ("unnamed", "unnamed"),
                ]
            );
            assert_eq!(catalog.default_model.as_deref(), Some("default"));
        }
    }

    #[tokio::test]
    #[ignore = "reads the locally installed Claude model catalog, no model turn"]
    async fn local_model_catalog() {
        let path = std::env::var("DOGCODES_CLAUDE_BINARY").unwrap();
        let driver = ClaudeDriver::new(
            "claude-code",
            &agent_domain::InstallationId::new().to_string(),
            std::path::PathBuf::from(path),
            None,
            driver_api::SessionResumeCapability::Supported,
        )
        .unwrap();
        let catalog = read(&driver, None).await.unwrap();
        assert!(!catalog.models.is_empty());
        println!("{}", serde_json::to_string(&catalog).unwrap());
    }
}

#[cfg(all(test, unix))]
mod scope_tests;
