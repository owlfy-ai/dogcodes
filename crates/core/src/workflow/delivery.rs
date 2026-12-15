//! A delivery is a sequence of immutable Git snapshots and checks. Reports
//! finish agent turns, but only a separately persisted gate can finish delivery.
use super::{Change, invalid};
use crate::{Core, CoreError};
use agent_domain::{TaskId, WorkflowId};
use agent_protocol::workflow::{
    Access, Delivery, DeliveryPolicy, Node, NodeKind, Phase, Plan, Revision, Status, Verification,
    Workflow,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

mod acceptance;
mod baseline;
pub(super) mod evidence;
pub(super) mod git;
mod runtime;
pub(super) mod snapshot;
mod verify;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Prepared {
        directory: String,
    },
    Integrated {
        revision: Revision,
    },
    Checking,
    Checked {
        evidence: Verification,
    },
    Rework {
        owners: BTreeSet<String>,
        feedback: String,
    },
    Blocked {
        reason: String,
    },
    Ready {
        head: String,
        #[serde(default)]
        prerequisite: bool,
        candidates: bool,
    },
}

impl Step {
    pub(super) fn event_type(&self) -> &'static str {
        match self {
            Self::Prepared { .. } => "workflow.prepared",
            Self::Integrated { .. } => "workflow.integrated",
            Self::Checking => "workflow.checking",
            Self::Checked { .. } => "workflow.checked",
            Self::Rework { .. } => "workflow.rework",
            Self::Blocked { .. } => "workflow.blocked",
            Self::Ready { .. } => "workflow.ready",
        }
    }
}

pub(super) fn profile_checks(path: &Path) -> Vec<agent_protocol::workflow::Check> {
    verify::detect(path)
}

fn oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn validate(plan: &Plan) -> Result<(), CoreError> {
    let Some(policy) = &plan.delivery else {
        return Ok(());
    };
    let writers = plan
        .nodes
        .iter()
        .filter(|n| n.access == Access::Write)
        .collect::<Vec<_>>();
    if !oid(&policy.base)
        || policy.source_head.as_ref().is_some_and(|head| {
            !oid(head)
                || head == &policy.base
                || plan
                    .supervision
                    .as_ref()
                    .is_some_and(|s| s.watch_pr.is_some())
        })
        || plan.target_id.is_some()
        || writers.is_empty()
        || !writers.iter().any(|n| n.kind == NodeKind::Implement)
        || (policy.candidates && writers.iter().any(|n| n.kind != NodeKind::Implement))
        || policy.max_reworks > 3
        || policy.max_reworks >= plan.max_attempts
        || policy.checks.len() > 8
        || plan
            .nodes
            .iter()
            .any(|n| driver_api::permissions::is_dangerous_mode_id(&n.permission_mode))
        || (policy.candidates
            && (writers.len() < 2 || policy.max_reworks != 0 || !policy.checks.is_empty()))
        || (!policy.candidates && policy.checks.is_empty())
    {
        return Err(invalid("invalid delivery policy"));
    }

    // All verification and review tasks must see the integrated feature.
    let mut earlier = std::collections::BTreeMap::<&str, BTreeSet<&str>>::new();
    for node in &plan.nodes {
        let mut ancestors = BTreeSet::new();
        for dep in node.inputs.iter().chain(&node.after) {
            ancestors.extend(
                earlier
                    .get(dep.as_str())
                    .ok_or_else(|| invalid("unordered delivery"))?,
            );
            ancestors.insert(dep.as_str());
        }
        if writers.iter().any(|writer| {
            let needed = match node.kind {
                NodeKind::Test => writer.kind == NodeKind::Implement,
                NodeKind::Review => true,
                _ => false,
            };
            (needed && !ancestors.contains(writer.id.as_str()))
                || (policy.candidates
                    && node.access == Access::Write
                    && ancestors.contains(writer.id.as_str()))
        }) {
            return Err(invalid("incomplete integration dependency"));
        }
        earlier.insert(&node.id, ancestors);
    }
    Ok(())
}

fn incorporated(w: &Workflow, node: &str) -> bool {
    w.current(node).is_some_and(|a| {
        w.delivery.as_ref().is_some_and(|d| {
            d.revisions
                .iter()
                .any(|r| r.node == node && r.attempt == a.number)
        })
    })
}

fn integrated(w: &Workflow) -> bool {
    w.plan
        .nodes
        .iter()
        .filter(|n| n.access == Access::Write)
        .all(|n| incorporated(w, &n.id))
}

fn symptom(v: &Verification) -> Option<&str> {
    if v.exit.is_none_or(|exit| exit == 0) {
        return None;
    }
    baseline::failed_case(&v.output).or_else(|| {
        v.output
            .lines()
            .map(str::trim)
            .find(|s| s.starts_with("DC") || s.starts_with("error:"))
    })
}
pub(super) fn recurring(d: &Delivery) -> usize {
    let Some(v) = d
        .checks
        .iter()
        .find(|c| c.round == d.round && symptom(c).is_some())
    else {
        return 0;
    };
    (1..=d.round)
        .rev()
        .take_while(|round| {
            d.checks.iter().any(|c| {
                c.round == *round
                    && c.check == v.check
                    && c.environment == v.environment
                    && symptom(c) == symptom(v)
            })
        })
        .count()
}

fn valid_definition(v: &Verification, plan: &Plan) -> bool {
    let expected = if v.check == agent_protocol::workflow::Check::Acceptance {
        acceptance::definition(plan, &v.head, &v.environment)
    } else {
        verify::definition(v.check, &v.head, &v.environment)
    };
    v.definition == expected && evidence::valid(plan, v)
}
fn passed(policy: &DeliveryPolicy, d: &Delivery, plan: &Plan) -> bool {
    policy.checks.iter().all(|check| {
        d.checks.iter().any(|v| {
            v.check == *check
                && v.round == d.round
                && v.head == d.head
                && v.exit == Some(0)
                && valid_definition(v, plan)
        })
    })
}

// Gate the eager writer reservation in engine as well as the normal delivery pass.
// Do not change claim replay for workflows started before baseline support.
pub(super) fn needs_baseline(w: &Workflow) -> bool {
    w.attempts.is_empty()
        && w.delivery
            .as_ref()
            .is_some_and(|d| baseline::next(&w.plan, d).is_some())
}
pub(super) fn held(w: &Workflow, node: &Node) -> bool {
    let Some(policy) = &w.plan.delivery else {
        return false;
    };
    let Some(d) = &w.delivery else { return true };
    d.issue.is_some()
        || d.checking
        || (node.kind == NodeKind::Review && !passed(policy, d, &w.plan))
        || node.inputs.iter().chain(&node.after).any(|dep| {
            w.plan
                .nodes
                .iter()
                .any(|n| &n.id == dep && n.access == Access::Write && !incorporated(w, dep))
        })
}

pub(super) fn apply(w: &mut Workflow, step: Step) -> Result<(), CoreError> {
    let bad = || invalid("stale delivery transition");
    let policy = w.plan.delivery.as_ref().ok_or_else(bad)?;
    if w.status == Status::Cancelling
        || (w.status == Status::Paused
            && !matches!(step, Step::Checked { .. } | Step::Blocked { .. }))
    {
        return Err(bad());
    }
    if let Step::Prepared { directory } = step {
        if w.delivery.is_some() || !Path::new(&directory).is_absolute() {
            return Err(bad());
        }
        w.delivery = Some(Delivery {
            adopted: None,
            directory,
            head: policy.base.clone(),
            round: 1,
            revisions: vec![],
            pending: BTreeSet::new(),
            checks: vec![],
            checking: false,
            feedback: vec![],
            issue: None,
            ready: false,
        });
        return Ok(());
    }
    if let Step::Blocked { reason } = &step
        && w.delivery.is_none()
    {
        w.delivery = Some(Delivery {
            adopted: None,
            directory: String::new(),
            head: policy.base.clone(),
            round: 1,
            revisions: vec![],
            pending: BTreeSet::new(),
            checks: vec![],
            checking: false,
            feedback: vec![],
            issue: Some(reason.clone()),
            ready: false,
        });
        return Ok(());
    }
    let before = if w.attempts.is_empty() {
        w.delivery.as_ref().and_then(|d| baseline::next(&w.plan, d))
    } else {
        None
    };
    let complete = integrated(w);
    let terminal = w.plan.nodes.iter().all(|n| {
        matches!(
            w.current(&n.id).map(|a| &a.phase),
            Some(Phase::Succeeded { .. })
        )
    });
    if let Step::Integrated { revision: r } = &step {
        let a = w.current(&r.node).ok_or_else(bad)?;
        if !matches!(a.phase, Phase::Succeeded { .. })
            || a.number != r.attempt
            || a.base.as_ref() != Some(&r.base)
            || incorporated(w, &r.node)
            || !w
                .plan
                .nodes
                .iter()
                .any(|n| n.id == r.node && n.access == Access::Write)
            || !oid(&r.source)
            || !oid(&r.result)
        {
            return Err(bad());
        }
    }
    let d = w.delivery.as_mut().ok_or_else(bad)?;
    if d.issue.is_some() || d.ready {
        return Err(bad());
    }
    match step {
        Step::Integrated { revision } if revision.before == d.head && !d.checking => {
            if !policy.candidates {
                d.head.clone_from(&revision.result);
            }
            d.revisions.push(revision);
        }
        Step::Checking
            if !d.checking && (before.is_some() || complete && !passed(policy, d, &w.plan)) =>
        {
            d.checking = true;
        }
        Step::Checked { evidence: v }
            if d.checking
                && v.head == d.head
                && (if let Some(check) = before {
                    v.round == 0 && v.check == check
                } else {
                    v.round == d.round
                })
                && policy.checks.contains(&v.check)
                && valid_definition(&v, &w.plan)
                && !d
                    .checks
                    .iter()
                    .any(|old| old.round == v.round && old.check == v.check) =>
        {
            d.checking = false;
            d.checks.push(v);
        }
        Step::Rework {
            mut owners,
            feedback,
        } if !d.checking
            && d.round <= policy.max_reworks
            && !owners.is_empty()
            && w.attempts
                .values()
                .all(|h| h.last().is_none_or(|a| !a.phase.active())) =>
        {
            if owners.iter().any(|id| {
                !w.plan
                    .nodes
                    .iter()
                    .any(|n| &n.id == id && n.access == Access::Write)
            }) {
                return Err(bad());
            }
            for n in &w.plan.nodes {
                if n.inputs
                    .iter()
                    .chain(&n.after)
                    .any(|id| owners.contains(id))
                {
                    owners.insert(n.id.clone());
                }
            }
            if owners.iter().any(|id| {
                w.attempts
                    .get(id)
                    .is_some_and(|h| h.len() >= usize::from(w.plan.max_attempts))
            }) {
                return Err(bad());
            }
            d.pending.extend(owners);
            d.round += 1;
            d.feedback.push(feedback);
        }
        Step::Blocked { reason } => {
            d.checking = false;
            d.issue = Some(reason);
        }
        Step::Ready {
            head,
            candidates,
            prerequisite,
        } if w.desk.as_ref().is_none_or(|desk| {
            desk.approved.as_ref() == Some(&head)
                && (w
                    .plan
                    .supervision
                    .as_ref()
                    .is_none_or(|s| s.watch_pr.is_none())
                    || desk.pr_verified)
        }) && prerequisite
            == w.plan
                .supervision
                .as_ref()
                .is_some_and(|s| s.parent.is_some())
            && candidates == policy.candidates
            && terminal
            && complete
            && head == d.head
            && !d.checking
            && passed(policy, d, &w.plan) =>
        {
            d.ready = true;
        }
        _ => return Err(bad()),
    }
    Ok(())
}

pub(super) async fn policy_for(
    project: &agent_protocol::ProjectSummary,
    candidates: bool,
    max_reworks: u16,
    criteria: &[agent_protocol::workflow::Criterion],
) -> Result<DeliveryPolicy, &'static str> {
    if project.target_id.is_some() || !project.additional_directories.is_empty() {
        return Err("single_local_repository_required");
    }
    let path = Path::new(&project.path);
    let snapshot = snapshot::Snapshot::capture(path, None).await?;
    let ui_runtime = runtime::detect(path, criteria);
    Ok(DeliveryPolicy {
        ui_runtime,
        base: snapshot.base,
        source_head: snapshot.source_head,
        candidates,
        max_reworks,
        checks: if candidates {
            vec![]
        } else {
            let mut checks = verify::detect(path);
            acceptance::extend(&mut checks, path, criteria, ui_runtime);
            checks
        },
    })
}

pub(super) async fn valid_launch(w: &Workflow, task: &TaskId) -> bool {
    let Some(d) = &w.delivery else { return false };
    let Some(a) = w
        .plan
        .nodes
        .iter()
        .filter_map(|n| w.current(&n.id))
        .find(|a| &a.task_id == task)
    else {
        return false;
    };
    let path = git::task(d, a);
    let Some(base) = a.base.as_deref() else {
        return false;
    };
    path.is_dir() && git::checkout(d, &path, base).await.is_ok()
}

fn blocked(reason: &str) -> Step {
    Step::Blocked {
        reason: reason.to_owned(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewDecision {
    head: String,
    verdict: String,
    #[serde(default)]
    owners: BTreeSet<String>,
    #[serde(default)]
    findings: String,
    #[serde(default)]
    visual: std::collections::BTreeMap<String, String>,
}

impl Core {
    async fn bound_project(
        &self,
        plan: &Plan,
    ) -> Result<agent_protocol::ProjectSummary, CoreError> {
        self.repository
            .bootstrap()
            .await?
            .projects
            .into_iter()
            .find(|p| p.project_id == plan.project_id && p.stream_version == plan.project_version)
            .ok_or_else(|| invalid("project_changed"))
    }

    pub(super) async fn delivery_project(&self, plan: &Plan) -> Result<String, CoreError> {
        let project = self.bound_project(plan).await?;
        let policy = plan
            .delivery
            .as_ref()
            .ok_or_else(|| invalid("missing delivery"))?;
        if &policy_for(
            &project,
            policy.candidates,
            policy.max_reworks,
            plan.supervision
                .as_ref()
                .map_or(&[], |s| s.criteria.as_slice()),
        )
        .await
        .map_err(invalid)?
            != policy
        {
            return Err(invalid("project_changed"));
        }
        Ok(project.path)
    }

    // A confirmed private baseline is immutable. Subsequent edits in the user's
    // working tree must not interrupt its tests. Recheck touched files on adoption.
    async fn delivery_target(&self, plan: &Plan) -> Result<String, CoreError> {
        let Some(head) = plan.delivery.as_ref().and_then(|p| p.source_head.as_ref()) else {
            return self.delivery_project(plan).await;
        };
        let project = self.bound_project(plan).await?;
        if project.target_id.is_some()
            || !project.additional_directories.is_empty()
            || git::source_head(Path::new(&project.path))
                .await
                .map_err(invalid)?
                != *head
        {
            return Err(invalid("project_changed"));
        }
        Ok(project.path)
    }

    pub(super) async fn authorize_delivery(
        &self,
        plan: &Plan,
        actor: &agent_protocol::ActorRef,
    ) -> Result<(), CoreError> {
        if plan.delivery.is_some() {
            if actor != &agent_protocol::ActorRef::LocalUser {
                return Err(invalid("local delivery approval required"));
            }
            self.delivery_project(plan).await?;
        }
        Ok(())
    }

    async fn prepare_delivery(
        &self,
        w: &Workflow,
        policy: &DeliveryPolicy,
    ) -> Result<Step, &'static str> {
        let project = self
            .delivery_project(&w.plan)
            .await
            .map_err(|_| "project_changed")?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("dogcodes-delivery-");
        let dir = if let Some(parent) = self.draft_root.as_deref().and_then(Path::parent) {
            let root = parent.join("deliveries");
            tokio::fs::create_dir_all(&root)
                .await
                .map_err(|_| "workspace_missing")?;
            builder.tempdir_in(root)
        } else {
            builder.tempdir()
        }
        .map_err(|_| "workspace_missing")?;
        let parent = policy.source_head.as_ref().unwrap_or(&policy.base);
        git::init(dir.path(), &project, parent).await?;
        if policy.source_head.is_some() {
            let db = dir.path().join("objects.git");
            let captured = snapshot::Snapshot::capture(Path::new(&project), Some(&db)).await?;
            if captured.base != policy.base || captured.source_head != policy.source_head {
                return Err("project_changed");
            }
            git::run(
                &db,
                &["update-ref", "refs/heads/baseline", &policy.base, parent],
            )
            .await?;
        }
        let directory = dir
            .path()
            .canonicalize()
            .map_err(|_| "workspace_missing")?
            .to_str()
            .ok_or("workspace_missing")?
            .to_owned();
        let _ = dir.keep();
        Ok(Step::Prepared { directory })
    }

    pub(crate) async fn workflow_directory(
        &self,
        id: &WorkflowId,
        task: &TaskId,
    ) -> Result<Option<String>, CoreError> {
        let w = self.workflow(id).await?;
        if w.plan.delivery.is_none() {
            return Ok(None);
        }
        let d = w
            .delivery
            .as_ref()
            .ok_or_else(|| invalid("missing delivery state"))?;
        let a = w
            .plan
            .nodes
            .iter()
            .filter_map(|n| w.current(&n.id))
            .find(|a| &a.task_id == task)
            .ok_or_else(|| invalid("unknown child"))?;
        let path = git::task(d, a);
        git::checkout(
            d,
            &path,
            a.base.as_deref().ok_or_else(|| invalid("missing base"))?,
        )
        .await
        .map_err(invalid)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    }

    async fn review_delivery(
        &self,
        w: &Workflow,
        d: &Delivery,
        policy: &DeliveryPolicy,
    ) -> Result<Step, CoreError> {
        if evidence::verify_current(w).await.is_err() {
            return Ok(blocked("review_unverified"));
        }
        let mut owners = BTreeSet::new();
        let mut notes = vec![];
        for n in w
            .plan
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Review && !policy.candidates)
        {
            let Some(a) = w.current(&n.id) else {
                return Ok(blocked("review_missing"));
            };
            if a.base.as_ref() != Some(&d.head)
                || !git::task(d, a).is_dir()
                || git::checkout(d, &git::task(d, a), &d.head).await.is_err()
            {
                return Ok(blocked("workspace_changed"));
            }
            let report = self.workflow_report(&w.id, &n.id, a.number).await?;
            let report = report.trim();
            let line = report
                .strip_suffix("```")
                .unwrap_or(report)
                .trim_end()
                .lines()
                .last()
                .unwrap_or_default();
            let Ok(v) = serde_json::from_str::<ReviewDecision>(line) else {
                return Ok(blocked("review_unverified"));
            };
            if v.verdict == "approved"
                && let Some(shots) = evidence::current(d)
                && !evidence::covered(shots, &v.visual)
            {
                return Ok(blocked("review_unverified"));
            }
            if v.head != d.head {
                return Ok(blocked("review_unverified"));
            }
            match v.verdict.as_str() {
                "approved" if v.owners.is_empty() && v.findings.trim().is_empty() => {}
                "changes_requested"
                    if !v.findings.trim().is_empty()
                        && !v.owners.is_empty()
                        && v.owners.iter().all(|id| {
                            w.plan
                                .nodes
                                .iter()
                                .any(|owner| &owner.id == id && owner.access == Access::Write)
                        }) =>
                {
                    owners.extend(v.owners);
                    notes.push(format!("{}: {}", n.id, super::bot::clip(&v.findings, 3000)));
                }
                _ => return Ok(blocked("review_unverified")),
            }
        }
        if !owners.is_empty() {
            return Ok(rework(w, d, policy, owners, notes.join("\n")));
        }
        if self.delivery_target(&w.plan).await.is_err() {
            return Ok(blocked("project_changed"));
        }
        if !policy.candidates
            && (d.head == policy.base
                || !git::candidate(d).is_dir()
                || git::checkout(d, &git::candidate(d), &d.head).await.is_err())
        {
            return Ok(blocked("workspace_changed"));
        }
        Ok(Step::Ready {
            prerequisite: w
                .plan
                .supervision
                .as_ref()
                .is_some_and(|s| s.parent.is_some()),
            head: d.head.clone(),
            candidates: policy.candidates,
        })
    }

    async fn delivery_step(
        &self,
        w: &Workflow,
        policy: &DeliveryPolicy,
    ) -> Result<Option<Step>, CoreError> {
        let Some(d) = &w.delivery else {
            return Ok(Some(
                self.prepare_delivery(w, policy)
                    .await
                    .unwrap_or_else(blocked),
            ));
        };
        if d.issue.is_some() || d.ready {
            return Ok(None);
        }
        if d.checking {
            return Ok((!self.workflow_checks.lock().await.contains(&w.id))
                .then(|| blocked("test_interrupted")));
        }
        if w.attempts.is_empty() && baseline::next(&w.plan, d).is_some() {
            return Ok(Some(Step::Checking));
        }
        // Integrate settled siblings in plan order. Never use completion order
        // to choose which branch wins. Leave all conflicting worktrees intact.
        if w.occupied() != 0 {
            return Ok(None);
        }
        for n in w.plan.nodes.iter().filter(|n| n.access == Access::Write) {
            let Some(a) = w.current(&n.id) else { continue };
            if !matches!(a.phase, Phase::Succeeded { .. }) || incorporated(w, &n.id) {
                continue;
            }
            let step = match git::integrate(w, d, n, a).await {
                Ok(revision) => Step::Integrated { revision },
                Err("merge_conflict") if d.round <= policy.max_reworks => {
                    let repo = git::db(d);
                    let reference = format!("refs/dogcodes/tasks/{}", a.task_id);
                    let source = git::run(&repo, &["rev-parse", "--verify", &reference])
                        .await
                        .map_err(invalid)?;
                    let base = a
                        .base
                        .as_deref()
                        .ok_or_else(|| invalid("missing conflict base"))?;
                    let changed = git::run(&repo, &["diff", "--name-only", "-z", base, &source])
                        .await
                        .map_err(invalid)?;
                    let overlap=d.revisions.iter().filter_map(|r|{
                        let files=r.files.iter().filter(|file|changed.split_terminator('\0').any(|f|f==*file)).take(16).collect::<Vec<_>>();
                        (!files.is_empty()).then(||serde_json::json!({"node":r.node,"source":r.source,"paths":files}))
                    }).collect::<Vec<_>>();
                    rework(
                        w,
                        d,
                        policy,
                        [n.id.clone()].into(),
                        format!(
                            "Merge conflict on {}. Integrated head {}. Unmerged source {}. Prior contributions {}. Reapply this assignment on the integrated base. Compare the private revision refs/dogcodes/tasks/{} and its original base {}. Preserve the other assignments.",
                            n.id,
                            d.head,
                            source,
                            serde_json::json!(overlap),
                            a.task_id,
                            base
                        ),
                    )
                }
                Err(reason) => blocked(reason),
            };
            return Ok(Some(step));
        }
        if !integrated(w) {
            return Ok(None);
        }
        if let Some(result) = d
            .checks
            .iter()
            .find(|v| v.round == d.round && v.exit != Some(0))
        {
            if result.exit.is_none() && result.check == agent_protocol::workflow::Check::Acceptance
            {
                use agent_protocol::workflow::UiRuntime;
                if result.output.contains("explorer needs user") {
                    return Ok(Some(blocked("explorer_needs_user")));
                }
                return Ok(Some(blocked(match policy.ui_runtime {
                    Some(UiRuntime::Android | UiRuntime::Ios) => "phone_unavailable",
                    Some(UiRuntime::Electron) => "computer_unavailable",
                    _ => "browser_unavailable",
                })));
            }
            if matches!(
                result.check,
                agent_protocol::workflow::Check::NpmCi | agent_protocol::workflow::Check::PnpmCi
            ) {
                return Ok(Some(blocked("dependency_setup_failed")));
            }
            if baseline::repeated(d, result) {
                return Ok(Some(blocked("baseline_failure")));
            }
            let contributors = d
                .revisions
                .iter()
                .filter(|r| r.files.iter().any(|f| result.output.contains(f)))
                .map(|r| &r.node)
                .collect::<BTreeSet<_>>();
            let owners = w
                .plan
                .nodes
                .iter()
                .filter(|n| {
                    if contributors.is_empty() || w.desk.is_none() {
                        n.kind == NodeKind::Implement
                    } else {
                        contributors.contains(&n.id)
                    }
                })
                .map(|n| n.id.clone())
                .collect();
            return Ok(Some(rework(
                w,
                d,
                policy,
                owners,
                format!(
                    "{} failed (exit {:?}) on {}. Consecutive identical failures: {}. Compare previous repairs and preserve all assertions.\n{}",
                    result.command,
                    result.exit,
                    d.head,
                    recurring(d),
                    result.output
                ),
            )));
        }
        if !passed(policy, d, &w.plan) {
            if self.delivery_target(&w.plan).await.is_err() {
                return Ok(Some(blocked("project_changed")));
            }
            return Ok(Some(Step::Checking));
        }
        if w.plan.nodes.iter().all(|n| {
            matches!(
                w.current(&n.id).map(|a| &a.phase),
                Some(Phase::Succeeded { .. })
            )
        }) {
            return self.review_delivery(w, d, policy).await.map(Some);
        }
        Ok(None)
    }

    pub(super) async fn advance_delivery(
        self: &Arc<Self>,
        w: &Workflow,
    ) -> Result<bool, CoreError> {
        let Some(policy) = &w.plan.delivery else {
            return Ok(false);
        };
        if w.status != Status::Active {
            return Ok(false);
        }
        let Some(step) = self.delivery_step(w, policy).await? else {
            return Ok(false);
        };
        if let Some(event) = super::coordinator::intercept(w, &step) {
            self.record_coordination(w, event).await?;
            return Ok(true);
        }
        if !matches!(step, Step::Checking) {
            self.record_workflow(&w.id, w.version, Change::Delivery { step }, None)
                .await?;
            return Ok(true);
        }
        let Some(mut d) = w.delivery.clone() else {
            return Err(invalid("delivery missing"));
        };
        let check = if w.attempts.is_empty()
            && let Some(check) = baseline::next(&w.plan, &d)
        {
            d.round = 0;
            check
        } else {
            policy
                .checks
                .iter()
                .find(|c| {
                    !d.checks
                        .iter()
                        .any(|v| v.round == d.round && v.check == **c)
                })
                .copied()
                .ok_or_else(|| invalid("check missing"))?
        };
        let mut running = self.workflow_checks.lock().await;
        if running.contains(&w.id) {
            return Ok(false);
        }
        self.record_workflow(&w.id, w.version, Change::Delivery { step }, None)
            .await?;
        running.insert(w.id.clone());
        let core = self.clone();
        let id = w.id.clone();
        let plan = w.plan.clone();
        tokio::spawn(async move {
            let mut events = core.events.subscribe();
            let verify = async {
                if check == agent_protocol::workflow::Check::Acceptance {
                    acceptance::execute(&core, &d, &plan).await
                } else {
                    verify::execute(&d, check).await
                }
            };
            tokio::pin!(verify);
            let step = loop {
                if !core.workflow(&id).await.is_ok_and(|flow| {
                    !flow.finished()
                        && flow.status != Status::Cancelling
                        && flow.desk.as_ref().is_none_or(|desk| {
                            chrono::Utc::now().timestamp_millis() < desk.deadline
                        })
                }) {
                    break None;
                }
                tokio::select! {
                    result=&mut verify=>break Some(match result{
                        Ok(mut evidence)=>{evidence.output=core.redactor.redact(&evidence.output).text; Step::Checked{evidence}},
                        Err(reason)=>blocked(reason)
                    }),
                    _=events.recv()=>{},
                    ()=tokio::time::sleep(std::time::Duration::from_secs(2))=>{}
                }
            };
            if let Some(step) = step {
                let _order = core.workflow_launch.lock().await;
                if let Ok(current) = core.workflow(&id).await
                    && !current.finished()
                    && current.status != Status::Cancelling
                {
                    let _ = core
                        .record_workflow(&id, current.version, Change::Delivery { step }, None)
                        .await;
                }
            }
            core.workflow_checks.lock().await.remove(&id);
        });
        Ok(true)
    }
}

fn rework(
    w: &Workflow,
    d: &Delivery,
    policy: &DeliveryPolicy,
    owners: BTreeSet<String>,
    feedback: String,
) -> Step {
    if owners.is_empty()
        || d.round > policy.max_reworks
        || owners.iter().any(|id| {
            w.attempts
                .get(id)
                .is_some_and(|h| h.len() >= usize::from(w.plan.max_attempts))
        })
    {
        return blocked("rework_limit");
    }
    Step::Rework {
        owners,
        feedback: super::bot::clip(&feedback, 8000),
    }
}

impl Core {
    pub(super) async fn delivery_diff(
        &self,
        id: &WorkflowId,
        head: &str,
    ) -> Result<String, CoreError> {
        let w = self.workflow(id).await?;
        let d = w
            .delivery
            .as_ref()
            .ok_or_else(|| invalid("delivery missing"))?;
        let policy = w
            .plan
            .delivery
            .as_ref()
            .ok_or_else(|| invalid("delivery missing"))?;
        if !oid(head)
            || !d
                .revisions
                .iter()
                .any(|r| r.source == head || r.result == head)
        {
            return Err(invalid("unknown revision"));
        }
        let diff = git::run(
            &git::db(d),
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                &policy.base,
                head,
                "--",
            ],
        )
        .await
        .map_err(invalid)?;
        Ok(self.redactor.redact(&diff).text)
    }
}

pub(super) fn adoptable(w: &Workflow, head: &str) -> bool {
    let (Some(policy), Some(d)) = (&w.plan.delivery, &w.delivery) else {
        return false;
    };
    w.status == Status::Completed
        && d.ready
        && d.adopted.is_none()
        && oid(head)
        && head != policy.base
        && if policy.candidates {
            d.revisions.iter().any(|r| r.source == head)
        } else {
            d.head == head && passed(policy, d, &w.plan)
        }
}

impl Core {
    /// Standalone local user command. Deliberately not an orchestrator tool.
    /// Git applies a complete patch or refuses. Never stage, reset, commit or
    /// push the user's branch. If a receipt is lost, changed paths fail closed.
    pub(super) async fn adopt_delivery(
        &self,
        id: &WorkflowId,
        version: u64,
        head: &str,
    ) -> Result<Workflow, CoreError> {
        let _adoption = self.workflow_adoption.lock().await;
        let w = self.workflow(id).await?;
        if w.delivery.as_ref().and_then(|d| d.adopted.as_deref()) == Some(head) {
            return Ok(w);
        }
        if w.version != version || !adoptable(&w, head) {
            return Err(invalid("delivery_changed"));
        }
        let policy = w
            .plan
            .delivery
            .as_ref()
            .ok_or_else(|| invalid("delivery missing"))?;
        let d = w
            .delivery
            .as_ref()
            .ok_or_else(|| invalid("delivery missing"))?;
        let path = self.delivery_target(&w.plan).await?;
        if !policy.candidates {
            evidence::verify_current(&w).await?;
            if !git::candidate(d).is_dir() {
                return Err(invalid("workspace_missing"));
            }
            git::checkout(d, &git::candidate(d), head)
                .await
                .map_err(invalid)?;
        }
        let staging_dir = tempfile::tempdir().map_err(|_| invalid("patch_unavailable"))?;
        let file = staging_dir.path().join("delivery.patch");
        let arg = file.to_str().ok_or_else(|| invalid("patch_unavailable"))?;
        git::run(
            &git::db(d),
            &[
                "diff",
                "--binary",
                "--full-index",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                &format!("--output={arg}"),
                &policy.base,
                head,
                "--",
            ],
        )
        .await
        .map_err(invalid)?;
        let project = Path::new(&path);
        git::run(
            project,
            &["apply", "--check", "--whitespace=nowarn", "--", arg],
        )
        .await
        .map_err(invalid)?;
        if self.delivery_target(&w.plan).await? != path {
            return Err(invalid("project_changed"));
        }
        if policy.source_head.is_some() {
            snapshot::check_adoption(project, &git::db(d), &policy.base, head)
                .await
                .map_err(invalid)?;
        }
        git::run(project, &["apply", "--whitespace=nowarn", "--", arg])
            .await
            .map_err(invalid)?;
        self.record_workflow(
            id,
            version,
            Change::Adopted {
                head: head.to_owned(),
            },
            None,
        )
        .await?;
        self.workflow(id).await
    }
}
