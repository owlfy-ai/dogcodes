use super::{DriverError, invalid};
use driver_api::{ProviderBalance, QuotaWindow};
use serde_json::Value;

pub(super) fn go(payload: &Value) -> Result<Vec<QuotaWindow>, DriverError> {
    let usage = payload["usage"].as_object().ok_or_else(invalid)?;
    let mut windows = Vec::new();
    for (name, minutes) in [("rolling", 300), ("weekly", 10_080), ("monthly", 0)] {
        let window = usage.get(name).ok_or_else(invalid)?;
        if !matches!(window["status"].as_str(), Some("ok" | "rate-limited")) {
            return Err(invalid());
        }
        let percent = window["percent"]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or_else(invalid)?;
        let reset =
            chrono::DateTime::parse_from_rfc3339(window["resetsAt"].as_str().ok_or_else(invalid)?)
                .map_err(|_| invalid())?
                .timestamp();
        windows.push(QuotaWindow {
            // Informational: OpenCode can use other providers and Go can fall back to credits.
            scope: Some("OpenCode Go".into()),
            id: format!("opencode-go-{name}"),
            window_minutes: minutes,
            used_percent: Some(percent.min(100.0)),
            resets_at_unix: Some(reset),
        });
    }
    Ok(windows)
}

pub(super) fn minimax(payload: &Value, api_key: bool) -> Result<Vec<QuotaWindow>, DriverError> {
    match payload["base_resp"]["status_code"].as_i64() {
        Some(0) => {}
        Some(1004 | 2049) => {
            let reason = if api_key {
                "driver_not_configured"
            } else {
                "authentication_failed"
            };
            return Err(DriverError::NotConfigured(reason.into()));
        }
        Some(2057 | 2062) => {
            return Err(DriverError::NotConfigured("subscription_required".into()));
        }
        Some(429) => return Err(DriverError::Protocol("agent_rate_limited".into())),
        _ => return Err(invalid()),
    }

    let rows = payload["model_remains"].as_array().ok_or_else(invalid)?;
    // Current plans report the shared text pool as `general`. Older Coding Plans
    // report it under a text-model name. Video and other modality rows are separate.
    let row = rows
        .iter()
        .find(|row| row["model_name"] == "general")
        .or_else(|| {
            rows.iter().find(|row| {
                row["model_name"].as_str().is_some_and(|name| {
                    name.starts_with("MiniMax-M") || name.starts_with("coding-plan")
                })
            })
        })
        .ok_or_else(invalid)?;
    let windows: Vec<_> = [
        ("current_interval", "end_time", "minimax-5h", 300),
        (
            "current_weekly",
            "weekly_end_time",
            "minimax-weekly",
            10_080,
        ),
    ]
    .into_iter()
    .filter_map(|(prefix, reset, id, minutes)| {
        if row[format!("{prefix}_status")] == 3 {
            return None;
        }
        let percent = row[format!("{prefix}_remaining_percent")]
            .as_f64()
            .or_else(|| {
                let total = row[format!("{prefix}_total_count")]
                    .as_f64()
                    .filter(|v| *v > 0.0)?;
                // Despite its name, the old usage_count field holds remaining requests.
                let remaining = row[format!("{prefix}_usage_count")].as_f64()?;
                Some(remaining / total * 100.0)
            })
            .filter(|v| (0.0..=100.0).contains(v))?;
        Some(QuotaWindow {
            // Credits or a custom model can keep working after the included pool is empty.
            scope: Some("included".into()),
            id: id.into(),
            window_minutes: minutes,
            used_percent: Some(100.0 - percent),
            resets_at_unix: row[reset]
                .as_i64()
                .filter(|ms| *ms >= 1000)
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|time| time.timestamp()),
        })
    })
    .collect();
    if windows.is_empty() {
        return Err(invalid());
    }
    Ok(windows)
}

fn amount(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && *n >= 0.0)
}
fn balance(label: &str, value: &Value, currency: &str) -> Option<ProviderBalance> {
    if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    Some(ProviderBalance {
        label: label.into(),
        amount: amount(value)?,
        currency: currency.into(),
        granted: false,
    })
}
/// Money the provider gave, shown beside the paid balance only while some is left.
fn granted(label: &str, value: &Value, currency: &str) -> Option<ProviderBalance> {
    balance(label, value, currency)
        .filter(|b| b.amount > 0.0)
        .map(|b| ProviderBalance { granted: true, ..b })
}

/// The workspace's prepaid balance, in micro-cents (100,000,000 to the dollar), which Zen
/// models and Go's "Use balance" draw on. Other billing modes have no balance to show.
pub(super) fn opencode_balance(payload: &Value) -> Result<Vec<ProviderBalance>, DriverError> {
    if payload["billingMode"] != "prepaid" {
        return Err(invalid());
    }
    let micro_cents: i64 = payload["balanceMicroCents"]
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= 20)
        .and_then(|text| text.parse().ok())
        .ok_or_else(invalid)?;
    #[allow(clippy::cast_precision_loss)]
    let amount = micro_cents as f64 / 100_000_000.0;
    Ok(vec![ProviderBalance {
        label: "OpenCode Zen".into(),
        amount,
        currency: "USD".into(),
        granted: false,
    }])
}
pub(super) fn deepseek(payload: &Value) -> Result<Vec<ProviderBalance>, DriverError> {
    let rows = payload["balance_infos"].as_array().ok_or_else(invalid)?;
    let balances: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let currency = row["currency"].as_str()?;
            let paid = balance("DeepSeek API", &row["topped_up_balance"], currency)?;
            Some([
                Some(paid),
                granted("DeepSeek API", &row["granted_balance"], currency),
            ])
        })
        .flatten()
        .flatten()
        .collect();
    if balances.is_empty() {
        return Err(invalid());
    }
    Ok(balances)
}
/// Recharge wallets, then any bonus money left; bonus wallets alone are no reading.
pub(super) fn deepseek_platform(payload: &Value) -> Result<Vec<ProviderBalance>, DriverError> {
    match payload["code"].as_i64() {
        Some(0) => {}
        // Platform rejects an expired or revoked grant inside a 200 envelope.
        Some(40003) => return Err(DriverError::NotConfigured("authentication_failed".into())),
        _ => return Err(invalid()),
    }
    let data = &payload["data"]["biz_data"];
    let rows = data["normal_wallets"].as_array().ok_or_else(invalid)?;
    let mut balances: Vec<_> = rows
        .iter()
        .filter_map(|row| balance("DeepSeek", &row["balance"], row["currency"].as_str()?))
        .collect();
    if balances.is_empty() {
        return Err(invalid());
    }
    balances.extend(
        data["bonus_wallets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| granted("DeepSeek", &row["balance"], row["currency"].as_str()?)),
    );
    Ok(balances)
}
pub(super) fn sub2api(payload: &Value, label: &str) -> Result<Vec<ProviderBalance>, DriverError> {
    if payload["isValid"] == false
        || !matches!(
            payload["mode"].as_str(),
            Some("unrestricted" | "quota_limited")
        )
    {
        return Err(invalid());
    }
    let currency = payload["unit"].as_str().ok_or_else(invalid)?;
    let value = [
        &payload["balance"],
        &payload["remaining"],
        &payload["quota"]["remaining"],
    ]
    .into_iter()
    .find_map(|value| balance(label, value, currency))
    .ok_or_else(invalid)?;
    Ok(vec![value])
}
