//! Muse owns the login and returns subscription usage without a model turn.
use super::{AcpLaunch, DriverError, QuotaSnapshot, QuotaWindow, now_unix_ms};
use serde_json::Value;

pub(super) async fn read(launch: &AcpLaunch) -> Result<QuotaSnapshot, DriverError> {
    let (out, err) = super::usage_cli::read(launch, "Muse").await?;
    if out.is_empty() && String::from_utf8_lossy(&err).contains("not logged in") {
        return Err(DriverError::NotConfigured("Muse requires login".into()));
    }
    let data: Value = serde_json::from_slice(&out)
        .map_err(|_| DriverError::Disconnected("Muse usage unavailable".into()))?;
    parse(data.get("usage").unwrap_or(&data))
}

fn parse(data: &Value) -> Result<QuotaSnapshot, DriverError> {
    let invalid = || DriverError::Protocol("Invalid Muse usage".into());
    let window = |id: &str, minutes: u64| -> Result<QuotaWindow, DriverError> {
        let item = &data[id];
        let percent = item["usedPercent"]
            .as_f64()
            .filter(|n| *n >= 0.0)
            .ok_or_else(invalid)?;
        let reset = item["resetsAtMs"]
            .as_i64()
            .filter(|ms| *ms > 0)
            .ok_or_else(invalid)?;
        Ok(QuotaWindow {
            scope: None,
            id: id.into(),
            window_minutes: minutes,
            used_percent: Some(percent.min(100.0)),
            resets_at_unix: Some(reset / 1000),
        })
    };
    let minutes = data["window"]["windowDurationMins"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(invalid)?;
    let now = now_unix_ms();
    Ok(QuotaSnapshot {
        windows: vec![window("window", minutes)?, window("weekly", 7 * 24 * 60)?],
        plan_type: data["tier"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        collected_at_unix_ms: now,
        stale_after_unix_ms: now.saturating_add(60_000),
        source: "native_pull".into(),
        confidence: "provider_reported".into(),
        parser_version: "muse-cli-usage-v1".into(),
        ..Default::default()
    })
}

#[test]
fn reads_muse_subscription_windows_without_inventing_an_empty_balance() {
    let value = serde_json::json!({"tier":"Test","window":{"usedPercent":28,"resetsAtMs":1800000000000_i64,"windowDurationMins":300},"weekly":{"usedPercent":101,"resetsAtMs":1800100000000_i64}});
    let report = parse(&value).unwrap();
    assert_eq!(report.windows[0].window_minutes, 300);
    assert_eq!(report.windows[0].resets_at_unix, Some(1800000000));
    assert_eq!(report.windows[1].window_minutes, 10080);
    assert_eq!(report.windows[1].used_percent, Some(100.0));
    assert!(parse(&Value::Null).is_err());
}
