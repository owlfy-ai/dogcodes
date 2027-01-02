//! One step per persisted decision. Native turns remain owned by Core.
use super::{
    Change, Outcome, dispatch_key, invalid,
    scheduler::{self, Decision},
};
use crate::{AppendRequest, Core, CoreError, NewArtifact, RepositoryError, command_identity};
use agent_domain::{CommandId, TaskId, WorkflowId};
use agent_protocol::{
    ActorRef, CommandAck, CommandEnvelope, CoreCommand, CreateTask, NewEvent, StreamRef,
    StreamType, SubmitTurn,
    workflow::{Access, Attempt, Binding, Control, Node, Phase, Plan, Status, Workflow},
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::sync::Arc;

impl Core {
    pub async fn workflows(&self, active_only: bool) -> Result<Vec<Workflow>, CoreError> {
        Ok(self.repository.workflows(active_only).await?)
    }
    pub async fn workflow(&self, id: &WorkflowId) -> Result<Workflow, CoreError> {
        self.repository
            .workflow(id)
            .await?
            .ok_or_else(|| CoreError::NotFound("workflow unavailable".into()))
    }

    /// The caller allocates the ID once per confirmed draft, including across
    /// reconnects. A different plan cannot reuse the same stream.
    pub async fn start_workflow(
        &self,
        id: &WorkflowId,
        actor: ActorRef,
        plan: Plan,
    ) -> Result<Workflow, CoreError> {
        if matches!(actor, ActorRef::PairedDevice(_))
            && (plan.delivery.is_some()
                || plan.supervision.is_some()
                || !plan.attachments.is_empty()
                || plan
                    .nodes
                    .iter()
                    .any(|n| n.access != Access::ReadOnly || n.permission_mode != "read-only"))
        {
            return Err(invalid("paired writes require a confirmed Bot proposal"));
        }
        self.start_confirmed(id, actor, plan).await
    }

    /// Callers must supply an immutable stored proposal for paired writes.
    pub(super) async fn start_confirmed(
        &self,
        id: &WorkflowId,
        actor: ActorRef,
        plan: Plan,
    ) -> Result<Workflow, CoreError> {
        scheduler::validate(&plan)?;
        if matches!(actor, ActorRef::PairedDevice(_)) && super::bot::desktop_only(&plan) {
            return Err(invalid("desktop confirmation required"));
        }
        if let Some(existing) = self.repository.workflow(id).await? {
            return if existing.plan == plan && existing.actor == actor {
                Ok(existing)
            } else {
                Err(CoreError::Conflict("workflow ID already used".into()))
            };
        }
        if actor == ActorRef::SystemRecovery {
            return Err(invalid("workflow requires confirmation"));
        }
        self.validate_sources(id, &actor, &plan).await?;
        super::attachments::check(&plan).await?;
        if plan.requires_devices() && actor != ActorRef::LocalUser {
            return Err(invalid("device access requires desktop confirmation"));
        }
        if plan.full_access
            && (actor != ActorRef::LocalUser
                || !self
                    .bot_profile(plan.bot_id.as_deref())
                    .await?
                    .1
                    .full_access)
        {
            return Err(invalid("full access requires local opt-in"));
        }
        if matches!(actor, ActorRef::PairedDevice(_)) && plan.delivery.is_some() {
            self.delivery_project(&plan).await?;
        } else {
            self.authorize_delivery(&plan, &actor).await?;
        }
        self.authorize_group(id, &plan).await?;
        if let Some(s) = &plan.supervision {
            super::runtime::OrchestratorRuntime::resolve(
                self,
                &super::BotProfile {
                    executor: Some(s.executor.clone()),
                    model: s.model.clone(),
                    thinking: s.thinking.clone(),
                    ..super::BotProfile::default()
                },
            )
            .await?;
        }
        let mut validated = std::collections::BTreeSet::new();
        for node in &plan.nodes {
            if !validated.insert((
                &node.executor.provider_id,
                &node.executor.installation_id,
                &node.executor.account_id,
                &node.model,
                &node.thinking,
                &node.permission_mode,
                node.access == Access::Write,
                &node.devices,
            )) {
                continue;
            }
            self.require_available_executor(&node.executor).await?;
            self.require_executor_on_project_target(&plan.project_id, &node.executor)
                .await?;
            self.validate_node_settings(node, None, plan.full_access)
                .await?;
        }
        self.record_workflow(
            id,
            0,
            Change::Started {
                plan: Box::new(plan),
                actor,
            },
            None,
        )
        .await?;
        self.workflow(id).await
    }

    pub(super) async fn validate_node_settings(
        &self,
        node: &Node,
        task: Option<&TaskId>,
        full_access: bool,
    ) -> Result<(), CoreError> {
        if !node.devices.is_empty()
            && !node
                .devices
                .is_subset(&self.workflow_device_support(&node.executor).await)
        {
            return Err(CoreError::CapabilityUnavailable(
                "requested device MCP unavailable".into(),
            ));
        }
        let catalog = self.permission_catalog(&node.executor, task).await?;
        let mode_id = driver_api::permissions::current_mode_id(
            node.executor.provider_id.as_str(),
            &node.permission_mode,
        );
        let mode = catalog
            .modes
            .iter()
            .find(|m| m.id == mode_id && !m.unverified)
            .ok_or_else(|| invalid("permission mode unavailable"))?;
        if mode.dangerous && (!full_access || node.access == Access::ReadOnly) {
            return Err(invalid("workflow permission mismatch"));
        }
        if let Some(requested) = &node.model {
            let catalog = self
                .model_catalog_for_task(&node.executor, Some(requested), task)
                .await?;
            if !catalog.models.iter().any(|m| {
                m.id == *requested
                    && m.unavailable_reason.is_none()
                    && node
                        .thinking
                        .as_ref()
                        .is_none_or(|t| m.thinking_options.iter().any(|v| &v.id == t))
            }) {
                return Err(invalid("workflow model unavailable"));
            }
        }
        Ok(())
    }

    async fn validate_continuation(&self, w: &Workflow) -> Result<(), CoreError> {
        if w.status != Status::Cancelled
            || self.workflow_checks.lock().await.contains(&w.id)
            || self.coordinating.lock().await.contains(&w.id)
        {
            return Err(invalid("workflow not ready to continue"));
        }
        let plan = &w.plan;
        let (version, profile) = self.bot_profile(plan.bot_id.as_deref()).await?;
        if plan.bot_id.is_some() && version == 0 {
            return Err(invalid("bot unavailable"));
        }
        if plan.full_access && (w.actor != ActorRef::LocalUser || !profile.full_access) {
            return Err(invalid("full access requires local opt-in"));
        }
        if let Some(parent) = plan.supervision.as_ref().and_then(|s| s.parent.as_ref())
            && self.workflow(parent).await?.status != Status::Active
        {
            return Err(invalid("continue the parent first"));
        }
        super::attachments::check(plan).await?;
        if !plan.upstream.is_empty() && w.accepted_inputs.is_empty() {
            self.validate_sources(&w.id, &w.actor, plan).await?;
        }
        if plan.delivery.is_some() {
            self.validate_continuation_workspace(w).await?;
        }
        for n in &plan.nodes {
            if let Some(Phase::Succeeded { report }) = w.current(&n.id).map(|a| &a.phase) {
                self.read_workflow_report(report).await?;
                continue;
            }
            self.require_available_executor(&n.executor).await?;
            self.require_executor_on_project_target(&plan.project_id, &n.executor)
                .await?;
            self.validate_node_settings(n, None, plan.full_access)
                .await?;
        }
        Ok(())
    }

    pub async fn control_workflow(
        &self,
        id: &WorkflowId,
        version: u64,
        action: Control,
    ) -> Result<Workflow, CoreError> {
        if matches!(action, Control::Continue) {
            let w = self.workflow(id).await?;
            if w.version != version {
                return Err(CoreError::Conflict("workflow changed".into()));
            }
            self.validate_continuation(&w).await?;
        }
        let _order = self.workflow_launch.lock().await;
        let w = self.workflow(id).await?;
        if w.version != version {
            return Err(CoreError::Conflict("workflow changed".into()));
        }
        let change = match action {
            Control::Continue => Change::Continued,
            Control::Pause => Change::Paused,
            Control::Resume => Change::Resumed,
            Control::Cancel => Change::CancelRequested,
            Control::Retry { node_id } => {
                let node = w
                    .plan
                    .nodes
                    .iter()
                    .find(|n| n.id == node_id)
                    .ok_or_else(|| invalid("unknown workflow node"))?;
                claim(&w, node, true)?
            }
        };
        self.record_workflow(id, version, change, None).await?;
        self.workflow(id).await
    }

    pub(super) fn workflow_request(
        id: &WorkflowId,
        version: u64,
        change: Change,
        artifact: Option<NewArtifact>,
    ) -> Result<AppendRequest, CoreError> {
        let payload =
            serde_json::to_value(&change).map_err(|e| CoreError::Internal(e.to_string()))?;
        let hash = hex::encode(Sha256::digest(payload.to_string().as_bytes()));
        let event = NewEvent::hub(
            StreamRef {
                stream_type: StreamType::Workflow,
                stream_id: id.to_string(),
            },
            change.event_type(),
            payload,
        );
        Ok(AppendRequest {
            request_fingerprint: Some(hash.clone()),
            command_id: CommandId::new(),
            idempotency_key: format!("workflow-event:{id}:{version}:{hash}"),
            expected_stream_version: Some(version),
            artifacts: artifact.into_iter().collect(),
            events: vec![event],
        })
    }
    pub(super) async fn record_workflow(
        &self,
        id: &WorkflowId,
        version: u64,
        change: Change,
        artifact: Option<NewArtifact>,
    ) -> Result<(), CoreError> {
        let acceptance = matches!(
            &change,
            Change::Delivery {
                step: super::delivery::Step::Ready { .. }
            }
        );
        let outcome = self
            .repository
            .append(Self::workflow_request(id, version, change, artifact)?)
            .await?;
        self.publish(&outcome.events);
        // A memory write must never block acceptance or be repeated during replay.
        if acceptance && let Ok(w) = self.workflow(id).await {
            let _ = self.remember_verification(&w).await;
        }
        Ok(())
    }

    /// Reconcile once after startup, on relevant events, and on timer expiry.
    /// A failure in one stream must not starve unrelated workflows.
    pub async fn reconcile_workflows(self: &Arc<Self>) -> Result<usize, CoreError> {
        self.resume_bot_returns().await?;
        let workflows = self.workflows(true).await?;
        self.lead_sessions.retain_active(&workflows);
        let mut available = usize::from(scheduler::MAX_PARALLEL)
            .saturating_sub(workflows.iter().map(Workflow::occupied).sum());
        let mut advanced = 0;
        let mut first_error = None;
        for w in workflows {
            match Box::pin(self.advance_workflow(&w, available)).await {
                Ok(Some(claimed)) => {
                    advanced += 1;
                    if claimed {
                        available = available.saturating_sub(1);
                    }
                }
                Ok(None) | Err(CoreError::Repository(RepositoryError::Conflict { .. })) => {}
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(advanced)
    }

    async fn advance_workflow(
        self: &Arc<Self>,
        w: &Workflow,
        available: usize,
    ) -> Result<Option<bool>, CoreError> {
        let paused = w.status != Status::Cancelling
            && self.dispatch_paused(w.plan.bot_id.as_deref()).await?;
        let gate = if paused {
            Some(false)
        } else {
            self.environment_gate(w).await?
        };
        if gate == Some(true) {
            return Ok(Some(false));
        }
        if gate == Some(false) {
            // Drain only attempts already handed to native sessions. Never
            // run wakeups, coordinator decisions, retries or new checks here.
            for n in &w.plan.nodes {
                if let Some(a) = w
                    .current(&n.id)
                    .filter(|a| a.binding.is_some() && a.phase.active())
                    && let Some((change, artifact)) = self.observe_attempt(w, n, a).await?
                {
                    self.record_workflow(&w.id, w.version, change, artifact)
                        .await?;
                    return Ok(Some(false));
                }
            }
            return Ok(None);
        }
        if w.status == Status::Active && !w.plan.upstream.is_empty() && w.accepted_inputs.is_empty()
        {
            if let Some(inputs) = self.collect_inputs(w).await? {
                self.record_workflow(&w.id, w.version, Change::InputsAccepted { inputs }, None)
                    .await?;
                return Ok(Some(false));
            }
            return Ok(None);
        }
        if w.clock.as_ref().is_some_and(|s| s.next_at.is_some()) && w.status != Status::Cancelling {
            if let Some(slot) = super::schedule::due(w, Utc::now().timestamp_millis()) {
                self.record_workflow(&w.id, w.version, Change::Tick { slot }, None)
                    .await?;
                return Ok(Some(false));
            }
            return Ok(None);
        }
        if w.status == Status::Active {
            Box::pin(self.resume_worker_answers(w)).await?;
        }
        if self.route_message(w).await? {
            return Ok(Some(false));
        }
        let gate = match self.parent_hold(w).await? {
            Some(progress) => Some(progress),
            None => self.coordinate(w).await?,
        };
        if let Some(advanced) = gate {
            if advanced {
                return Ok(Some(false));
            }
            // Still collect native terminal events while the coordinator is busy.
            for node in &w.plan.nodes {
                if let Some(a) = w
                    .current(&node.id)
                    .filter(|a| a.binding.is_some() && a.phase.active())
                    && let Some((change, artifact)) = self.observe_attempt(w, node, a).await?
                {
                    self.record_workflow(&w.id, w.version, change, artifact)
                        .await?;
                    return Ok(Some(false));
                }
            }
            return Ok(None);
        }
        // Reserve every ready sibling on the same revision before a fast
        // worker can settle and advance the integration head.
        if w.plan.delivery.is_some() && available > 0 && !super::delivery::needs_baseline(w) {
            let decisions = scheduler::decide(w, Utc::now().timestamp_millis(), available);
            if let Some(n) = w
                .plan
                .nodes
                .iter()
                .find(|n| n.access == Access::Write && decisions[&n.id] == Decision::Claim)
            {
                self.record_workflow(&w.id, w.version, claim(w, n, false)?, None)
                    .await?;
                return Ok(Some(true));
            }
        }
        for node in &w.plan.nodes {
            let Some(attempt) = w.current(&node.id).filter(|a| a.phase.active()) else {
                continue;
            };
            if let Some((change, artifact)) = self.observe_attempt(w, node, attempt).await? {
                self.record_workflow(&w.id, w.version, change, artifact)
                    .await?;
                return Ok(Some(false));
            }
        }
        if super::coordinator::held(w) {
            return Ok(None);
        }
        if self.advance_delivery(w).await? {
            return Ok(Some(false));
        }
        let decisions = scheduler::decide(w, Utc::now().timestamp_millis(), available);
        if let Some(node) = w
            .plan
            .nodes
            .iter()
            .find(|n| decisions[&n.id] == Decision::Claim)
        {
            self.record_workflow(&w.id, w.version, claim(w, node, false)?, None)
                .await?;
            return Ok(Some(true));
        }
        Ok(None)
    }

    async fn observe_attempt(
        self: &Arc<Self>,
        w: &Workflow,
        node: &Node,
        a: &Attempt,
    ) -> Result<Option<(Change, Option<NewArtifact>)>, CoreError> {
        let number = a.number;
        let settled = |outcome| {
            Some((
                Change::Settled {
                    node: node.id.clone(),
                    number,
                    source_sequence: None,
                    outcome,
                },
                None,
            ))
        };
        let cancelled = w.status == Status::Cancelling;
        if let Some(binding) = &a.binding {
            return self.observe_workflow_run(w, node, a, binding).await;
        }
        if a.phase == Phase::Claimed && w.plan.parent_task_id.as_ref() == Some(&a.task_id) {
            if cancelled {
                return Ok(settled(Outcome::Cancelled));
            }
            if w.status == Status::Paused {
                return Ok(None);
            }
            let task = self.require_task(&a.task_id).await?;
            if task.active_primary_run.is_some() || task.project_id != w.plan.project_id {
                return Ok(settled(Outcome::Failed {
                    reason: "child_changed".into(),
                }));
            }
            let version = task.stream_version;
            let submission = self.workflow_submission(w, node, a, version).await?;
            return Ok(Some((
                Change::Created {
                    resume_tree: None,
                    node: node.id.clone(),
                    number,
                    task_version: version,
                    submit_fingerprint: command_identity::fingerprint(&submission)?,
                },
                None,
            )));
        }
        let (action, expected) = match &a.phase {
            Phase::Claimed => ("create", &a.create_fingerprint),
            Phase::Created {
                submit_fingerprint, ..
            } => ("submit", submit_fingerprint),
            _ => return Err(invalid("workflow phase lacks binding")),
        };
        let key = dispatch_key(w, &node.id, number, action);
        // Inspect the receipt first, even when paused or cancelled. No
        // regenerated prompts are required to recover an accepted turn.
        let receipt = if let Some(ack) = self.repository.command_ack(&key).await? {
            command_identity::verify(&ack, expected)?;
            ack
        } else {
            if cancelled {
                return Ok(settled(Outcome::Cancelled));
            }
            if w.status == Status::Paused {
                return Ok(None);
            }
            let command = if let Phase::Created { task_version, .. } = a.phase {
                self.workflow_submission(w, node, a, task_version).await
            } else {
                Ok(creation(w, node, number, &a.task_id))
            };
            let dispatch = async {
                let command = command?;
                if command_identity::fingerprint(&command)? != *expected {
                    return Err(invalid("workflow command changed"));
                }
                if action == "submit" {
                    self.validate_node_settings(node, Some(&a.task_id), w.plan.full_access)
                        .await?;
                }
                self.execute_internal(command, None, Some(w.id.clone()))
                    .await
            }
            .await;
            match dispatch {
                Ok(ack) => ack,
                Err(error) => {
                    if let Some(ack) = self.repository.command_ack(&key).await? {
                        command_identity::verify(&ack, expected)?;
                        ack
                    } else {
                        let outcome =
                            match error {
                                CoreError::Repository(RepositoryError::Unavailable(
                                    ref message,
                                )) if message == "workflow memory changed" => Outcome::Failed {
                                    reason: "memory_changed".into(),
                                },
                                CoreError::Repository(RepositoryError::Unavailable(_)) => {
                                    // Reconcile changed authorization/cancellation against a
                                    // fresh stream. A storage error is not proof of refusal.
                                    let latest = self.workflow(&w.id).await?;
                                    if latest.version != w.version {
                                        return Ok(None);
                                    }
                                    let project = self
                                        .repository
                                        .bootstrap()
                                        .await?
                                        .projects
                                        .into_iter()
                                        .find(|p| p.project_id == w.plan.project_id);
                                    if project.is_some_and(|p| {
                                        p.stream_version == w.plan.project_version
                                            && p.target_id == w.plan.target_id
                                    }) {
                                        return Err(error);
                                    }
                                    Outcome::Failed {
                                        reason: "project_changed".into(),
                                    }
                                }
                                CoreError::InvalidArgument(reason)
                                    if action == "create"
                                        && matches!(
                                            reason.as_str(),
                                            "disk_full"
                                                | "worktree_setup_failed"
                                                | "git_timeout"
                                                | "git_unavailable"
                                        ) =>
                                {
                                    if w.failures(&node.id, false) < 2 {
                                        Outcome::Refused { reason }
                                    } else {
                                        Outcome::Failed { reason }
                                    }
                                }
                                CoreError::InvalidArgument(reason)
                                    if matches!(
                                        reason.as_str(),
                                        "resume_conflict"
                                            | "workspace_permission_denied"
                                            | "workspace_changed"
                                            | "workspace_missing"
                                            | "git_failed"
                                    ) =>
                                {
                                    Outcome::Failed { reason }
                                }
                                CoreError::DriverUnavailable(_) => Outcome::Refused {
                                    reason: "executor_unavailable".into(),
                                },
                                CoreError::Driver(_) | CoreError::CapabilityUnavailable(_) => {
                                    Outcome::Failed {
                                        reason: "capability_unavailable".into(),
                                    }
                                }
                                CoreError::Conflict(_)
                                | CoreError::Repository(RepositoryError::Conflict { .. }) => {
                                    Outcome::Failed {
                                        reason: "child_changed".into(),
                                    }
                                }
                                _ => Outcome::Failed {
                                    reason: "dispatch_not_accepted".into(),
                                },
                            };
                        return Ok(settled(outcome));
                    }
                }
            }
        };
        let event = self
            .workflow_receipt_event(
                a,
                &receipt,
                if action == "create" {
                    "task.created"
                } else {
                    "turn.queued"
                },
            )
            .await?;
        let change = if action == "create" {
            let version = event.stream_version;
            let submission = match self.workflow_submission(w, node, a, version).await {
                Ok(command) => command,
                Err(CoreError::Repository(error)) => return Err(error.into()),
                Err(_) => {
                    return Ok(settled(Outcome::Failed {
                        reason: "input_unavailable".into(),
                    }));
                }
            };
            Change::Created {
                resume_tree: event.payload["resumeTree"].as_str().map(str::to_owned),
                node: node.id.clone(),
                number,
                task_version: version,
                submit_fingerprint: command_identity::fingerprint(&submission)?,
            }
        } else {
            Change::Bound {
                node: node.id.clone(),
                number,
                binding: Binding {
                    turn_id: serde_json::from_value(event.payload["turnId"].clone())
                        .map_err(|_| invalid("missing turn ID"))?,
                    run_id: serde_json::from_value(event.payload["runId"].clone())
                        .map_err(|_| invalid("missing run ID"))?,
                    queued_sequence: event.sequence,
                },
            }
        };
        Ok(Some((change, None)))
    }

    async fn workflow_receipt_event(
        &self,
        a: &Attempt,
        ack: &CommandAck,
        kind: &str,
    ) -> Result<agent_protocol::EventEnvelope, CoreError> {
        let range = ack
            .first_sequence
            .zip(ack.last_sequence)
            .filter(|(first, last)| ack.accepted && *first > 0 && first <= last)
            .ok_or_else(|| invalid("incomplete receipt"))?;
        self.repository
            .task_events_of_types(&a.task_id, range.0 - 1, range.1, &[kind], 1)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| invalid("missing receipt event"))
    }

    async fn workflow_submission(
        &self,
        w: &Workflow,
        node: &Node,
        a: &Attempt,
        version: u64,
    ) -> Result<CommandEnvelope<CoreCommand>, CoreError> {
        let prompt = self.workflow_prompt(w, node, a).await?;
        let mut attachments = super::delivery::evidence::review(w, node.kind).await?;
        driver_api::attachments::extend_within_limits(&mut attachments, &w.plan.attachments);
        let mut cmd = CommandEnvelope::local(CoreCommand::SubmitTurn(SubmitTurn {
            task_id: a.task_id.clone(),
            review_fix: None,
            attachments,
            permission_mode: Some(node.permission_mode.clone()),
            model: node.model.clone(),
            thinking: node.thinking.clone(),
            executor_override: Some(node.executor.clone()),
            prompt,
        }));
        cmd.actor = w.actor.clone();
        cmd.idempotency_key = dispatch_key(w, &node.id, a.number, "submit");
        cmd.expected_stream_version = Some(version);
        Ok(cmd)
    }
}

fn creation(
    w: &Workflow,
    node: &Node,
    number: u16,
    task_id: &TaskId,
) -> CommandEnvelope<CoreCommand> {
    let mut cmd = CommandEnvelope::local(CoreCommand::CreateTask(CreateTask {
        task_id: task_id.clone(),
        project_id: w.plan.project_id.clone(),
        title: format!(
            "{} · {}",
            node.id,
            w.plan.goal.chars().take(60).collect::<String>()
        ),
        preferred_executor: node.executor.clone(),
    }));
    cmd.actor = w.actor.clone();
    cmd.expected_stream_version = Some(0);
    cmd.idempotency_key = dispatch_key(w, &node.id, number, "create");
    cmd
}

fn claim(w: &Workflow, node: &Node, manual: bool) -> Result<Change, CoreError> {
    let number = w
        .attempts
        .get(&node.id)
        .map_or(1, |h| h.last().map_or(1, |a| a.number.saturating_add(1)));
    let task_id = if number == 1 && node.id.starts_with("resume_") {
        w.plan.parent_task_id.clone().unwrap_or_else(TaskId::new)
    } else {
        TaskId::new()
    };
    let create_fingerprint = command_identity::fingerprint(&creation(w, node, number, &task_id))?;
    let inputs = scheduler::inputs(w, node)?;
    Ok(Change::Claimed {
        node: node.id.clone(),
        number,
        task_id,
        inputs,
        create_fingerprint,
        manual,
    })
}

impl Core {
    pub(crate) async fn workflow_may_launch(&self, id: &WorkflowId, task: &TaskId) -> bool {
        let Ok(w) = self.workflow(id).await else {
            return false;
        };
        if let Some(parent) = w.plan.supervision.as_ref().and_then(|s| s.parent.as_ref())
            && !self
                .workflow(parent)
                .await
                .is_ok_and(|p| p.status == Status::Active)
        {
            return false;
        }
        if w.plan.full_access
            && !self
                .bot_profile(w.plan.bot_id.as_deref())
                .await
                .is_ok_and(|(_, p)| p.full_access)
        {
            return false;
        }
        if w.finished()
            || w.desk.as_ref().is_some_and(|desk| {
                desk.attention.is_some() || Utc::now().timestamp_millis() >= desk.deadline
            })
            || w.status == Status::Cancelling
            || !w
                .attempts
                .values()
                .filter_map(|history| history.last())
                .any(|a| &a.task_id == task && a.phase.active())
        {
            return false;
        }
        if w.plan.delivery.is_some() && !super::delivery::valid_launch(&w, task).await {
            return false;
        }
        if !w.plan.memories.is_empty() {
            let Ok(notes) = self
                .repository
                .workflow_memories(Some(&w.plan.project_id))
                .await
            else {
                return false;
            };
            if !w.plan.memories.iter().all(|reference| {
                notes.iter().any(|note| {
                    note.id == reference.id
                        && note.version == reference.version
                        && super::memory::owned(note, w.plan.bot_id.as_deref())
                        && super::memory::current(
                            note,
                            Some(&w.plan.project_id),
                            chrono::Utc::now().timestamp_millis(),
                        )
                })
            }) {
                return false;
            }
        }
        self.repository.bootstrap().await.is_ok_and(|snapshot| {
            snapshot.projects.iter().any(|p| {
                p.project_id == w.plan.project_id
                    && p.target_id == w.plan.target_id
                    && p.stream_version == w.plan.project_version
            })
        })
    }

    /// The host starts this after recovery and driver registration. A weak
    /// owner lets daemon shutdown and isolated test stores release resources.
    pub async fn run_workflows(owner: std::sync::Weak<Self>) {
        tokio::spawn(Self::monitor_github(owner.clone()));
        let Some(mut events) = owner.upgrade().map(|core| core.events.subscribe()) else {
            return;
        };
        loop {
            let Some(core) = owner.upgrade() else { return };
            let result = core.reconcile_workflows().await;
            drop(core);
            if matches!(result,Ok(n) if n>0) {
                tokio::task::yield_now().await;
                continue;
            }
            if result.is_err() {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            let timer = tokio::time::sleep(std::time::Duration::from_secs(2));
            tokio::pin!(timer);
            loop {
                tokio::select! {
                    ()=&mut timer=>break,
                    event=events.recv()=>match event {
                        Ok(event) if event.stream.stream_type==StreamType::Workflow ||
                            matches!(event.event_type.as_str(),"turn.completed"|"turn.failed"|"turn.connection_lost")=>break,
                        Ok(_)=>{},
                        Err(tokio::sync::broadcast::error::RecvError::Closed)=>return,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_))=>break,
                    }
                }
            }
        }
    }
}
