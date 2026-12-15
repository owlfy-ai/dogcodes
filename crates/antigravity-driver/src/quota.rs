//! Read-only native /usage command; never submitted as a model prompt.
use super::{
    AntigravityDriver, Classified, DriverError, ExecutorRef, FRAME_LIMIT, Value, async_trait,
    auth_backoff_kind, classify, is_transport_error, prepare_print_command, record_auth_failure,
};
use agent_runtime::{Pipe, TargetCommand};
use driver_api::{QuotaProvider, QuotaSnapshot, QuotaWindow};
use tokio::io::AsyncReadExt;

// Native /usage includes silent login and quota refresh; observed cold starts exceed 20s.
const QUOTA_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);

fn resolve_quota(
    cache: &mut Option<QuotaSnapshot>,
    result: Result<QuotaSnapshot, DriverError>,
    force: bool,
) -> Result<QuotaSnapshot, DriverError> {
    match result {
        Ok(snapshot) => {
            *cache = Some(snapshot.clone());
            Ok(snapshot)
        }
        Err(error) if driver_api::failure::invalidates_account_quota(&error) => {
            *cache = None;
            Err(error)
        }
        Err(error) if force => Err(error),
        Err(error) => cache.clone().ok_or(error),
    }
}

fn parse_usage(value: &Value) -> Option<Vec<QuotaWindow>> {
    if value["event"] != "command_result" || value["command"]["name"] != "usage" {
        return None;
    }
    let groups = value["command"]["data"]["groups"].as_array()?;
    let mut windows = Vec::new();
    for group in groups {
        let scope = group["name"].as_str()?;
        for bucket in group["buckets"].as_array()? {
            let minutes = match bucket["window"].as_str()? {
                "5h" => 300,
                "weekly" => 10_080,
                _ => continue,
            };
            let fraction = bucket["remaining_fraction"].as_f64()?;
            if !(0.0..=1.0).contains(&fraction) {
                return None;
            }
            // An untouched bucket (100% remaining) has no reset scheduled; agy omits the
            // field then. A present but malformed time still rejects the payload.
            let reset = match bucket.get("reset_time").filter(|v| !v.is_null()) {
                Some(time) => Some(chrono::DateTime::parse_from_rfc3339(time.as_str()?).ok()?),
                None => None,
            };
            windows.push(QuotaWindow {
                id: format!("{scope}:{}", bucket["id"].as_str()?),
                scope: Some(scope.to_owned()),
                window_minutes: minutes,
                used_percent: Some((1.0 - fraction) * 100.0),
                resets_at_unix: reset.map(|reset| reset.timestamp()),
            });
        }
    }
    windows.sort_by_key(|window| window.window_minutes);
    (!windows.is_empty()).then_some(windows)
}

#[async_trait]
impl QuotaProvider for AntigravityDriver {
    async fn read_session_usage(
        &self,
        id: &str,
    ) -> Option<driver_api::usage::SessionUsageSnapshot> {
        if let Some(acp) = &self.acp {
            return acp.read_session_usage(id).await;
        }
        let process = {
            let processes = self.processes.lock().await;
            processes.get(id).cloned().or_else(|| {
                processes
                    .values()
                    .find(|p| p.native_id.lock().unwrap().as_deref() == Some(id))
                    .cloned()
            })
        }?;
        let mut usage = process
            .usage
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(driver_api::usage::SessionUsageSnapshot::new);
        if let Some(context) = super::session_usage::read(&process).await {
            usage.context_used_tokens = context.context_used_tokens;
            usage.context_window_tokens = context.context_window_tokens;
            usage.observed_at_unix_ms = context.observed_at_unix_ms;
        }
        usage.has_data().then_some(usage)
    }

    fn executor(&self) -> &ExecutorRef {
        &self.executor
    }

    async fn read_quota(
        &self,
        native_session_id: Option<&str>,
    ) -> Result<QuotaSnapshot, DriverError> {
        self.read_quota_with_refresh(native_session_id, false).await
    }

    async fn read_quota_with_refresh(
        &self,
        _: Option<&str>,
        force: bool,
    ) -> Result<QuotaSnapshot, DriverError> {
        let mut cache = self.quota_cache.lock().await;
        // A failure from a live turn overrides even a still-fresh account reading.
        if let Some(kind) = auth_backoff_kind(&self.backoff).await {
            return resolve_quota(
                &mut cache,
                Err(DriverError::NotConfigured(kind.into())),
                force,
            );
        }
        let now = chrono::Utc::now().timestamp_millis();
        if let Some(snapshot) = cache
            .as_ref()
            .filter(|s| !force && now < s.stale_after_unix_ms)
        {
            return Ok(snapshot.clone());
        }
        let result = tokio::time::timeout(QUOTA_TIMEOUT, async {
            if let Some(kind) = auth_backoff_kind(&self.backoff).await {
                return Err(DriverError::NotConfigured(kind.into()));
            }
            // Never race native credential refresh with an active session.
            let slot = self.spawn.clone().try_lock_owned().map_err(|_| {
                DriverError::Disconnected("agy session is active; quota refresh deferred".into())
            })?;
            // Started without a network, agy would turn to an interactive sign-in. Reported
            // like its own network failure: the last reading stays, the next poll retries.
            if let Some(endpoint) = &self.sign_in_endpoint
                && !super::network::reachable(endpoint, &agent_runtime::proxy_environment()).await
            {
                return Err(DriverError::CapabilityUnavailable(
                    "quota_network_error".into(),
                ));
            }
            let mut command = self.executable.command();
            command
                .args(["--print=/usage", "--output-format", "stream-json"])
                .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
            prepare_print_command(&mut command, !self.executable.target.is_local());
            let (bytes, status) = query(command, super::SpawnSlot { _guard: slot }).await?;
            let mut windows = None;
            let mut success = false;
            for line in bytes.split(|byte| *byte == b'\n') {
                let Ok(value) = serde_json::from_slice::<Value>(line) else {
                    continue;
                };
                if value["event"] == "result"
                    && value["result"]["status"] == "ERROR"
                    && value["result"]["error"]
                        .as_str()
                        .is_some_and(is_transport_error)
                {
                    return Err(DriverError::CapabilityUnavailable(
                        "quota_network_error".into(),
                    ));
                }
                if let Some(Classified::AuthFailure(kind, _)) =
                    classify(&String::from_utf8_lossy(line))
                {
                    record_auth_failure(&self.backoff, kind).await;
                    return Err(DriverError::NotConfigured(kind.into()));
                }
                if let Some(parsed) = parse_usage(&value) {
                    windows = Some(parsed);
                }
                if value["event"] == "result" && value["result"]["status"] == "SUCCESS" {
                    success = true;
                }
            }
            if !status.success() || !success {
                return Err(DriverError::Protocol(
                    "agy quota command did not succeed".into(),
                ));
            }
            let now = chrono::Utc::now().timestamp_millis();
            Ok(QuotaSnapshot {
                session_usage: None,
                windows: windows
                    .ok_or_else(|| DriverError::Protocol("agy quota payload unavailable".into()))?,
                collected_at_unix_ms: now,
                stale_after_unix_ms: now + 60_000,
                source: "native_pull".into(),
                confidence: "provider_reported".into(),
                parser_version: "agy-usage-v1".into(),
                ..QuotaSnapshot::default()
            })
        })
        .await;
        resolve_quota(
            &mut cache,
            result.unwrap_or_else(|_| {
                Err(DriverError::CapabilityUnavailable("quota_timeout".into()))
            }),
            force,
        )
    }
}

// The UI observer may time out or disappear. The owned worker keeps the
// original helper and its shared auth slot through positive OS retirement.
async fn query(
    command: TargetCommand,
    slot: super::SpawnSlot,
) -> Result<(Vec<u8>, std::process::ExitStatus), DriverError> {
    let (_observer, mut cancelled) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        let abandoned = || DriverError::Disconnected("agy quota caller left".into());
        if cancelled.try_recv() == Err(tokio::sync::oneshot::error::TryRecvError::Closed) {
            return Err(abandoned());
        }
        let mut child = command
            .spawn()
            .map_err(|_| DriverError::Disconnected("agy quota spawn failed".into()))?;
        let result = tokio::select! {
            biased;
            _ = &mut cancelled => Err(abandoned()),
            result = tokio::time::timeout(QUOTA_TIMEOUT, async {
                let stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| DriverError::Disconnected("agy quota stdout missing".into()))?;
                let mut bytes = Vec::new();
                stdout
                    .take((FRAME_LIMIT + 1) as u64)
                    .read_to_end(&mut bytes)
                    .await
                    .map_err(|_| DriverError::Disconnected("agy quota read failed".into()))?;
                if bytes.len() > FRAME_LIMIT {
                    return Err(DriverError::Protocol(
                        "agy quota output exceeds limit".into(),
                    ));
                }
                let status = child
                    .wait()
                    .await
                    .map_err(|_| DriverError::Disconnected("agy quota wait failed".into()))?;
                Ok((bytes, status))
            }) => result.map_err(|_| DriverError::CapabilityUnavailable("quota_timeout".into())),
        };
        let mut delay = 1;
        while child.terminate().await.is_err() {
            tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            delay = (delay * 2).min(30);
        }
        drop(slot);
        result?
    })
    .await
    .map_err(|_| DriverError::Disconnected("agy quota worker ended without a result".into()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use driver_api::SessionResumeCapability;
    use serde_json::json;

    #[cfg(unix)]
    #[tokio::test]
    async fn failed_silent_auth_never_opens_browser_and_quota_recovers() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("agy");
        std::fs::write(
            &executable,
            r#"#!/bin/sh
# As the real one looks it up, before anything here needs to run something.
command -v open >/dev/null 2>&1 || command -v xdg-open >/dev/null 2>&1
can_open=$?
PATH="$PATH:/usr/bin:/bin"
root=$(dirname "$0")
if [ ! -f "$root/recovered" ]; then
    if [ "$can_open" = 0 ]; then
        touch "$root/browser-opened"
    fi
    printf '%s\n' '{"event":"result","result":{"status":"ERROR","error":"authentication required: TLS handshake timeout"}}'
    exit 1
fi
printf '%s\n' '{"event":"command_result","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.75,"reset_time":"2026-11-04T14:22:00Z"}]}]}}}'
printf '%s\n' '{"event":"result","result":{"status":"SUCCESS"}}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let driver = crate::tests::test_driver(executable);
        let stale = QuotaSnapshot {
            collected_at_unix_ms: 1,
            stale_after_unix_ms: 2,
            source: "native_pull".into(),
            ..Default::default()
        };
        *driver.quota_cache.lock().await = Some(stale.clone());

        // A network failure retains the original reading and timestamp. A
        // manual refresh reports failure without opening native OAuth UI.
        assert_eq!(driver.read_quota(None).await.unwrap(), stale);
        let error = driver
            .read_quota_with_refresh(None, true)
            .await
            .unwrap_err();
        assert!(
            matches!(error, DriverError::CapabilityUnavailable(kind) if kind == "quota_network_error")
        );
        assert_eq!(*driver.quota_cache.lock().await, Some(stale));
        assert!(!root.path().join("browser-opened").exists());

        std::fs::write(root.path().join("recovered"), "").unwrap();
        let snapshot = driver.read_quota_with_refresh(None, true).await.unwrap();
        assert_eq!(snapshot.windows[0].used_percent, Some(25.0));
        assert!(snapshot.collected_at_unix_ms > 1);
        assert_eq!(driver.read_quota(None).await.unwrap(), snapshot);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancelled_quota_helper_retires_its_tree_and_releases_auth_promptly() {
        let (root, executable) = crate::metadata_tests::fixture();
        let lock = crate::SpawnLock::default();
        let slot = crate::SpawnSlot {
            _guard: lock.clone().lock_owned().await,
        };
        let mut command = TargetCommand::new(agent_runtime::local_target(), executable);
        command
            .arg("--print=/usage")
            .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
        let work = tokio::spawn(async move { query(command, slot).await });
        crate::metadata_tests::cancelled(root.path(), work, lock).await;
    }

    #[test]
    fn account_rejections_clear_cached_quota_even_on_manual_refresh() {
        for kind in [
            "authentication_failed",
            "subscription_required",
            "access_denied",
            "driver_not_configured",
        ] {
            for force in [false, true] {
                for stale_after in [1, i64::MAX] {
                    let mut cache = Some(QuotaSnapshot {
                        stale_after_unix_ms: stale_after,
                        ..Default::default()
                    });
                    let error = resolve_quota(
                        &mut cache,
                        Err(DriverError::NotConfigured(kind.into())),
                        force,
                    )
                    .unwrap_err();
                    assert_eq!(driver_api::failure::kind(&error), kind);
                    assert!(cache.is_none());
                    assert!(
                        resolve_quota(
                            &mut cache,
                            Err(DriverError::CapabilityUnavailable("quota_timeout".into())),
                            false
                        )
                        .is_err()
                    );
                }
            }
        }
    }

    #[test]
    fn transient_quota_errors_keep_cache_without_hiding_manual_refresh_errors() {
        let snapshot = QuotaSnapshot {
            stale_after_unix_ms: 1,
            ..Default::default()
        };
        let mut cache = Some(snapshot.clone());
        let error = || DriverError::CapabilityUnavailable("quota_network_error".into());
        assert_eq!(
            resolve_quota(&mut cache, Err(error()), false).unwrap(),
            snapshot
        );
        assert!(resolve_quota(&mut cache, Err(error()), true).is_err());
        assert_eq!(cache, Some(snapshot));
    }

    #[tokio::test]
    async fn active_session_returns_stale_cache_without_waiting_or_spawning() {
        let mut driver = AntigravityDriver::new(
            "antigravity",
            "ins_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "/nonexistent/agy",
            None,
            SessionResumeCapability::Supported,
        )
        .unwrap();
        driver.spawn = super::super::SpawnLock::default();
        let _active = super::super::acquire_spawn_slot(&driver.spawn).await;
        let stale = QuotaSnapshot {
            session_usage: None,
            stale_after_unix_ms: 1,
            source: "native_pull".into(),
            ..QuotaSnapshot::default()
        };
        *driver.quota_cache.lock().await = Some(stale.clone());
        let result = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            driver.read_quota(None),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result, stale);
        let fresh = QuotaSnapshot {
            session_usage: None,
            stale_after_unix_ms: i64::MAX,
            ..stale
        };
        *driver.quota_cache.lock().await = Some(fresh.clone());
        assert_eq!(driver.read_quota(None).await.unwrap(), fresh);
        // Manual refresh must bypass fresh cache but respect active-session guards.
        assert!(driver.read_quota_with_refresh(None, true).await.is_err());
        assert_eq!(*driver.quota_cache.lock().await, Some(fresh));
    }
    #[tokio::test]
    #[ignore = "requires installed authenticated agy; read-only, no model turn"]
    async fn real_readonly_quota() {
        let executable = std::env::var_os("AGY_QUOTA_EXECUTABLE").expect("AGY_QUOTA_EXECUTABLE");
        let driver = AntigravityDriver::new(
            "antigravity",
            "ins_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            std::path::PathBuf::from(executable),
            None,
            SessionResumeCapability::Supported,
        )
        .unwrap();
        let snapshot = driver.read_quota(None).await.unwrap();
        assert!(!snapshot.windows.is_empty());
        assert!(snapshot.windows.iter().all(|window| window.scope.is_some()));
        assert_eq!(driver.read_quota(None).await.unwrap(), snapshot);
    }
    #[test]
    fn weekly_exhaustion_is_scoped_and_does_not_round_up_near_zero() {
        let mut value = json!({"event":"command_result","command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.007_844_816_893_339_157,"reset_time":"2026-12-16T01:42:40Z"}]},
            {"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":0.972_306_370_735_168_5}]}
        ]}}});
        let before = parse_usage(&value).unwrap();
        assert!(
            before[0]
                .used_percent
                .is_some_and(|v| (99.0..100.0).contains(&v))
        );
        value["command"]["data"]["groups"][0]["buckets"][0]["remaining_fraction"] = json!(0);
        let after = parse_usage(&value).unwrap();
        assert_eq!(after[0].used_percent, Some(100.0));
        assert_eq!(after[0].scope.as_deref(), Some("Gemini Models"));
        assert_eq!(after[0].window_minutes, 10_080);
        assert_eq!(after[1], before[1]);
        assert!(after[1].used_percent.is_some_and(|v| v < 3.0));
    }

    #[test]
    fn parses_scoped_native_usage_and_rejects_invalid_fraction() {
        let mut value = json!({"event":"command_result","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.75,"reset_time":"2026-09-08T09:53:00Z"}]}]}}});
        let windows = parse_usage(&value).unwrap();
        assert_eq!(windows[0].used_percent, Some(25.0));
        assert_eq!(windows[0].scope.as_deref(), Some("Gemini Models"));
        value["command"]["data"]["groups"][0]["buckets"][0]["remaining_fraction"] = json!(2);
        assert!(parse_usage(&value).is_none());
        assert!(parse_usage(&json!({"event":"result"})).is_none());
    }
    #[test]
    fn untouched_buckets_without_a_reset_time_keep_the_reading() {
        // agy 1.5.x omits reset_time for a group nobody has used (100% remaining).
        let mut value = json!({"event":"command_result","command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.9,"reset_time":"2026-12-09T06:42:40Z"}]},
            {"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":1},{"id":"3p-5h","window":"5h","remaining_fraction":1}]}
        ]}}});
        let windows = parse_usage(&value).unwrap();
        assert_eq!(windows.len(), 3);
        let untouched = windows
            .iter()
            .find(|w| w.id == "Claude and GPT models:3p-5h")
            .unwrap();
        assert_eq!(untouched.used_percent, Some(0.0));
        assert_eq!(untouched.resets_at_unix, None);
        value["command"]["data"]["groups"][1]["buckets"][0]["reset_time"] = json!("not a time");
        assert!(parse_usage(&value).is_none());
    }
}
