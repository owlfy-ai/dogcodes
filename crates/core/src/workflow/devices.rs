//! The frozen node, never the prompt or the current chat selection, grants device use.
use crate::{Core, CoreError};
use agent_domain::{ExecutorRef, TaskId, WorkflowId};
use agent_protocol::workflow::Device;
use std::{collections::BTreeSet, sync::Arc};
use tokio::sync::{Mutex, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

pub(crate) type Grants = BTreeSet<Device>;

// An agent chooses a simulator only after device_list, so serialize Phone Use
// until a run has finished and detached. Browser sessions are task-local.
pub(crate) struct Pool {
    desktop: Arc<Mutex<()>>,
    phone: Arc<Mutex<()>>,
    pages: Arc<Semaphore>,
}
impl Default for Pool {
    fn default() -> Self {
        Self {
            desktop: Arc::default(),
            phone: Arc::default(),
            pages: Arc::new(Semaphore::new(crate::browser_use::MAX_PAGES)),
        }
    }
}

#[derive(Default)]
pub(crate) struct Reservation {
    pub grants: Grants,
    _desktop: Option<OwnedMutexGuard<()>>,
    _phone: Option<OwnedMutexGuard<()>>,
    _page: Option<OwnedSemaphorePermit>,
}

impl Pool {
    pub(super) async fn reserve(&self, grants: Grants) -> Reservation {
        // Always acquire in the same order, including combined desktop/web tests.
        let desktop = if grants.contains(&Device::Computer) {
            Some(self.desktop.clone().lock_owned().await)
        } else {
            None
        };
        let phone = if grants.contains(&Device::Phone) {
            Some(self.phone.clone().lock_owned().await)
        } else {
            None
        };
        let page = if grants.contains(&Device::Browser) {
            Some(
                self.pages
                    .clone()
                    .acquire_owned()
                    .await
                    .expect("pool never closes"),
            )
        } else {
            None
        };
        Reservation {
            grants,
            _desktop: desktop,
            _phone: phone,
            _page: page,
        }
    }
}

impl Core {
    pub(super) async fn workflow_device_support(&self, executor: &ExecutorRef) -> Grants {
        let mut devices = Grants::new();
        let driver = self.drivers.read().await.get(executor).cloned();
        if let Some(driver) = driver {
            if driver.supports_browser_mcp()
                && self.browser_use.configured(driver.runs_on_this_machine())
            {
                devices.insert(Device::Browser);
            }
            if driver.supports_phone_mcp() && self.history_query_program.is_some() {
                devices.insert(Device::Phone);
            }
            if driver.supports_computer_mcp()
                && driver.runs_on_this_machine()
                && self.computer_use.configured()
                && self
                    .repository
                    .computer_use_enabled()
                    .await
                    .unwrap_or(false)
            {
                devices.insert(Device::Computer);
            }
        }
        devices
    }

    pub(crate) async fn reserve_workflow_devices(
        &self,
        id: &WorkflowId,
        task: &TaskId,
    ) -> Result<Reservation, CoreError> {
        let w = self.workflow(id).await?;
        let node = w
            .plan
            .nodes
            .iter()
            .find(|n| {
                w.current(&n.id)
                    .is_some_and(|a| &a.task_id == task && a.phase.active())
            })
            .ok_or_else(|| super::invalid("inactive workflow task"))?;
        if !node.devices.is_empty() && w.actor != agent_protocol::ActorRef::LocalUser {
            return Err(super::invalid("unconfirmed device access"));
        }
        Ok(self.workflow_devices.reserve(node.devices.clone()).await)
    }

    pub(crate) async fn release_workflow_devices(&self, task: &TaskId, reservation: Reservation) {
        if reservation.grants.contains(&Device::Computer) {
            self.forget_deleted_computer_use(task).await;
        }
        if reservation.grants.contains(&Device::Phone) {
            self.revoke_phone_use(task).await;
            self.remove_phone_use(task).await;
        }
        if reservation.grants.contains(&Device::Browser) {
            self.browser_use.remove(task).await;
        }
    }
}

// Only an explicitly confirmed node may reuse its grant for a native approval.
// Never match by display title alone or by text in tool arguments.
pub(crate) fn approval<'a>(
    provider: &str,
    grants: &Grants,
    servers: &[driver_api::AppMcp],
    event: &'a driver_api::DriverEvent,
) -> Option<&'a str> {
    let driver_api::DriverEvent::ApprovalRequested {
        tool_name,
        command_summary,
        options,
        ..
    } = event
    else {
        return None;
    };
    for server in servers {
        let published: Vec<_> = match server.name.as_str() {
            crate::browser_use::MCP_NAME if grants.contains(&Device::Browser) => {
                crate::browser_use::TOOL_NAMES
                    .iter()
                    .map(String::as_str)
                    .collect()
            }
            crate::phone_use::MCP_NAME if grants.contains(&Device::Phone) => {
                crate::phone_use::TOOL_NAMES
                    .iter()
                    .map(String::as_str)
                    .collect()
            }
            _ if server.is_computer() && grants.contains(&Device::Computer) => {
                crate::computer_use::TOOLS.to_vec()
            }
            _ => continue,
        };
        if matches_device_tool(
            provider,
            &server.name,
            &published,
            tool_name,
            command_summary,
        ) {
            return options
                .iter()
                .find(|o| o.semantic_role == driver_api::ApprovalSemanticRole::ApproveOnce)
                .map(|o| o.option_id.as_str());
        }
    }
    None
}

/// Match a native permission request to the current server and its published tools.
/// `summary` is the original driver payload before formatting for display.
#[must_use]
pub fn matches_device_tool(
    provider: &str,
    server: &str,
    published: &[&str],
    title: &str,
    summary: &str,
) -> bool {
    if server.is_empty() {
        return false;
    }
    if crate::history_bridge::is_app_tool(server, published, title, summary) {
        return true;
    }
    let Ok(input) = serde_json::from_str::<serde_json::Value>(summary) else {
        return false;
    };
    let Some(args) = input.as_object() else {
        return false;
    };
    match provider {
        "antigravity" => title.strip_prefix("MCP Tool ").is_some_and(|name| {
            published.contains(&name)
                && args.len() == 3
                && input["ServerName"] == server
                && input["ToolName"] == name
                && input["Arguments"].is_object()
        }),
        "qoder" | "qoder-cn" => {
            args.len() == 2
                && input["arguments"].is_object()
                && published.iter().any(|name| {
                    title == format!("Allow MCP tool {server}/{name}?")
                        && input["toolName"] == format!("mcp__{server}__{name}")
                })
        }
        // Kiro sometimes sends only a qualified name and empty arguments. Limit
        // this fallback to the three no-argument, read-only status probes.
        "kiro" => {
            args.is_empty()
                && published.iter().any(|name| {
                    matches!(*name, "device_list" | "list_apps" | "browser_status")
                        && title == format!("@{server}/{name}")
                })
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_approval_checks_server_tool_and_grant() {
        use driver_api::{ApprovalOption, ApprovalSemanticRole, DriverEvent};
        let servers = [driver_api::AppMcp {
            name: "dogcodes_phone".into(),
            command: String::new(),
            args: vec![],
            directory: String::new(),
        }];
        let event = |server: &str, tool: &str| DriverEvent::ApprovalRequested {
            native_request_id: "native".into(),
            tool_name: format!("MCP Tool {tool}"),
            command_summary:
                serde_json::json!({"ServerName":server,"ToolName":tool,"Arguments":{}}).to_string(),
            options: vec![ApprovalOption {
                option_id: "once".into(),
                label: "allow".into(),
                semantic_role: ApprovalSemanticRole::ApproveOnce,
            }],
        };
        let grants = [Device::Phone].into();
        let good = event("dogcodes_phone", "device_list");
        assert!(approval("other", &grants, &servers, &good).is_none());
        assert_eq!(
            approval("antigravity", &grants, &servers, &good),
            Some("once")
        );
        assert!(approval("antigravity", &[Device::Browser].into(), &servers, &good).is_none());
        assert!(approval("antigravity", &grants, &[], &good).is_none());
        assert!(
            approval(
                "antigravity",
                &grants,
                &servers,
                &event("external", "device_list")
            )
            .is_none()
        );
        assert!(
            approval(
                "antigravity",
                &grants,
                &servers,
                &event("dogcodes_phone", "shell")
            )
            .is_none()
        );
    }

    #[test]
    fn native_mcp_frames_require_exact_identity_and_scope() {
        let matches = |provider: &str, title: &str, data: &str| {
            matches_device_tool(
                provider,
                "dogcodes_phone",
                &["device_list", "device_action"],
                title,
                data,
            )
        };
        let title = "Allow MCP tool dogcodes_phone/device_list?";
        let summary = r#"{"arguments":{},"toolName":"mcp__dogcodes_phone__device_list"}"#;
        assert!(matches("qoder-cn", title, summary));
        assert!(!matches(
            "qoder-cn",
            title,
            &summary.replace("phone", "browser")
        ));
        assert!(!matches("qoder-cn", "shell", summary));
        assert!(matches("kiro", "@dogcodes_phone/device_list", "{}"));
        assert!(!matches("kiro", "@dogcodes_phone/device_action", "{}"));
        assert!(!matches(
            "kiro",
            "@dogcodes_phone/device_list",
            r#"{"command":"test"}"#
        ));
        assert!(!matches("other", "@dogcodes_phone/device_list", "{}"));
        assert!(!matches(
            "antigravity",
            "MCP Tool device_list",
            r#"{"command":"test","ServerName":"dogcodes_phone","ToolName":"device_list","Arguments":{}}"#
        ));
    }

    #[tokio::test]
    async fn exclusive_devices_wait_without_blocking_independent_pages() {
        let pool = Pool::default();
        let both = pool.reserve([Device::Computer, Device::Phone].into()).await;
        let desktop = pool.reserve([Device::Computer].into());
        let phone = pool.reserve([Device::Phone].into());
        tokio::pin!(desktop, phone);
        assert!(futures::poll!(&mut desktop).is_pending());
        assert!(futures::poll!(&mut phone).is_pending());
        let _a = pool.reserve([Device::Browser].into()).await;
        let _b = pool.reserve([Device::Browser].into()).await;
        drop(both);
        assert!(futures::poll!(desktop).is_ready());
        assert!(futures::poll!(phone).is_ready());
    }
}
