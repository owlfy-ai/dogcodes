//! A temporary device on the viewing computer. No project or chat is
//! imported, and neither the endpoint's credentials nor a local path leave it.
use super::{Core, ExecutorRef, ProjectId, ProviderId, TaskId, TaskWorkspace};
use driver_api::AppMcp;
use serde_json::Value;

pub struct DeviceProvider {
    task: TaskId,
    project: ProjectId,
    browser: bool,
    pub descriptor: AppMcp,
    _lease: Box<dyn Send + Sync>,
}

fn workspace() -> TaskWorkspace {
    TaskWorkspace {
        target_id: None,
        path: String::new(),
        additional_directories: Vec::new(),
    }
}

impl Core {
    pub async fn device_provider(&self, browser: bool) -> Result<DeviceProvider, String> {
        let task = TaskId::new();
        let project = ProjectId::new();
        let executor = ExecutorRef {
            provider_id: ProviderId::parse("dogcodes").map_err(|e| e.to_string())?,
            installation_id: None,
            account_id: None,
        };
        let (descriptor, lease): (_, Box<dyn Send + Sync>) = if browser {
            let lease = self
                .browser_lease(&task, &executor, &workspace(), &project)
                .await?
                .ok_or("Browser unavailable")?;
            (lease.descriptor.clone(), Box::new(lease))
        } else {
            let Some(lease) = self.phone_lease(&task, &executor, &workspace()).await else {
                self.remove_phone_use(&task).await;
                return Err("Phone unavailable".into());
            };
            (lease.descriptor.clone(), Box::new(lease))
        };
        Ok(DeviceProvider {
            task,
            project,
            browser,
            descriptor,
            _lease: lease,
        })
    }

    pub async fn device_action(
        &self,
        device: &DeviceProvider,
        mut call: Value,
    ) -> Result<Value, String> {
        if device.browser {
            if matches!(
                call["type"].as_str(),
                Some("profile" | "profiles" | "import_cookies" | "dependencies")
            ) {
                return Err("Named profiles are unavailable".into());
            }
            call["paired"] = Value::Bool(true);
            self.browser_use_in(&device.task, call, Some(&device.project))
                .await
        } else {
            if !call["target"].is_null() {
                return Err("Local devices only".into());
            }
            self.phone_use_in(&device.task, call, Some(workspace()))
                .await
        }
    }

    pub async fn close_provider(&self, device: &DeviceProvider) {
        if device.browser {
            self.browser_use.revoke(&device.task).await;
            self.browser_use.remove(&device.task).await;
        } else {
            self.revoke_phone_use(&device.task).await;
            self.remove_phone_use(&device.task).await;
        }
    }
}
