//! Edges point exclusively at already persisted workflows, so adding a new
//! workflow cannot close a cycle. Accepted artifacts remain immutable on replay.
use super::invalid;
use crate::{Core, CoreError};
use agent_domain::WorkflowId;
use agent_protocol::{
    ActorRef,
    workflow::{Input, Phase, Plan, Status, Subscription, Workflow},
};

fn matches_source(s: &Subscription, plan: &Plan, source: &Workflow) -> bool {
    source.plan.bot_id == plan.bot_id
        && source.actor == ActorRef::LocalUser
        && source.plan.target_id.is_none()
        && source.plan.project_id == s.project
        && source.plan.revision == s.revision
        && source.plan.deliverable == s.node
        && source.plan.schedule.is_none()
}
impl Core {
    pub(super) async fn validate_sources(
        &self,
        id: &WorkflowId,
        actor: &ActorRef,
        plan: &Plan,
    ) -> Result<(), CoreError> {
        if plan.upstream.is_empty() {
            return Ok(());
        }
        if actor != &ActorRef::LocalUser
            || plan.target_id.is_some()
            || plan.schedule.is_some()
            || plan
                .supervision
                .as_ref()
                .is_some_and(|s| !s.companions.is_empty() || s.parent.is_some())
        {
            return Err(invalid("invalid subscription scope"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for s in &plan.upstream {
            if &s.source == id
                || !seen.insert(s.source.clone())
                || s.condition.trim().is_empty()
                || s.condition.len() > 2048
                || !matches_source(s, plan, &self.workflow(&s.source).await?)
            {
                return Err(invalid("invalid upstream version or scope"));
            }
        }
        Ok(())
    }
    pub(super) async fn collect_inputs(
        &self,
        w: &Workflow,
    ) -> Result<Option<Vec<Input>>, CoreError> {
        let projects = self.repository.bootstrap().await?.projects;
        let mut inputs = vec![];
        for s in &w.plan.upstream {
            let src = self.workflow(&s.source).await?;
            if !matches_source(s, &w.plan, &src)
                || src.status != Status::Completed
                || src.plan.delivery.is_some() && !src.delivery.as_ref().is_some_and(|d| d.ready)
                || !projects.iter().any(|p| {
                    p.project_id == s.project && p.stream_version == src.plan.project_version
                })
            {
                return Ok(None);
            }
            let Some(a) = src.current(&s.node) else {
                return Ok(None);
            };
            let Phase::Succeeded { report } = &a.phase else {
                return Ok(None);
            };
            self.workflow_report(&src.id, &s.node, a.number).await?;
            inputs.push(Input {
                node_id: s.node.clone(),
                attempt: a.number,
                report: report.clone(),
            });
        }
        Ok(Some(inputs))
    }
}
