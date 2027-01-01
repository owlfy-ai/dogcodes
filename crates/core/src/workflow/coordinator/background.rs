//! Durable prerequisites. Each project has its own authorization, task graph,
//! workspaces, checks and adoption. No credentials or raw transcripts travel.
use super::{Event, Result, github, invalid};
use crate::{
    Core,
    workflow::{Change, bot::clip},
};
use agent_domain::WorkflowId;
use agent_protocol::{
    ActorRef,
    workflow::{Desk, Imported, Plan, Status, Supervision, Workflow},
};
use std::sync::Arc;

fn blocked(reason: &str) -> Event {
    Event::Escalate {
        reason: reason.into(),
    }
}

impl Core {
    pub(in crate::workflow) async fn authorize_group(
        &self,
        id: &WorkflowId,
        plan: &Plan,
    ) -> Result<()> {
        let Some(s) = &plan.supervision else {
            return Ok(());
        };
        if let Some(pr) = &s.watch_pr {
            github::check_origin(&self.delivery_project(plan).await?, pr).await?;
        }
        if let Some(parent) = &s.parent {
            let w = self.workflow(parent).await?;
            if w.status != Status::Active
                || !w.plan.supervision.is_some_and(|root| {
                    root.companions
                        .iter()
                        .any(|c| c.id == *id && &c.plan == plan)
                })
            {
                return Err(invalid("unapproved companion"));
            }
        }
        for c in &s.companions {
            if c.plan.bot_id != plan.bot_id
                || c.plan.full_access != plan.full_access
                || &c.id == id
                || c.plan.supervision.as_ref().and_then(|p| p.parent.as_ref()) != Some(id)
                || self.repository.workflow(&c.id).await?.is_some()
            {
                return Err(invalid("invalid companion identity"));
            }
            self.authorize_delivery(&c.plan, &ActorRef::LocalUser)
                .await?;
            for n in &c.plan.nodes {
                self.require_available_executor(&n.executor).await?;
                self.require_executor_on_project_target(&c.plan.project_id, &n.executor)
                    .await?;
                self.validate_node_settings(n, None, plan.full_access)
                    .await?;
            }
        }
        Ok(())
    }

    // Also runs on recovery. A paused parent holds even children that were
    // already running, without losing a child's independent pause.
    pub(in crate::workflow) async fn parent_hold(&self, w: &Workflow) -> Result<Option<bool>> {
        let Some(parent) = w.plan.supervision.as_ref().and_then(|s| s.parent.as_ref()) else {
            return Ok(None);
        };
        if w.status == Status::Cancelling {
            return Ok(None);
        }
        let root = self.workflow(parent).await?;
        match root.status {
            Status::Cancelled | Status::Cancelling => {
                self.record_workflow(&w.id, w.version, Change::ParentCancelled, None)
                    .await?;
                Ok(Some(true))
            }
            Status::Paused => Ok(Some(false)),
            _ => Ok(None),
        }
    }

    pub(super) async fn background(
        self: &Arc<Self>,
        w: &Workflow,
        s: &Supervision,
        desk: &Desk,
        now: i64,
    ) -> Result<Option<bool>> {
        if now < desk.start_at {
            return Ok(Some(false));
        }
        if let Some(pr) = &s.watch_pr
            && (w.delivery.is_some()
                || now >= desk.poll_at
                || desk.failures > 0
                || !desk
                    .observation
                    .as_ref()
                    .is_some_and(|o| github::matches(pr, o)))
        {
            if now >= desk.poll_at && self.coordinating.lock().await.insert(w.id.clone()) {
                let core = self.clone();
                let snapshot = w.clone();
                let pr = pr.clone();
                tokio::spawn(async move {
                    let id = &snapshot.id;
                    let event = if let Ok(path) = core.delivery_project(&snapshot.plan).await
                        && github::check_origin(&path, &pr).await.is_ok()
                        && let Some(policy) = &snapshot.plan.delivery
                    {
                        let mut observation = github::fetch(&pr, &policy.base).await;
                        if let Some(o) = &mut observation {
                            o.details = core.redactor.redact(&o.details).text;
                        }
                        if observation.is_none()
                            && snapshot.desk.as_ref().is_some_and(|d| d.failures >= 2)
                        {
                            blocked("github_unavailable")
                        } else {
                            Event::Observed { observation }
                        }
                    } else {
                        blocked("project_changed")
                    };
                    let _ = core.record_coordination(&snapshot, event).await;
                    core.coordinating.lock().await.remove(id);
                });
            }
            return Ok(Some(false));
        }
        let mut waiting = false;
        for c in &s.companions {
            if desk.imports.iter().any(|i| i.id == c.id) {
                continue;
            }
            let Some(child) = self.repository.workflow(&c.id).await? else {
                let _order = self.workflow_launch.lock().await;
                if self.workflow(&w.id).await?.version != w.version {
                    return Ok(Some(false));
                }
                if self
                    .start_confirmed(&c.id, w.actor.clone(), c.plan.clone())
                    .await
                    .is_err()
                {
                    self.record_coordination(w, blocked("companion_unavailable"))
                        .await?;
                }
                return Ok(Some(true));
            };
            if child
                .plan
                .supervision
                .as_ref()
                .and_then(|s| s.parent.as_ref())
                != Some(&w.id)
                || child.plan.project_id != c.plan.project_id
                || (child.status == Status::Cancelled && !child.cancelled_by_parent)
            {
                self.record_coordination(w, blocked("companion_cancelled"))
                    .await?;
                return Ok(Some(true));
            }
            // A continued parent may release only its own propagated stop.
            // An independent child cancellation always requires a separate user action.
            if child.status == Status::Cancelled {
                if self.workflow(&w.id).await?.version != w.version {
                    return Ok(Some(false));
                }
                if self
                    .control_workflow(
                        &child.id,
                        child.version,
                        agent_protocol::workflow::Control::Continue,
                    )
                    .await
                    .is_err()
                {
                    self.record_coordination(w, blocked("companion_unavailable"))
                        .await?;
                }
                return Ok(Some(true));
            }
            if child.status != Status::Completed {
                waiting = true;
                continue;
            }
            let d = child
                .delivery
                .as_ref()
                .filter(|d| d.ready)
                .ok_or_else(|| invalid("missing project evidence"))?;
            let accepted = child
                .desk
                .as_ref()
                .filter(|desk| desk.approved.as_ref() == Some(&d.head))
                .and_then(|desk| desk.history.last())
                .ok_or_else(|| invalid("missing approval"))?;
            let summary = accepted
                .decision
                .evidence
                .iter()
                .map(|p| format!("{} — {}", p.label, p.evidence))
                .collect::<Vec<_>>()
                .join("\n");
            let result = Imported {
                id: c.id.clone(),
                head: d.head.clone(),
                summary: clip(&self.redactor.redact(&summary).text, 1800),
            };
            self.record_coordination(w, Event::Import { result })
                .await?;
            return Ok(Some(true));
        }
        Ok(waiting.then_some(false))
    }
}
