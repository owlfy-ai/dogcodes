//! Wire types for a confirmed, immutable workflow and its durable execution.
use crate::ActorRef;
use agent_domain::{
    ArtifactId, ExecutorRef, ProjectId, RunId, TargetId, TaskId, TurnId, WorkflowId,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    Browser,
    Computer,
    Phone,
}

#[path = "coordination.rs"]
mod coordination;
pub use coordination::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Schedule {
    pub first_at: String,
    pub every_minutes: u32,
    pub count: u16,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleState {
    pub next_at: Option<i64>,
    pub slot: i64,
    pub runs: u16,
    pub offsets: BTreeMap<String, u16>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Subscription {
    pub source: WorkflowId,
    pub project: ProjectId,
    pub revision: u32,
    pub node: String,
    pub condition: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upstream: Vec<Subscription>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    /// Only a local user can opt into unrestricted native worker modes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full_access: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supervision: Option<Box<Supervision>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<DeliveryPolicy>,
    pub revision: u32,
    pub project_id: ProjectId,
    pub project_version: u64,
    pub target_id: Option<TargetId>,
    pub parent_task_id: Option<TaskId>,
    pub goal: String,
    pub deliverable: String,
    /// Independent reports requested together, without an extra synthesis turn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_deliverables: Vec<String>,
    pub max_parallel: u16,
    pub max_attempts: u16,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub memories: Vec<MemoryRef>,
    /// Files the user gave the Bot with this request. Every step receives them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<agent_domain::PromptAttachment>,
}

impl Plan {
    #[must_use]
    pub fn requires_devices(&self) -> bool {
        self.nodes.iter().any(|node| !node.devices.is_empty())
            || self
                .supervision
                .as_ref()
                .is_some_and(|s| s.companions.iter().any(|c| c.plan.requires_devices()))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RouteEvidence {
    pub candidates: u16,
    pub active: u16,
    pub successes: u16,
    pub failures: u16,
    pub remaining_percent: Option<u8>,
    pub mean_cost_micros: Option<u64>,
    pub same_project: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Node {
    /// An explicit user selection survives later plan revisions and quota failures.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing: Option<RouteEvidence>,
    /// Explicit per-role device grants. Absent on old plans and ordinary coding work.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub devices: std::collections::BTreeSet<Device>,
    pub id: String,
    pub kind: NodeKind,
    /// A routing preference within a stage. Access is always derived from kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specialty: Option<Specialty>,
    pub instruction: String,
    pub executor: ExecutorRef,
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    pub permission_mode: String,
    pub access: Access,
    /// Order-only dependencies. Each requires a successful terminal result.
    #[serde(default)]
    pub after: Vec<String>,
    /// Direct predecessors whose versioned reports must be consumed.
    #[serde(default)]
    pub inputs: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Research,
    Propose,
    Evaluate,
    Plan,
    Implement,
    Test,
    Review,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Specialty {
    ProductDesign,
    UiDesign,
    TechnicalDesign,
    Frontend,
    Backend,
    Desktop,
    Mobile,
}

impl Specialty {
    #[must_use]
    pub const fn kind(self) -> NodeKind {
        match self {
            Self::ProductDesign | Self::UiDesign | Self::TechnicalDesign => NodeKind::Propose,
            Self::Frontend | Self::Backend | Self::Desktop | Self::Mobile => NodeKind::Implement,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    ReadOnly,
    /// Explicit user consent to a weaker native policy, with no-edit instructions.
    Supervised,
    Write,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub artifact_id: ArtifactId,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub node_id: String,
    pub attempt: u16,
    pub report: Report,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub turn_id: TurnId,
    pub run_id: RunId,
    pub queued_sequence: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Phase {
    Claimed,
    Created {
        task_version: u64,
        submit_fingerprint: String,
    },
    Running,
    Succeeded {
        report: Report,
    },
    Failed {
        reason: String,
        retry_at: Option<i64>,
    },
    Unknown {
        reason: String,
    },
    Cancelled,
}

impl Phase {
    #[must_use]
    pub fn requires_manual_retry(&self) -> bool {
        matches!(self, Self::Failed { reason, .. } if matches!(reason.as_str(), "user_stopped" | "resume_conflict"))
    }

    #[must_use]
    pub fn active(&self) -> bool {
        matches!(self, Self::Claimed | Self::Created { .. } | Self::Running)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    /// Exact private working tree restored for this attempt. Never the project HEAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_tree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_reset_at: Option<i64>,
    /// Keep the original identity when a later plan revision changes the executor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor: Option<ExecutorRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub number: u16,
    pub task_id: TaskId,
    pub inputs: Vec<Input>,
    pub create_fingerprint: String,
    pub phase: Phase,
    pub binding: Option<Binding>,
    pub terminal_sequence: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Paused,
    NeedsAttention,
    Cancelling,
    Cancelled,
    Completed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recovery {
    pub reason: String,
    pub retry_at: Option<i64>,
    pub count: u8,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    /// Last interrupted attempt explicitly released by the local user, by node.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub continued_after: BTreeMap<String, u16>,
    /// One additional repair for the exact round the user chose to resume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extended_round: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cancelled_by_parent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<Recovery>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_inputs: Vec<Input>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<ScheduleState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<WorkflowMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<Desk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Delivery>,
    pub id: WorkflowId,
    pub version: u64,
    pub plan: Plan,
    pub actor: ActorRef,
    pub status: Status,
    pub attempts: BTreeMap<String, Vec<Attempt>>,
    pub updated_at: i64,
}

impl Workflow {
    #[must_use]
    pub fn attempt_offset(&self, node: &str) -> u16 {
        self.clock
            .as_ref()
            .and_then(|s| s.offsets.get(node))
            .copied()
            .unwrap_or(0)
            .max(self.continued_after.get(node).copied().unwrap_or(0))
    }

    #[must_use]
    pub fn failures(&self, node: &str, started: bool) -> u16 {
        let offset = self.attempt_offset(node);
        self.attempts
            .get(node)
            .into_iter()
            .flatten()
            .rev()
            .take_while(|a| a.number > offset && !matches!(a.phase, Phase::Succeeded { .. }))
            .filter(|a| {
                a.binding.is_some() == started
                    && matches!(a.phase, Phase::Failed { .. } | Phase::Unknown { .. })
            })
            .count()
            .try_into()
            .unwrap_or(u16::MAX)
    }

    #[must_use]
    pub fn retry_available(&self, node: &str) -> bool {
        self.current(node)
            .is_some_and(|a| self.failures(node, a.binding.is_some()) < self.plan.max_attempts)
    }

    #[must_use]
    pub fn starts_used(&self) -> usize {
        self.attempts
            .iter()
            .map(|(id, history)| {
                let released = self.continued_after.get(id).copied().unwrap_or(0);
                history
                    .iter()
                    .filter(|a| a.number > released || !matches!(a.phase, Phase::Cancelled))
                    .count()
            })
            .sum()
    }

    #[must_use]
    pub fn current(&self, node: &str) -> Option<&Attempt> {
        if self
            .delivery
            .as_ref()
            .is_some_and(|d| d.pending.contains(node))
        {
            return None;
        }
        self.attempts
            .get(node)?
            .last()
            .filter(|a| a.number > self.attempt_offset(node))
    }

    #[must_use]
    pub fn finished(&self) -> bool {
        matches!(self.status, Status::Cancelled | Status::Completed)
    }

    #[must_use]
    pub fn occupied(&self) -> usize {
        self.attempts
            .values()
            .filter_map(|a| a.last())
            .filter(|a| a.phase.active())
            .count()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Control {
    Pause,
    Resume,
    Continue,
    Cancel,
    Retry { node_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemoryEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<MemoryMeta>,
    pub id: agent_domain::MemoryId,
    pub project_id: Option<ProjectId>,
    pub kind: MemoryKind,
    pub text: String,
    pub version: u64,
    pub updated_at: i64,
    pub author: ActorRef,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySource {
    Verified,
    Manual,
    Conversation,
    Inferred,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryMeta {
    pub source: MemorySource,
    pub expires_at: Option<i64>,
    pub request_id: Option<agent_domain::CommandId>,
    pub bot_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Note,
    Alias,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemoryRef {
    pub id: agent_domain::MemoryId,
    pub version: u64,
}

/// Only Core can resolve these against the confirmed project. Neither the
/// planner nor a worker report can supply executable text or a filesystem path.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    GoVerbose,
    UnittestVerbose,
    PytestVerbose,
    Acceptance,
    WebBuild,
    Flutter,
    NpmCi,
    PnpmCi,
    ElectronTsc,
    NodeModules,
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Cargo,
    Go,
    Pytest,
    Node,
    Unittest,
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiRuntime {
    Static,
    NodeStart,
    Vite,
    Next,
    Electron,
    Android,
    Ios,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeliveryPolicy {
    /// A private root commit, never a commit or a ref in the selected folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ShadowSource>,
    /// For a private worktree snapshot, the actual project commit that parents
    /// `base`. The snapshot must never become part of a published branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_head: Option<String>,
    /// Fixed by the local repository at confirmation. Old plans keep the legacy static checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_runtime: Option<UiRuntime>,
    pub base: String,
    pub candidates: bool,
    pub max_reworks: u16,
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShadowSource {
    Folder,
    Unborn,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub node: String,
    pub attempt: u16,
    pub base: String,
    pub source: String,
    pub before: String,
    pub result: String,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verification {
    /// Criterion to content hash. Image bytes stay out of events and projections.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub screenshots: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cases: String,
    pub round: u16,
    pub head: String,
    pub check: Check,
    pub definition: String,
    pub command: String,
    pub environment: String,
    pub at: i64,
    pub exit: Option<i32>,
    pub output: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TestProfile {
    pub project_id: ProjectId,
    pub account: String,
    pub dataset: String,
    pub search: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_profile: Option<TestProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adopted: Option<String>,
    pub directory: String,
    pub head: String,
    pub round: u16,
    pub revisions: Vec<Revision>,
    pub pending: std::collections::BTreeSet<String>,
    pub checks: Vec<Verification>,
    pub checking: bool,
    /// Direct repair recipients before scheduling their downstream dependants.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub rework_owners: std::collections::BTreeSet<String>,
    pub feedback: Vec<String>,
    pub issue: Option<String>,
    pub ready: bool,
}
