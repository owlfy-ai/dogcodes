//! Interactive resources belong to a paired link, not just a project. A known
//! PTY id, task id or an existing project grant alone never confers control.
use super::super::ServiceControl;
use super::{Grant, Shared, catalog::Project};
use crate::terminal_host::{LaunchIntent, ProjectLaunchRequest, TerminalInfo};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio::sync::watch;
type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Device {
    Browser,
    Phone,
}
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Terminal {
    List,
    Open {
        id: String,
        directory_index: usize,
        cols: u16,
        rows: u16,
    },
    Run(ProjectLaunchRequest),
    Read {
        id: String,
        after: u64,
    },
    Get {
        id: String,
    },
    Input {
        id: String,
        request: Value,
    },
    Resize {
        id: String,
        cols: u16,
        rows: u16,
    },
    Close {
        id: String,
        epoch: String,
    },
}
struct Owned {
    peer: String,
    link: String,
    project: Project,
    task: String,
    epoch: String,
    shell: bool,
}
struct Binding {
    route: Option<super::bridge::Route>,
    peer: String,
    link: String,
    project: Project,
    task: String,
    device: Device,
    lease: watch::Sender<()>,
}
#[derive(Default)]
pub(super) struct Access {
    pub local: Vec<super::bridge::Local>,
    terminals: BTreeMap<String, Owned>,
    // A device grant stays bound to this link and task for this runtime.
    devices: Vec<Binding>,
}
impl Access {
    pub(super) fn browser_route(
        &self,
        peer: &str,
        scope: &super::bridge::Scope,
    ) -> Option<(watch::Receiver<()>, &super::bridge::Route)> {
        let b = self.devices.iter().find(|b| {
            b.peer == peer
                && b.device == Device::Browser
                && b.link == scope.link
                && b.task == scope.task
                && b.project.id == scope.project
        })?;
        Some((b.lease.subscribe(), b.route.as_ref()?))
    }
    pub(super) fn add_port(&mut self, active: &std::sync::Arc<()>, port: u16) -> bool {
        self.devices
            .iter_mut()
            .filter_map(|b| b.route.as_mut())
            .find(|r| std::sync::Arc::ptr_eq(&r.active, active))
            .is_some_and(|route| route.ports.len() < 4 && route.ports.insert(port))
    }
    pub(super) fn borrow_device(
        &mut self,
        peer: &str,
        scope: &super::bridge::Scope,
        project: Project,
        route: super::bridge::Route,
    ) -> watch::Receiver<()> {
        self.devices.retain(|b| {
            !(b.link == scope.link && b.task == scope.task && b.device == scope.device)
        });
        let (lease, rx) = watch::channel(());
        self.devices.push(Binding {
            peer: peer.into(),
            link: scope.link.clone(),
            task: scope.task.clone(),
            device: scope.device,
            project,
            lease,
            route: Some(route),
        });
        rx
    }
    pub(super) fn drop_route(&mut self, active: &std::sync::Arc<()>) {
        self.devices.retain(|b| {
            !b.route
                .as_ref()
                .is_some_and(|r| std::sync::Arc::ptr_eq(active, &r.active))
        });
    }

    pub(super) fn lease(
        &self,
        link: &str,
        project: &Project,
        task: &str,
        device: Device,
    ) -> Option<watch::Receiver<()>> {
        self.devices
            .iter()
            .find(|b| {
                b.route.is_none()
                    && b.link == link
                    && b.project == *project
                    && b.task == task
                    && b.device == device
            })
            .map(|b| b.lease.subscribe())
    }

    // Only turn admission can acquire a provider's MCP capability.
    pub(super) fn tools(
        &self,
        link: &str,
        project: &Project,
        task: &str,
    ) -> agent_core::LanDevices {
        agent_core::LanDevices {
            providers: self
                .devices
                .iter()
                .filter(|b| b.link == link && b.project == *project && b.task == task)
                .filter_map(|b| {
                    b.route
                        .as_ref()
                        .map(|r| (r.descriptor.clone(), r.turns.subscribe()))
                })
                .collect(),
            browser: self.lease(link, project, task, Device::Browser),
            phone: self.lease(link, project, task, Device::Phone),
        }
    }
    pub(super) fn release(&mut self, peer: &str) {
        self.devices.retain(|b| b.peer != peer);
    }
    pub(super) fn sharing(&self, peer: &str) -> bool {
        self.devices.iter().any(|b| b.peer == peer)
    }

    pub(super) fn revoke(&mut self, peer: &str, project: Option<&str>) -> Vec<(String, String)> {
        let matches = |key: &str, id: &str| key == peer && project.is_none_or(|p| p == id);
        self.devices
            .retain(|binding| !matches(&binding.peer, &binding.project.id));
        let mut close = vec![];
        self.terminals.retain(|id, r| {
            if matches(&r.peer, &r.project.id) {
                close.push((id.clone(), r.epoch.clone()));
                false
            } else {
                true
            }
        });
        close
    }
}

impl Shared {
    pub(super) async fn allow_device(
        &self,
        peer: &str,
        g: &Grant,
        project: &Project,
        task: &str,
        device: Device,
    ) -> Result<Value> {
        let mut state = self.state.lock().await;
        if state.config.grants.get(peer) != Some(g) {
            return Err("Denied".into());
        }
        if state.access.devices.iter().any(|b| {
            b.route.is_none()
                && b.link == g.id
                && b.task == task
                && b.project == *project
                && b.device == device
        }) {
            return Ok(json!(true));
        }
        state.access.devices.retain(|b| {
            !(b.route.is_some() && b.link == g.id && b.task == task && b.device == device)
        });
        if state.access.devices.iter().any(|b| {
            b.route.is_none() && b.device == device && (device == Device::Phone || b.task == task)
        }) {
            return Err("Busy".into());
        }
        let (lease, _) = watch::channel(());
        state.access.devices.push(Binding {
            route: None,
            peer: peer.into(),
            link: g.id.clone(),
            project: project.clone(),
            task: task.into(),
            device,
            lease,
        });
        Ok(json!(true))
    }

    pub(super) async fn terminal(
        &self,
        c: &ServiceControl,
        peer: &str,
        g: &Grant,
        project: &Project,
        task: &str,
        command: Terminal,
    ) -> Result<Value> {
        let host = &c.terminals;
        let owns = |r: &Owned| {
            r.peer == peer && r.link == g.id && r.project == *project && (r.shell || r.task == task)
        };
        let denied = || "Denied".to_string();
        let (id, launch) = match &command {
            Terminal::List => {
                let state = self.state.lock().await;
                return Ok(json!(
                    host.list(&project.id)?
                        .into_iter()
                        .filter(|i| state
                            .access
                            .terminals
                            .get(&i.id)
                            .is_some_and(|r| owns(r) && r.epoch == i.epoch))
                        .collect::<Vec<_>>()
                ));
            }
            Terminal::Open { id, .. } => (id, true),
            Terminal::Run(req) if req.task_id == task => (&req.operation_id, true),
            Terminal::Run(_) => return Err(denied()),
            Terminal::Get { id }
            | Terminal::Read { id, .. }
            | Terminal::Input { id, .. }
            | Terminal::Resize { id, .. }
            | Terminal::Close { id, .. } => (id, false),
        };
        let id = id.clone();
        uuid::Uuid::parse_str(&id).map_err(|_| denied())?;
        let existing = {
            let s = self.state.lock().await;
            s.access
                .terminals
                .get(&id)
                .filter(|r| owns(r))
                .map(|r| r.epoch.clone())
        };
        if let Some(epoch) = existing {
            let info = host.get(&id)?;
            if info.epoch != epoch {
                return Err(denied());
            }
            return match command {
                Terminal::Get { .. } => Ok(json!(info)),
                Terminal::Read { after, .. } => Ok(json!(host.read(&id, after).await?)),
                Terminal::Input { request, .. } if request["terminalId"] == id => {
                    host.input_operation(&format!("lan:{}", g.id), request)
                        .await
                }
                Terminal::Resize { cols, rows, .. } => {
                    host.resize(&id, cols, rows).await?;
                    Ok(Value::Null)
                }
                Terminal::Close {
                    epoch: expected, ..
                } if expected == epoch => {
                    let result = host.close(&id, &epoch).await?;
                    self.state.lock().await.access.terminals.remove(&id);
                    Ok(json!(result))
                }
                _ => Err(denied()),
            };
        }
        if !launch || host.get(&id).is_ok() {
            return Err(denied());
        }
        let shell = matches!(command, Terminal::Open { .. });
        if let Terminal::Run(req) = &command {
            let catalog = crate::project_runs::dispatch(
                &self.core,
                &c.project_runs,
                host,
                "project_runs",
                json!(task),
            )
            .await?;
            catalog["directories"][req.directory_index]["commands"]
                .as_array()
                .and_then(|v| v.iter().find(|v| v["id"] == req.command_id))
                .ok_or_else(denied)?;
            if catalog["generation"] != req.generation {
                return Err(denied());
            }
        }
        let _gate = self.project_gate.read().await;
        let snapshot = self.core.bootstrap().await.map_err(|_| denied())?;
        let mut s = self.state.lock().await;
        let current = s
            .config
            .grants
            .get(peer)
            .filter(|v| v.id == g.id && v.can_operate(project))
            .ok_or_else(denied)?;
        super::chat::checked_task(&snapshot, current, &project.id, task).map_err(|_| denied())?;
        let p = snapshot
            .projects
            .iter()
            .find(|p| p.project_id.as_str() == project.id && p.stream_version == project.version)
            .ok_or_else(denied)?;
        if host.get(&id).is_ok() {
            return Err(denied());
        }
        let info: TerminalInfo = match command {
            Terminal::Open {
                directory_index,
                cols,
                rows,
                ..
            } => {
                let root = std::iter::once(&p.path)
                    .chain(&p.additional_directories)
                    .nth(directory_index)
                    .ok_or_else(denied)?;
                let intent = LaunchIntent {
                    project_launch: None,
                    operation_id: id.clone(),
                    project_id: project.id.clone(),
                    directory_index,
                    task_id: None,
                    command_id: None,
                    label: format!("LAN · {}", g.name),
                    cwd: root.into(),
                    command: None,
                    cols,
                    rows,
                };
                match &p.target_id {
                    Some(target) => host.start_on(intent, c.targets.target(target)?).await?,
                    None => host.start(intent).await?,
                }
            }
            Terminal::Run(req) => serde_json::from_value(
                crate::project_runs::dispatch(
                    &self.core,
                    &c.project_runs,
                    host,
                    "project_run_open",
                    json!(req),
                )
                .await?,
            )
            .map_err(|_| denied())?,
            _ => return Err(denied()),
        };
        s.access.terminals.insert(
            id,
            Owned {
                peer: peer.into(),
                link: g.id.clone(),
                project: project.clone(),
                task: task.into(),
                epoch: info.epoch.clone(),
                shell,
            },
        );
        Ok(json!(info))
    }
}
