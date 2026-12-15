//! Ask the native Claude process about its own account; never read or renew credentials here.
use super::{Classified, ClaudeDriver, PROBE_TIMEOUT, native::NativeProcess};
use agent_runtime::TargetExecutable;
use driver_api::{QuotaSnapshot, QuotaWindow};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::{Mutex, watch},
};

const RATE_LIMITED: &str = "claude_quota_rate_limited";
#[derive(Default)]
pub(super) struct Cache {
    admission: Arc<Mutex<()>>,
    pub(super) next_attempt: i64,
    snapshot: Option<QuotaSnapshot>,
    pub(super) failure: Option<&'static str>,
    /// Who the last successful pull said this login is, if it could tell. Readings pushed
    /// by a running session carry no account, so they borrow it instead of going unnamed.
    pub(super) account: Option<driver_api::QuotaAccount>,
}
impl Cache {
    pub(super) fn withholds_reading(&self) -> bool {
        self.failure.is_some()
    }
    pub(super) async fn read(
        &mut self,
        force: bool,
        driver: &ClaudeDriver,
    ) -> Option<QuotaSnapshot> {
        let now = chrono::Utc::now().timestamp_millis();
        if driver
            .quota
            .auth_recovered
            .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            self.failure = None;
            self.snapshot = None;
            self.next_attempt = 0;
        }
        if now >= self.next_attempt
            || (force
                && !matches!(
                    self.failure,
                    Some(RATE_LIMITED | "claude_quota_refresh_busy")
                ))
        {
            self.next_attempt = now + 60_000;
            let result = tokio::time::timeout(
                Duration::from_secs(20),
                pull(
                    driver.executable.clone(),
                    driver.native_version.clone(),
                    driver.stopping.subscribe(),
                    self.admission.clone(),
                ),
            )
            .await
            .unwrap_or(Err("claude_quota_timeout"))
            .and_then(|value| parse_native(&value, now));
            match result {
                Ok(snapshot) => {
                    // A pull that could not name its login leaves it unnamed: keeping the
                    // previous name would put it on another account after a sign-in switch.
                    self.account.clone_from(&snapshot.account);
                    self.snapshot = Some(snapshot);
                    self.failure = None;
                }
                Err(reason) => {
                    self.snapshot = None;
                    self.failure = Some(reason);
                }
            }
        }
        self.snapshot.clone()
    }
}

async fn request(
    stdin: &mut agent_runtime::ProcessInput,
    stdout: &mut BufReader<tokio::io::DuplexStream>,
    id: &str,
    request: Value,
    mut desktop_auth: Option<&mut super::desktop_auth::Lease>,
) -> Result<Value, &'static str> {
    stdin
        .write_all(
            format!(
                "{}\n",
                json!({"type":"control_request","request_id":id,"request":request})
            )
            .as_bytes(),
        )
        .await
        .map_err(|_| "claude_quota_unavailable")?;
    stdin
        .flush()
        .await
        .map_err(|_| "claude_quota_unavailable")?;
    let mut bytes = 0;
    loop {
        let mut line = String::new();
        let size = (&mut *stdout)
            .take(super::FRAME_LIMIT as u64 + 1)
            .read_line(&mut line)
            .await
            .map_err(|_| "claude_quota_unavailable")?;
        bytes += size;
        if size == 0 || bytes > super::FRAME_LIMIT {
            return Err("claude_quota_invalid_response");
        }
        if let Ok(raw) = serde_json::from_str(&line)
            && super::desktop_auth::respond(desktop_auth.as_deref_mut(), &raw, stdin)
                .await
                .map_err(|_| "claude_quota_unavailable")?
        {
            continue;
        }
        if let Some(Classified::ControlResponse {
            request_id,
            success,
            data,
        }) = super::classify(&line)
        {
            if request_id == id {
                return if success {
                    Ok(data)
                } else {
                    let reason = serde_json::from_str::<Value>(&line)
                        .ok()
                        .map_or("claude_quota_unavailable", |raw| {
                            super::turn_failure::control_failure(&raw["response"])
                        });
                    super::desktop_auth::reject_failure(desktop_auth.as_deref(), reason);
                    Err(reason)
                };
            }
        } else if let Ok(raw) = serde_json::from_str::<Value>(&line)
            && let Some(reason) = super::turn_failure::quota_failure(&raw)
        {
            super::desktop_auth::reject_failure(desktop_auth.as_deref(), reason);
            return Err(reason);
        }
    }
}

/// An observer's cancellation cannot release admission before the original CLI retires.
async fn pull(
    executable: TargetExecutable,
    native_version: Option<String>,
    mut owner: watch::Receiver<bool>,
    admission: Arc<Mutex<()>>,
) -> Result<Value, &'static str> {
    let permit = admission.lock_owned().await;
    let (mut reply, result) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let _permit = permit;
        if reply.is_closed() || owner.has_changed().is_err() || *owner.borrow() {
            return;
        }
        let mut command = executable.command();
        command.args(super::session_args(
            &uuid::Uuid::new_v4().to_string(),
            false,
        ));
        command.args([
            "--no-session-persistence",
            "--tools",
            "",
            "--strict-mcp-config",
            "--mcp-config",
            "{\"mcpServers\":{}}",
            "--setting-sources",
            "user",
            "--settings",
            "{\"disableAllHooks\":true}",
        ]);
        command.current_dir(executable.target.temp_directory());
        for variable in super::ENV_ALLOWLIST
            .iter()
            .chain(super::environment::AUTH_VARIABLES)
        {
            command.inherit(variable);
        }
        let mut desktop_auth =
            super::desktop_auth::apply(&executable, native_version.as_deref(), &mut command).await;
        let child = command.spawn();
        let Ok(child) = child else {
            let _ = reply.send(Err("claude_quota_unavailable"));
            return;
        };
        let Ok((native, mut stdin, stdout)) =
            NativeProcess::start_with_grace(child, Duration::from_secs(5))
        else {
            let _ = reply.send(Err("claude_quota_unavailable"));
            return;
        };
        native.observe_owner(owner.clone());
        let mut stdout = BufReader::new(stdout);
        let outcome = tokio::select! {
            biased;
            () = reply.closed() => None,
            _ = owner.changed() => None,
            result = tokio::time::timeout(PROBE_TIMEOUT, async {
                let init = request(&mut stdin, &mut stdout, "dogcodes-quota-init", json!({"subtype":"initialize","hooks":{}}), desktop_auth.as_mut()).await?;
                let mut usage = request(&mut stdin, &mut stdout, "dogcodes-quota", json!({"subtype":"get_usage","skip_behaviors":true}), desktop_auth.as_mut()).await?;
                // Name the login this process actually runs with. With Claude Desktop's
                // sign-in that is the desktop account; the process itself only knows the
                // CLI's, so the desktop profile is asked for instead.
                let account = match desktop_auth.as_ref() {
                    Some(lease) => lease.profile().await.map_or(Value::Null, |profile| serde_json::to_value(profile).unwrap_or(Value::Null)),
                    None => init["account"].clone(),
                };
                if let Some(object) = usage.as_object_mut() {
                    object.insert("dogcodes_account".into(), account);
                }
                Ok(usage)
            }) => Some(result.unwrap_or(Err("claude_quota_timeout"))),
        };
        drop(stdin);
        native.request_close();
        native.confirmed().await;
        if let Some(outcome) = outcome {
            let _ = reply.send(outcome);
        }
    });
    result.await.map_err(|_| "claude_quota_unavailable")?
}

fn rfc3339_unix(value: &Value) -> Option<i64> {
    value
        .as_str()
        .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
        .map(|time| time.timestamp())
}

/// Weekly limits on one model, such as Fable, that have no `seven_day_*` key of their own:
/// `limits[]` rows of kind `weekly_scoped` naming the model.
fn model_scoped_windows(limits: &Value, windows: &mut Vec<QuotaWindow>) {
    for limit in limits["limits"].as_array().into_iter().flatten() {
        if limit["kind"] != "weekly_scoped" {
            continue;
        }
        let Some(name) = limit["scope"]["model"]["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty() && name.len() <= 40)
        else {
            continue;
        };
        let Some(used) = limit["percent"]
            .as_f64()
            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
        else {
            continue;
        };
        if windows.iter().any(|window| {
            window
                .scope
                .as_deref()
                .is_some_and(|scope| scope.eq_ignore_ascii_case(name))
        }) {
            continue;
        }
        windows.push(QuotaWindow {
            id: format!("weekly_scoped:{}", name.to_ascii_lowercase()),
            scope: Some(name.to_owned()),
            window_minutes: 10080,
            used_percent: Some(used),
            resets_at_unix: rfc3339_unix(&limit["resets_at"]),
        });
    }
}

/// `{ amount_minor, currency, exponent }` in major units, with its currency.
fn money(value: &Value) -> Option<(f64, Option<String>)> {
    let minor = value["amount_minor"].as_f64().filter(|v| v.is_finite())?;
    let exponent = value["exponent"].as_i64().unwrap_or(2);
    if !(0..=6).contains(&exponent) {
        return None;
    }
    let currency = value["currency"]
        .as_str()
        .map(str::trim)
        .filter(|code| code.len() == 3 && code.bytes().all(|c| c.is_ascii_uppercase()))
        .map(str::to_owned);
    Some((minor / 10f64.powi(i32::try_from(exponent).ok()?), currency))
}

/// Pay-as-you-go spending past the plan's windows, while it is on or prepaid money is left.
/// `spend` is the current shape; older replies carry only `extra_usage`, in minor units.
fn extra_usage(limits: &Value) -> Option<driver_api::ExtraUsage> {
    let spend = &limits["spend"];
    let legacy = &limits["extra_usage"];
    let used = money(&spend["used"]);
    let limit = money(&spend["limit"]).or_else(|| money(&spend["cap"]["money"]));
    let balance = money(&spend["balance"]);
    let enabled = spend["enabled"] == true || legacy["is_enabled"] == true;
    if !enabled && !balance.as_ref().is_some_and(|(amount, _)| *amount > 0.0) {
        return None;
    }
    if limit.is_none() && balance.is_none() && legacy["is_enabled"] == true {
        let places = legacy["decimal_places"]
            .as_i64()
            .filter(|places| (0..=6).contains(places))
            .unwrap_or(2);
        let scale = 10f64.powi(i32::try_from(places).ok()?);
        let amount = |key: &str| {
            legacy[key]
                .as_f64()
                .filter(|v| v.is_finite())
                .map(|v| v / scale)
        };
        return Some(driver_api::ExtraUsage {
            currency: legacy["currency"]
                .as_str()
                .map(str::trim)
                .filter(|code| code.len() == 3)
                .unwrap_or("USD")
                .to_owned(),
            used: amount("used_credits"),
            limit: amount("monthly_limit"),
            balance: None,
        });
    }
    let currency = [&used, &limit, &balance]
        .into_iter()
        .flatten()
        .find_map(|(_, currency)| currency.clone())
        .unwrap_or_else(|| "USD".into());
    Some(driver_api::ExtraUsage {
        currency,
        used: used.map(|(amount, _)| amount),
        limit: limit.map(|(amount, _)| amount),
        balance: balance.map(|(amount, _)| amount),
    })
}

/// Earned resets of the plan's windows (`cedar_ember`), when the reply carries them: every
/// grant usable now and not paused or expired, with the soonest end.
fn reset_grants(value: &Value, now_ms: i64) -> Option<driver_api::ResetCredits> {
    if value["eligible"] != true {
        return None;
    }
    let mut available = 0u32;
    let mut next_expires_at_unix = None::<i64>;
    for grant in value["grants"].as_array().into_iter().flatten().take(32) {
        let left = grant["resets_left"].as_u64().unwrap_or(0);
        let ends = rfc3339_unix(&grant["ends_at"]);
        if left == 0
            || grant["usable_now"] != true
            || grant["paused"] == true
            || ends.is_some_and(|ends| ends * 1000 <= now_ms)
        {
            continue;
        }
        available = available.saturating_add(u32::try_from(left).unwrap_or(u32::MAX));
        if let Some(ends) = ends {
            next_expires_at_unix =
                Some(next_expires_at_unix.map_or(ends, |soonest| soonest.min(ends)));
        }
    }
    (available > 0).then_some(driver_api::ResetCredits {
        available,
        next_expires_at_unix,
    })
}

fn parse_native(value: &Value, now: i64) -> Result<QuotaSnapshot, &'static str> {
    if value["rate_limits_available"] == false {
        return Err("claude_quota_custom_provider");
    }
    let value_limits = &value["rate_limits"];
    let mut windows = Vec::new();
    for (id, minutes, scope) in [
        ("five_hour", 300, None),
        ("seven_day", 10080, None),
        ("seven_day_opus", 10080, Some("Opus")),
        ("seven_day_sonnet", 10080, Some("Sonnet")),
        ("seven_day_oauth_apps", 10080, Some("OAuth apps")),
        ("seven_day_cowork", 10080, Some("Cowork")),
    ] {
        let node = &value_limits[id];
        if let Some(used) = node["utilization"]
            .as_f64()
            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
        {
            windows.push(QuotaWindow {
                id: id.into(),
                scope: scope.map(str::to_owned),
                window_minutes: minutes,
                used_percent: Some(used),
                resets_at_unix: node["resets_at"]
                    .as_str()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| d.timestamp()),
            });
        }
    }
    if windows.is_empty() {
        return Err("claude_quota_no_windows");
    }
    model_scoped_windows(value_limits, &mut windows);
    let text = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty() && text.len() <= 320)
            .map(str::to_owned)
    };
    let reported = &value["dogcodes_account"];
    let account = Some(driver_api::QuotaAccount {
        email: text(&reported["email"]),
        organization: text(&reported["organization"]),
    })
    .filter(|account| account.email.is_some());
    Ok(QuotaSnapshot {
        windows,
        account,
        collected_at_unix_ms: now,
        stale_after_unix_ms: now + 60_000,
        plan_type: value["subscription_type"].as_str().map(str::to_owned),
        extra_usage: extra_usage(value_limits),
        reset_credits: reset_grants(&value_limits["cedar_ember"], now),
        source: "native_control".into(),
        confidence: "provider_reported".into(),
        parser_version: "claude-get-usage-v1".into(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plain_pro_reading_has_no_extras() {
        // As Claude Code 2.1.333 answers for a Pro login with pay-as-you-go off.
        let usage = json!({"subscription_type": "pro", "rate_limits_available": true, "rate_limits": {
            "five_hour": {"utilization": 15, "resets_at": "2026-12-15T10:00:00Z"},
            "seven_day": {"utilization": 9, "resets_at": "2026-12-20T10:00:00Z"},
            "seven_day_cowork": null, "cedar_ember": null,
            "extra_usage": {"is_enabled": false, "monthly_limit": null, "used_credits": null, "currency": null},
            "limits": [{"kind": "session", "group": "session", "percent": 15, "scope": null}],
            "spend": {"used": {"amount_minor": 0, "currency": "USD", "exponent": 2}, "limit": null, "enabled": false, "balance": null}
        }});
        let snapshot = parse_native(&usage, 1).unwrap();
        assert_eq!(snapshot.windows.len(), 2);
        assert!(snapshot.extra_usage.is_none());
        assert!(snapshot.reset_credits.is_none());
    }

    #[test]
    fn reads_overage_spend_model_windows_and_reset_grants() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-15T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let usage = json!({"rate_limits": {
            "five_hour": {"utilization": 100, "resets_at": "2026-12-15T03:00:00Z"},
            "seven_day": {"utilization": 40},
            "seven_day_cowork": {"utilization": 12},
            "seven_day_opus": {"utilization": 30},
            "limits": [
                {"kind": "weekly_scoped", "percent": 55, "resets_at": "2026-12-20T00:00:00Z", "scope": {"model": {"display_name": "Fable"}}},
                {"kind": "weekly_scoped", "percent": 30, "scope": {"model": {"display_name": "Opus"}}}
            ],
            "spend": {"enabled": true, "used": {"amount_minor": 1250, "currency": "USD", "exponent": 2},
                "limit": {"amount_minor": 5000, "currency": "USD", "exponent": 2}, "balance": null},
            "cedar_ember": {"eligible": true, "grants": [
                {"id": "g1", "resets_left": 1, "usable_now": true, "ends_at": "2026-12-25T00:00:00Z"},
                {"id": "g2", "resets_left": 2, "usable_now": true, "ends_at": "2026-12-22T00:00:00Z"},
                {"id": "g3", "resets_left": 1, "usable_now": false},
                {"id": "g4", "resets_left": 1, "usable_now": true, "ends_at": "2026-12-01T00:00:00Z"}
            ]}
        }});
        let snapshot = parse_native(&usage, now).unwrap();
        let scopes: Vec<_> = snapshot
            .windows
            .iter()
            .map(|w| w.scope.as_deref())
            .collect();
        assert_eq!(
            scopes,
            [None, None, Some("Opus"), Some("Cowork"), Some("Fable")]
        );
        assert_eq!(snapshot.windows[4].used_percent, Some(55.0));
        assert_eq!(
            snapshot.extra_usage,
            Some(driver_api::ExtraUsage {
                currency: "USD".into(),
                used: Some(12.5),
                limit: Some(50.0),
                balance: None
            })
        );
        let grants = snapshot.reset_credits.unwrap();
        assert_eq!(grants.available, 3);
        assert_eq!(
            grants.next_expires_at_unix,
            Some(
                chrono::DateTime::parse_from_rfc3339("2026-12-22T00:00:00Z")
                    .unwrap()
                    .timestamp()
            )
        );
    }

    #[test]
    fn reads_older_extra_usage_in_minor_units() {
        let usage = json!({"rate_limits": {"five_hour": {"utilization": 1},
            "extra_usage": {"is_enabled": true, "monthly_limit": 20000, "used_credits": 350, "currency": "EUR", "decimal_places": 2}}});
        assert_eq!(
            parse_native(&usage, 1).unwrap().extra_usage,
            Some(driver_api::ExtraUsage {
                currency: "EUR".into(),
                used: Some(3.5),
                limit: Some(200.0),
                balance: None
            })
        );
    }

    #[test]
    fn a_reading_carries_the_account_its_process_reported() {
        let usage = json!({
            "rate_limits": {"five_hour": {"utilization": 10.0}},
            "dogcodes_account": {"email": " desk@example.com ", "organization": "Desk Org"}
        });
        let account = parse_native(&usage, 1).unwrap().account.unwrap();
        assert_eq!(account.email.as_deref(), Some("desk@example.com"));
        assert_eq!(account.organization.as_deref(), Some("Desk Org"));
        let unnamed =
            json!({"rate_limits": {"five_hour": {"utilization": 10.0}}, "dogcodes_account": null});
        assert!(parse_native(&unnamed, 1).unwrap().account.is_none());
    }

    #[test]
    fn native_usage_does_not_invent_limits_from_session_cost_or_empty_readings() {
        assert_eq!(
            parse_native(&json!({"rate_limits_available":false}), 0).unwrap_err(),
            "claude_quota_custom_provider"
        );
        assert_eq!(
            parse_native(
                &json!({"rate_limits_available":true,"rate_limits":null,"total_cost_usd":2}),
                0
            )
            .unwrap_err(),
            "claude_quota_no_windows"
        );
        let value = parse_native(&json!({"subscription_type":"pro","rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":40},"seven_day":{"utilization":125},"seven_day_opus":{"utilization":20}}}),10).unwrap();
        assert_eq!(value.windows.len(), 2);
        assert_eq!(value.windows[0].used_percent, Some(40.0));
        assert_eq!(value.plan_type.as_deref(), Some("pro"));
        assert_eq!(value.windows[1].scope.as_deref(), Some("Opus"));
    }
}

#[cfg(all(test, unix))]
mod scope_tests;
