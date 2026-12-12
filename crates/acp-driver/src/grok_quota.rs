//! Grok Build account quota, read through `grok usage --json`.
//!
//! Unified Grok 2.x removed the legacy `_x.ai/billing` ACP extension and
//! exposes account plan usage through the read-only `grok usage --json` CLI
//! command. Older Grok 1.x binaries that do not recognize `usage --json` fall
//! back to `_x.ai/billing` in the caller. No session is opened and no model
//! turn is sent.
use super::{
    AcpLaunch, DriverError, ENV_ALLOWLIST, GROK_QUOTA_TTL_MS_I64, QuotaSnapshot, QuotaWindow,
    driver_error_from_channel, lifecycle, now_unix_ms, parse_iso8601_unix,
};
use agent_runtime::Pipe;
use tokio::io::AsyncReadExt;

const GROK_CLI_USAGE_PARSER_VERSION: &str = "grok-cli-usage-v1";
const MAX_OUTPUT_BYTES: u64 = 256 * 1_024;
const CLI_QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(18);
const CLI_EXIT_GRACE: std::time::Duration = std::time::Duration::from_millis(200);

pub(super) enum CliUsageOutcome {
    Snapshot(Box<QuotaSnapshot>),
    /// The binary does not appear to implement `usage --json` (e.g. Grok 1.x
    /// or an ACP-only test fixture); caller may fall back to `_x.ai/billing`.
    Unsupported,
    Error(DriverError),
}

pub(super) async fn read_cli(launch: &AcpLaunch) -> CliUsageOutcome {
    let mut command = launch.executable.command();
    command
        .args(["usage", "--json"])
        .current_dir(agent_runtime::external_path(
            launch.executable.target.temp_directory(),
        ))
        .stdio(Pipe::Null, Pipe::Piped, Pipe::Piped);
    for variable in ENV_ALLOWLIST {
        command.inherit(variable);
    }
    let Ok(mut child) = command.spawn() else {
        return CliUsageOutcome::Error(DriverError::Disconnected(
            "Grok usage query could not start".into(),
        ));
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let process = lifecycle::Process::start_with_grace(child, None, CLI_EXIT_GRACE);
    let output = tokio::time::timeout(CLI_QUERY_TIMEOUT, async {
        let stdout = stdout.ok_or_else(driver_error_from_channel)?;
        let stderr = stderr.ok_or_else(driver_error_from_channel)?;
        let (stdout_bytes, stderr_bytes) = tokio::join!(read_bounded(stdout), read_bounded(stderr));
        Ok::<_, DriverError>((stdout_bytes?, stderr_bytes?))
    })
    .await
    .unwrap_or_else(|_| {
        Err(DriverError::Disconnected(
            "Grok usage query timed out".into(),
        ))
    });
    process.control.request_close();
    // Keep this helper's admission until its OS scope is proven gone.
    while process.control.closed().await.is_err() {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    match output {
        Ok((stdout_bytes, stderr_bytes)) => {
            let stdout_text = String::from_utf8_lossy(&stdout_bytes);
            let stderr_text = String::from_utf8_lossy(&stderr_bytes);
            interpret_cli_output(&stdout_text, &stderr_text)
        }
        Err(error) => CliUsageOutcome::Error(error),
    }
}

async fn read_bounded(stream: agent_runtime::ProcessStream) -> Result<Vec<u8>, DriverError> {
    let mut buffer = Vec::new();
    stream
        .take(MAX_OUTPUT_BYTES)
        .read_to_end(&mut buffer)
        .await
        .map_err(|_| driver_error_from_channel())?;
    Ok(buffer)
}

fn interpret_cli_output(stdout: &str, stderr: &str) -> CliUsageOutcome {
    let stdout_trimmed = stdout.trim();
    if !stdout_trimmed.is_empty()
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(stdout_trimmed)
        && value.is_object()
    {
        return match parse(&value) {
            Ok(snapshot) => CliUsageOutcome::Snapshot(Box::new(snapshot)),
            Err(error) => CliUsageOutcome::Error(error),
        };
    }

    let stderr_trimmed = stderr.trim();
    if stdout_trimmed.is_empty() && stderr_trimmed.is_empty() {
        return CliUsageOutcome::Unsupported;
    }

    let combined = format!("{stderr_trimmed}\n{stdout_trimmed}").to_ascii_lowercase();
    if is_unauthenticated_message(&combined) {
        return CliUsageOutcome::Error(DriverError::NotConfigured(
            "Grok CLI is not logged in".into(),
        ));
    }
    if is_unsupported_subcommand_message(&combined) {
        return CliUsageOutcome::Unsupported;
    }
    if is_connection_error_message(&combined) {
        return CliUsageOutcome::Error(DriverError::Disconnected(
            "Grok usage service unavailable".into(),
        ));
    }
    CliUsageOutcome::Error(DriverError::Protocol("Grok usage query failed".into()))
}

fn is_unauthenticated_message(text: &str) -> bool {
    [
        "not signed in",
        "grok login",
        "not logged in",
        "not authenticated",
        "unauthenticated",
        "authentication required",
        "authentication_required",
        "login required",
        "login_required",
        "unauthorized",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

fn is_unsupported_subcommand_message(text: &str) -> bool {
    [
        "unrecognized subcommand",
        "unknown subcommand",
        "unknown command",
        "invalid subcommand",
        "unexpected argument 'usage'",
        "unexpected argument '--json'",
        "found argument 'usage'",
        "found argument '--json'",
        "unknown flag: --json",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

fn is_connection_error_message(text: &str) -> bool {
    [
        "connection refused",
        "connection reset",
        "network error",
        "timed out",
        "timeout",
        "background service",
        "failed to connect",
        "service unavailable",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

pub(super) fn parse(payload: &serde_json::Value) -> Result<QuotaSnapshot, DriverError> {
    let invalid = || DriverError::Protocol("Grok account usage unavailable or invalid".into());
    let object = payload.as_object().ok_or_else(invalid)?;

    if let Some(status) = object.get("status").and_then(serde_json::Value::as_str)
        && !status.eq_ignore_ascii_case("ok")
    {
        let normalized = status.to_ascii_lowercase();
        if matches!(
            normalized.as_str(),
            "unauthenticated" | "not_signed_in" | "auth_required" | "login_required"
        ) {
            return Err(DriverError::NotConfigured(
                "Grok CLI is not logged in".into(),
            ));
        }
        return Err(invalid());
    }

    let used_field = object
        .get("usedPercent")
        .or_else(|| object.get("used_percent"));
    let used_percent = match used_field {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => {
            let number = value
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or_else(invalid)?;
            Some(number.clamp(0.0, 100.0))
        }
    };

    let resets_at_unix = object
        .get("resetsAt")
        .or_else(|| object.get("resets_at"))
        .and_then(serde_json::Value::as_str)
        .and_then(parse_iso8601_unix);

    if used_percent.is_none() && resets_at_unix.is_none() {
        return Err(invalid());
    }

    let period_raw = object
        .get("period")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let window_minutes = period_raw.map_or(0, period_window_minutes);
    let window_id = period_raw.unwrap_or("billing").to_owned();

    let plan_type = object
        .get("plan")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);

    let on_demand = object
        .get("payAsYouGo")
        .or_else(|| object.get("pay_as_you_go"))
        .and_then(|value| value.get("mode"))
        .and_then(serde_json::Value::as_str)
        .and_then(parse_pay_as_you_go_mode);

    // When pay-as-you-go is active, exhausting the included plan bucket does
    // not block further requests.
    let scope = (on_demand == Some(true)).then(|| "included".to_owned());

    let now = now_unix_ms();
    Ok(QuotaSnapshot {
        balances: Vec::new(),
        session_usage: None,
        windows: vec![QuotaWindow {
            scope,
            id: window_id,
            window_minutes,
            used_percent,
            resets_at_unix,
        }],
        context: None,
        plan_type,
        on_demand,
        collected_at_unix_ms: now,
        stale_after_unix_ms: now.saturating_add(GROK_QUOTA_TTL_MS_I64),
        source: "native_pull".into(),
        confidence: "provider_reported".into(),
        parser_version: GROK_CLI_USAGE_PARSER_VERSION.into(),
        ..Default::default()
    })
}

fn period_window_minutes(period: &str) -> u64 {
    match period.to_ascii_lowercase().as_str() {
        "weekly" | "week" | "usage_period_type_weekly" => 7 * 24 * 60,
        "daily" | "day" | "usage_period_type_daily" => 24 * 60,
        "hourly" | "hour" => 60,
        "5h" | "5hour" | "5hours" | "five_hour" | "five-hour" => 300,
        _ => 0,
    }
}

fn parse_pay_as_you_go_mode(mode: &str) -> Option<bool> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "unlimited" | "limited" | "capped" | "enabled" | "on" => Some(true),
        "off" | "disabled" | "none" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AcpDriver, AcpLaunch, QuotaProvider, SessionResumeCapability};
    use serde_json::json;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn verified_unified_payload() -> serde_json::Value {
        json!({
            "status": "ok",
            "plan": "Premium",
            "period": "weekly",
            "usedPercent": 1.820_151_679_306_608_8,
            "resetsAt": "2026-12-17T03:38:37Z",
            "payAsYouGo": {
                "mode": "unlimited",
                "usedCents": 0
            },
            "partialFailure": null
        })
    }

    #[test]
    fn parses_verified_unified_grok_usage_payload() {
        let snapshot = parse(&verified_unified_payload()).unwrap();
        assert_eq!(snapshot.plan_type.as_deref(), Some("Premium"));
        assert_eq!(snapshot.on_demand, Some(true));
        assert_eq!(snapshot.parser_version, GROK_CLI_USAGE_PARSER_VERSION);
        assert_eq!(snapshot.windows.len(), 1);
        let window = &snapshot.windows[0];
        assert_eq!(window.id, "weekly");
        assert_eq!(window.window_minutes, 10_080);
        assert_eq!(window.used_percent, Some(1.820_151_679_306_608_8));
        assert_eq!(
            window.resets_at_unix,
            parse_iso8601_unix("2026-12-17T03:38:37Z")
        );
        assert_eq!(window.scope.as_deref(), Some("included"));
    }

    #[test]
    fn pay_as_you_go_off_keeps_account_scope_and_clamps_percent() {
        let mut payload = verified_unified_payload();
        payload["usedPercent"] = json!(105.5);
        payload["payAsYouGo"]["mode"] = json!("off");
        let snapshot = parse(&payload).unwrap();
        assert_eq!(snapshot.on_demand, Some(false));
        assert_eq!(snapshot.windows[0].scope, None);
        assert_eq!(snapshot.windows[0].used_percent, Some(100.0));
    }

    #[test]
    fn classifies_missing_login_and_unsupported_subcommands_safely() {
        let CliUsageOutcome::Error(err) = interpret_cli_output(
            "",
            "Error: Not signed in. Run `grok login` to authenticate (token=secret-value).",
        ) else {
            panic!("expected auth error");
        };
        assert!(matches!(err, DriverError::NotConfigured(_)));
        assert!(!err.to_string().contains("secret-value"));
        assert_eq!(
            driver_api::failure::quota_diagnostic(&err),
            "quota_login_required"
        );

        assert!(matches!(
            interpret_cli_output("", "error: unrecognized subcommand 'usage'"),
            CliUsageOutcome::Unsupported
        ));
        assert!(matches!(
            interpret_cli_output("", ""),
            CliUsageOutcome::Unsupported
        ));
    }

    #[test]
    fn rejects_invalid_or_error_json_payloads_without_leaking_text() {
        let err = parse(&json!({
            "status": "error",
            "message": "secret-backend-detail"
        }))
        .unwrap_err();
        assert!(!err.to_string().contains("secret-backend-detail"));

        let auth_err = parse(&json!({"status": "unauthenticated"})).unwrap_err();
        assert!(matches!(auth_err, DriverError::NotConfigured(_)));

        let mut bad_percent = verified_unified_payload();
        bad_percent["usedPercent"] = json!(-5);
        assert!(parse(&bad_percent).is_err());

        assert!(parse(&json!({"status": "ok"})).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn driver_reads_grok_cli_usage_without_starting_acp_and_caches_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("fake-grok");
        let counter = root.path().join("calls");
        let payload = verified_unified_payload().to_string();
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho x >> \"{}\"\nif [ \"$1\" = \"usage\" ] && [ \"$2\" = \"--json\" ]; then\n  printf '%s\\n' '{}'\n  exit 0\nfi\nexit 2\n",
                counter.display(),
                payload
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let driver = AcpDriver::new(
            "grok",
            &agent_domain::InstallationId::new().to_string(),
            AcpLaunch {
                executable: script.into(),
                args: vec!["agent".into(), "stdio".into()],
            },
            None,
            SessionResumeCapability::Unknown,
        )
        .unwrap();

        let snapshot = driver.read_quota(None).await.unwrap();
        assert_eq!(snapshot.plan_type.as_deref(), Some("Premium"));
        assert_eq!(snapshot.windows[0].window_minutes, 10_080);
        assert!(driver.shared.connection.lock().await.is_none());

        let cached = driver.read_quota(None).await.unwrap();
        assert_eq!(cached.collected_at_unix_ms, snapshot.collected_at_unix_ms);
        assert_eq!(
            std::fs::read_to_string(&counter).unwrap().lines().count(),
            1
        );
    }
}
