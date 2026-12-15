//! Persistent, version-fenced coordination. A planner can only refer to
//! capabilities already present in the user-approved plan.
use super::{ExecutorRef, TaskId, Verification};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Supervision {
    pub executor: ExecutorRef,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub criteria: Vec<Criterion>,
    pub max_turns: u16,
    pub max_minutes: u16,
    pub stall_minutes: u16,
    pub max_starts: u16,
    pub recall: bool,
    #[serde(default)]
    pub delay_minutes: u16,
    #[serde(default)]
    pub watch_pr: Option<PrTarget>,
    #[serde(default)]
    pub companions: Vec<Companion>,
    #[serde(default)]
    pub parent: Option<super::WorkflowId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Companion {
    pub id: super::WorkflowId,
    pub plan: super::Plan,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Imported {
    pub id: super::WorkflowId,
    pub head: String,
    pub summary: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrTarget {
    pub repository: String,
    pub number: u32,
    pub trigger: Trigger,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Green,
    Feedback,
    Settled,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub head: String,
    pub state: String,
    pub details: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Criterion {
    pub label: String,
    pub kind: Requirement,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Requirement {
    Behavior,
    Contract,
    Ui,
    Regression,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Desk {
    pub start_at: i64,
    pub imports: Vec<Imported>,
    pub observation: Option<Observation>,
    pub poll_at: i64,
    pub pr_verified: bool,
    pub resumed_round: Option<u16>,
    pub failures: u8,
    pub triggered: bool,
    pub leased: bool,
    pub interrupted: BTreeSet<TaskId>,
    pub deadline: i64,
    pub turns: u16,
    pub pending: Option<Wake>,
    pub history: Vec<Receipt>,
    pub seen: BTreeSet<TaskId>,
    pub stalls: BTreeMap<TaskId, u64>,
    pub attention: Option<String>,
    pub replies: Vec<String>,
    pub discarded_checks: Vec<Verification>,
    pub approved: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wake {
    pub ticket: u64,
    pub signal: Signal,
    pub at: i64,
    pub revision: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Signal {
    Triggered,
    Reports {
        tasks: BTreeMap<String, TaskId>,
    },
    Question {
        node: String,
        task: TaskId,
        serial: u16,
        text: String,
    },
    Stalled {
        node: String,
        task: TaskId,
        sequence: u64,
    },
    Failed {
        node: String,
        task: TaskId,
        reason: String,
    },
    Repair {
        owners: BTreeSet<String>,
        feedback: String,
        review: bool,
    },
    Acceptance {
        head: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub wake: Wake,
    pub decision: Directive,
    pub at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Proceed,
    Repair,
    Retry,
    AskUser,
    Accept,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directive {
    pub action: Action,
    pub summary: String,
    #[serde(default)]
    pub messages: BTreeMap<String, String>,
    #[serde(default)]
    pub owners: BTreeSet<String>,
    #[serde(default)]
    pub edits: Vec<Edit>,
    #[serde(default)]
    pub evidence: Vec<Proof>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub label: String,
    pub evidence: String,
}

/// Replace an unstarted node or insert a new node before a named unstarted
/// consumer, copying the actor, access, model and kind of an authorized node.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub id: String,
    pub template: String,
    pub before: Option<String>,
    pub inputs: Vec<String>,
    pub instruction: String,
}
