//! Sequential turns may reuse the chat's native planning handle. Concurrent
//! requests isolate their sessions. Idle endpoints never serve or queue RPCs.
use super::{bot::fingerprint, runtime::OrchestratorRuntime, tools::Turn};
use crate::auxiliary_session::Session;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, sync::oneshot};

type Return = oneshot::Sender<Resident>;
#[derive(Default, Clone)]
pub(super) struct Slot(Arc<Mutex<Option<oneshot::Sender<Return>>>>);

pub(super) struct Resident {
    pub session: Option<Session>,
    pub listener: TcpListener,
    pub server: driver_api::AppMcp,
    pub _directory: tempfile::TempDir,
    pub owner: Arc<dyn driver_api::AgentDriver>,
    pub binding: String,
    pub reports: std::collections::BTreeSet<String>,
}

pub(super) fn binding(turn: &Turn<'_>, runtime: &OrchestratorRuntime, system: &str) -> String {
    let projects = turn
        .projects
        .iter()
        .map(|p| {
            json!([
                (!p.temporary).then_some(&p.id),
                p.version,
                p.key,
                p.root,
                p.target,
                p.supplied
            ])
        })
        .collect::<Vec<_>>();
    let agents = turn
        .agents
        .iter()
        .map(|a| (&a.key, &a.executor, &a.projects))
        .collect::<Vec<_>>();
    fingerprint(&json!([
        agents,
        system,
        runtime.executor,
        runtime.model,
        runtime.thinking,
        runtime.project_session,
        projects,
        turn.scope,
        turn.returns,
        turn.selected.map(|w| &w.id),
        turn.prompt["autonomy"],
        turn.prompt["referenceNotes"]
    ]))
}

impl Slot {
    pub fn clear(&self) {
        self.0.lock().expect("Bot session").take();
    }

    pub async fn take(&self, binding: &str, runtime: &OrchestratorRuntime) -> Option<Resident> {
        let checkout = self.0.lock().expect("Bot session").take()?;
        let (tx, rx) = oneshot::channel();
        checkout.send(tx).ok()?;
        let idle = rx.await.ok()?;
        (idle.binding == binding && Arc::ptr_eq(&idle.owner, &runtime.driver)).then_some(idle)
    }

    pub fn park(&self, idle: Resident) {
        let (tx, mut rx) = oneshot::channel::<Return>();
        *self.0.lock().expect("Bot session") = Some(tx);
        tokio::spawn(async move {
            let expiry = tokio::time::sleep(Duration::from_mins(5));
            tokio::pin!(expiry);
            loop {
                tokio::select! {
                    biased;
                    () = &mut expiry => break,
                    stale = idle.listener.accept() => if stale.is_err() {break},
                    next = &mut rx => {
                        if let Ok(next) = next {let _ = next.send(idle);}
                        break;
                    }
                }
            }
        });
    }
}

// A coordinator session is keyed by workflow, never by the visible chat.
// Only a committed decision may become context for the next wake.
#[derive(Default)]
pub(crate) struct WorkflowSessions(
    Mutex<std::collections::HashMap<agent_domain::WorkflowId, Slot>>,
);
impl WorkflowSessions {
    pub(super) fn slot(&self, id: &agent_domain::WorkflowId) -> Slot {
        self.0
            .lock()
            .expect("workflow sessions")
            .entry(id.clone())
            .or_default()
            .clone()
    }
    pub(super) fn retain_active(&self, workflows: &[agent_protocol::workflow::Workflow]) {
        self.0.lock().expect("workflow sessions").retain(|id, _| {
            workflows
                .iter()
                .any(|w| &w.id == id && w.status == agent_protocol::workflow::Status::Active)
        });
    }
}

pub(super) fn lead_binding(
    w: &agent_protocol::workflow::Workflow,
    runtime: &OrchestratorRuntime,
    system: &str,
    docs: &str,
    notes: &serde_json::Value,
) -> String {
    fingerprint(&json!([
        w.id,
        w.plan.bot_id,
        w.plan.project_id,
        w.plan.project_version,
        w.plan.supervision,
        runtime.executor,
        runtime.model,
        runtime.thinking,
        system,
        docs,
        notes
    ]))
}
