//! Kiro's read-only ACP account extension. Never creates a session or model turn.
use super::{
    Agent, ConnectionTo, DriverError, QuotaSnapshot, QuotaWindow, map_session_error, now_unix_ms,
};
pub(super) async fn read(
    connection: &ConnectionTo<Agent>,
) -> Result<serde_json::Value, DriverError> {
    let request =
        agent_client_protocol::UntypedMessage::new("_kiro/account/getUsage", serde_json::json!({}))
            .map_err(|_| DriverError::Protocol("Invalid Kiro usage request".into()))?;
    tokio::time::timeout(
        std::time::Duration::from_secs(12),
        connection.send_request(request).block_task(),
    )
    .await
    .map_err(|_| DriverError::Disconnected("Kiro account usage timed out".into()))?
    .map_err(|error| map_session_error(&error, "Kiro account usage request failed", None))
}

pub(super) fn parse(payload: &serde_json::Value) -> Result<QuotaSnapshot, DriverError> {
    let invalid = || DriverError::Protocol("Kiro account usage unavailable or invalid".into());
    if payload.get("success").is_some_and(|value| value != true) {
        return Err(invalid());
    }
    let data = payload.get("data").unwrap_or(payload);
    let resources = data["usageBreakdowns"].as_array().ok_or_else(invalid)?;
    // Credits are an included allowance, not an account-wide spending ceiling:
    // bonus/add-on balances and overages can still make requests available.
    let credit = resources
        .iter()
        .find(|entry| entry["resourceType"] == "CREDIT")
        .ok_or_else(invalid)?;
    if credit["hasLimit"] == false {
        return Err(DriverError::CapabilityUnavailable(
            "Kiro reports no finite credit allowance".into(),
        ));
    }
    let used = credit["used"]
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .ok_or_else(invalid)?;
    let limit = credit["limit"]
        .as_f64()
        .filter(|n| n.is_finite() && *n > 0.0)
        .ok_or_else(invalid)?;
    // Native `percentage` is rounded to whole numbers; derive from exact usage.
    let used_percent = (used / limit * 100.0).clamp(0.0, 100.0);
    let plan = data["planName"].as_str().unwrap_or("Kiro").to_owned();
    let reset = data["billingCycleReset"].as_str();
    let resets_at_unix = reset.and_then(super::parse_iso8601_unix);
    // A date alone has no timezone or time of day. Keep it for display without
    // inventing a reset timestamp that could expire the reading too soon.
    let native_reset_on = reset
        .filter(|_| resets_at_unix.is_none())
        .filter(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok())
        .map(str::to_owned);
    let on_demand = (data["overagesEnabled"] == true).then_some(true);
    let bonus_quota = data["bonusCredits"]
        .as_array()
        .is_some_and(|items| !items.is_empty());
    let purchased_quota = data["addOnCredits"]
        .as_array()
        .is_some_and(|items| !items.is_empty());
    let now = now_unix_ms();
    Ok(QuotaSnapshot {
        balances: Vec::new(),
        session_usage: None,
        windows: vec![QuotaWindow {
            scope: Some("included".into()),
            id: "kiro-included".into(),
            window_minutes: 0,
            used_percent: Some(used_percent),
            resets_at_unix,
        }],
        context: None,
        plan_type: Some(plan),
        native_reset_on,
        on_demand,
        bonus_quota,
        purchased_quota,
        collected_at_unix_ms: now,
        stale_after_unix_ms: now.saturating_add(30_000),
        account: None,
        credits: None,
        reset_credits: None,
        extra_usage: None,
        source: "native_pull".into(),
        confidence: "provider_reported".into(),
        parser_version: "kiro-account-usage-v1".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AcpDriver, AcpLaunch, QuotaProvider, SessionResumeCapability};
    use serde_json::json;
    use std::path::PathBuf;

    fn fixture() -> serde_json::Value {
        json!({"success":true,"data":{"planName":"KIRO FREE","billingCycleReset":"2026-10-01","overagesEnabled":false,"usageBreakdowns":[{"resourceType":"CREDIT","displayName":"Credits","used":0.08,"limit":50,"percentage":0,"hasLimit":true}],"bonusCredits":[],"addOnCredits":[]}})
    }

    #[test]
    fn exact_usage_and_native_date_are_preserved_without_inventing_a_hard_limit() {
        let snapshot = parse(&fixture()).unwrap();
        assert_eq!(snapshot.windows[0].used_percent, Some(0.16));
        assert_eq!(snapshot.windows[0].scope.as_deref(), Some("included"));
        assert_eq!(snapshot.windows[0].resets_at_unix, None);
        assert_eq!(snapshot.plan_type.as_deref(), Some("KIRO FREE"));
        assert_eq!(snapshot.native_reset_on.as_deref(), Some("2026-10-01"));
        assert_eq!(snapshot.on_demand, None);
        assert_eq!(
            snapshot.stale_after_unix_ms - snapshot.collected_at_unix_ms,
            30_000
        );
    }

    #[test]
    fn overages_and_supplemental_pools_do_not_become_exhausted_account_limits() {
        let mut data = fixture()["data"].clone();
        data["usageBreakdowns"][0]["used"] = json!(75);
        data["overagesEnabled"] = json!(true);
        data["bonusCredits"] = json!([{}]);
        data["addOnCredits"] = json!([{}]);
        data["billingCycleReset"] = json!("2026-10-01T00:00:00Z");
        let snapshot = parse(&data).unwrap();
        assert_eq!(snapshot.windows[0].used_percent, Some(100.0));
        assert!(snapshot.windows[0].scope.is_some());
        assert!(snapshot.windows[0].resets_at_unix.is_some());
        assert_eq!(snapshot.plan_type.as_deref(), Some("KIRO FREE"));
        assert_eq!(snapshot.native_reset_on, None);
        assert_eq!(snapshot.on_demand, Some(true));
        assert!(snapshot.bonus_quota);
        assert!(snapshot.purchased_quota);
    }

    #[test]
    fn rejects_failed_missing_unlimited_or_malformed_allowances() {
        for payload in [
            json!({}),
            json!({"success":false,"message":"secret-native-message","data":fixture()["data"]}),
            json!({"usageBreakdowns":[]}),
        ] {
            let error = parse(&payload).unwrap_err().to_string();
            assert!(!error.contains("secret-native-message"));
        }
        for (key, value) in [
            ("limit", json!(0)),
            ("used", json!(-1)),
            ("used", json!(null)),
            ("limit", json!("50")),
            ("hasLimit", json!(false)),
        ] {
            let mut payload = fixture();
            payload["data"]["usageBreakdowns"][0][key] = value;
            assert!(parse(&payload).is_err());
        }
    }

    #[tokio::test]
    async fn a_fresh_account_cache_never_starts_a_native_process() {
        let driver = AcpDriver::new(
            "kiro",
            &agent_domain::InstallationId::new().to_string(),
            AcpLaunch {
                executable: (PathBuf::from("/missing-kiro-must-not-spawn")).into(),
                args: vec![],
            },
            None,
            SessionResumeCapability::Supported,
        )
        .unwrap();
        let cached = parse(&fixture()).unwrap();
        driver.shared.quota.record_account(cached.clone());
        let (first, second) = tokio::join!(driver.read_quota(None), driver.read_quota(None));
        assert_eq!(first.unwrap(), cached);
        assert_eq!(second.unwrap(), cached);
        assert!(driver.shared.connection.lock().await.is_none());
    }

    #[tokio::test]
    #[ignore = "requires local logged-in Kiro; account read only, no session or model turn"]
    async fn real_kiro_account_read_only() {
        let executable = PathBuf::from(std::env::var("HOME").unwrap()).join(".local/bin/kiro-cli");
        let driver = AcpDriver::new(
            "kiro",
            &agent_domain::InstallationId::new().to_string(),
            AcpLaunch {
                executable: executable.into(),
                args: ["acp", "--agent-engine", "v3", "--auth-method", "cli"]
                    .map(str::to_owned)
                    .to_vec(),
            },
            None,
            SessionResumeCapability::Supported,
        )
        .unwrap();
        let snapshot = driver.read_quota(None).await.unwrap();
        assert_eq!(snapshot.windows.len(), 1);
        assert!(snapshot.windows[0].used_percent.is_some());
        assert_eq!(snapshot.source, "native_pull");
        let cached = driver.read_quota(None).await.unwrap();
        assert_eq!(snapshot.collected_at_unix_ms, cached.collected_at_unix_ms);
        let refreshed = driver.read_quota_with_refresh(None, true).await.unwrap();
        assert!(refreshed.collected_at_unix_ms >= snapshot.collected_at_unix_ms);
    }
}
