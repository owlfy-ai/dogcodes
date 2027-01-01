//! Persist waits, never the result of a host probe. A restart must recheck the volume.
use super::{Change, Status, Workflow, invalid};
use crate::{Core, CoreError};
use agent_protocol::workflow::Recovery;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Resources {
    sample: tokio::sync::Mutex<Option<(Instant, u64)>>,
    #[cfg(feature = "live-probes")]
    low: std::sync::atomic::AtomicBool,
}

const MIB: u64 = 1024 * 1024;
const LIMIT: u8 = 2;

impl Core {
    #[cfg(feature = "live-probes")]
    pub fn simulate_low_disk(&self, low: bool) {
        self.workflow_resources
            .low
            .store(low, std::sync::atomic::Ordering::Relaxed);
    }

    async fn free_bytes(&self) -> Option<u64> {
        #[cfg(feature = "live-probes")]
        if self
            .workflow_resources
            .low
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Some(0);
        }
        let mut cache = self.workflow_resources.sample.lock().await;
        if let Some((at, bytes)) = *cache
            && at.elapsed() < Duration::from_secs(3)
        {
            return Some(bytes);
        }
        let root = self
            .draft_root
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let bytes = tokio::task::spawn_blocking(move || fs2::available_space(root))
            .await
            .ok()?
            .ok()?;
        *cache = Some((Instant::now(), bytes));
        Some(bytes)
    }

    // Some(false) drains terminal events only, Some(true) advances the event stream.
    pub(super) async fn environment_gate(&self, w: &Workflow) -> Result<Option<bool>, CoreError> {
        let now = chrono::Utc::now().timestamp_millis();
        if w.status != Status::Active
            || w.clock.as_ref().is_some_and(|s| s.next_at.is_some())
            || w.delivery.as_ref().is_some_and(|d| d.checking)
            || w.desk.as_ref().is_some_and(|d| now >= d.deadline)
        {
            return Ok(None);
        }
        let wait = w.recovery.as_ref().filter(|r| r.retry_at.is_some());
        if wait.is_some_and(|r| r.retry_at.is_some_and(|t| now < t)) {
            return Ok(Some(false));
        }
        let minimum = if w.plan.delivery.is_some() {
            2048 * MIB
        } else {
            256 * MIB
        };
        let low =
            w.plan.target_id.is_none() && self.free_bytes().await.is_some_and(|b| b < minimum);
        let change = match (wait, low) {
            (Some(_), true) => return Ok(Some(false)),
            (None, false) => return Ok(None),
            (Some(_), false) => Change::Recovered,
            (None, true) => Change::Deferred {
                reason: "low_disk".into(),
                check: false,
            },
        };
        self.record_workflow(&w.id, w.version, change, None).await?;
        Ok(Some(true))
    }
}

pub(super) fn defer(
    w: &mut Workflow,
    reason: String,
    check: bool,
    at: i64,
) -> Result<(), CoreError> {
    let count = w.recovery.as_ref().map_or(0, |r| r.count);
    let probe = reason == "low_disk";
    if !matches!(w.status, Status::Active | Status::Paused)
        || w.recovery.as_ref().is_some_and(|r| r.retry_at.is_some())
        || check != w.delivery.as_ref().is_some_and(|d| d.checking)
        || (probe && check)
        || (!probe && (!retryable(&reason) || count >= LIMIT))
    {
        return Err(invalid("invalid workflow wait"));
    }
    if check && let Some(d) = w.delivery.as_mut() {
        d.checking = false;
    }
    w.recovery = Some(Recovery {
        reason,
        count: count + u8::from(!probe),
        retry_at: Some(at.saturating_add(if probe { 3000 } else { 3000 << (count * 2) })),
    });
    Ok(())
}

fn retryable(reason: &str) -> bool {
    matches!(
        reason,
        "disk_full"
            | "dependency_network"
            | "worktree_setup_failed"
            | "git_timeout"
            | "git_unavailable"
            | "test_runner_unavailable"
    )
}

pub(super) fn delivery_change(w: &Workflow, step: super::delivery::Step) -> Change {
    if let super::delivery::Step::Blocked { reason } = &step
        && retryable(reason)
        && w.recovery.as_ref().is_none_or(|r| r.count < LIMIT)
    {
        return Change::Deferred {
            reason: reason.clone(),
            check: w.delivery.as_ref().is_some_and(|d| d.checking),
        };
    }
    Change::Delivery { step }
}

pub(super) fn workspace_io(error: std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => "disk_full",
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
            "workspace_permission_denied"
        }
        _ => "workspace_missing",
    }
}

pub(super) fn environment_error(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    let any = |tokens: &[&str]| tokens.iter().any(|s| lower.contains(s));
    if any(&[
        "no space left on device",
        "enospc",
        "os error 28)",
        "disk full",
        "not enough space on the disk",
        "设备上没有空间",
        "磁盘空间不足",
    ]) {
        Some("disk_full")
    } else if any(&[
        "permission denied",
        "operation not permitted",
        "access is denied",
        "os error 13)",
        "权限不够",
    ]) {
        Some("workspace_permission_denied")
    } else if any(&[
        "eai_again",
        "etimedout",
        "econnreset",
        "could not resolve host",
        "error sending request for url",
        "temporary failure in name resolution",
        "connection timed out",
        "connection reset by peer",
    ]) {
        Some("dependency_network")
    } else {
        None
    }
}

pub(super) fn transient_worker(reason: &str) -> bool {
    matches!(
        reason,
        "agent_connection_failed" | "driver_disconnected" | "driver_stream_ended" | "agent_timeout"
    )
}

// Only an explicit, versioned desktop action may reopen a cancelled stream.
// Keep historical attempts (including their bindings) for workspace recovery.
pub(super) fn continue_cancelled(w: &mut Workflow, at: i64) -> Result<(), CoreError> {
    use agent_protocol::workflow::Phase;
    if w.status != Status::Cancelled || w.occupied() != 0 {
        return Err(invalid("workflow is not cancelled"));
    }
    for node in &w.plan.nodes {
        if let Some(a) = w.current(&node.id) {
            match a.phase {
                Phase::Unknown { .. } => return Err(invalid("unresolved worker outcome")),
                Phase::Cancelled => {
                    w.continued_after.insert(node.id.clone(), a.number);
                }
                _ => {}
            }
        }
    }
    if let Some(d) = &mut w.delivery {
        d.checking = false;
    }
    if let Some(desk) = &mut w.desk {
        desk.deadline = desk
            .deadline
            .saturating_add(at.saturating_sub(w.updated_at).max(0));
    }
    w.cancelled_by_parent = false;
    w.status = Status::Active;
    Ok(())
}
