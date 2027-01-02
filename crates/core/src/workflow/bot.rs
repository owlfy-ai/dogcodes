//! Independent desktop assistants. The durable conversation is independent of any
//! provider session. Only user actions can submit or modify work.
use super::{Change, invalid};
use crate::{AppendRequest, Core, CoreError, command_identity};
use agent_domain::{CommandId, ExecutorRef, MemoryId, ProjectId, WorkflowId};
use agent_protocol::{
    ActorRef, EventEnvelope, NewEvent, StreamRef, StreamType,
    workflow::{MemoryEntry, MemoryKind, Phase, Status, Workflow},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;

// Keep only a weak handle to the current inference. No partial answer is
// persisted, replayed as chat history or inherited by a takeover.
#[derive(Clone, Default)]
pub(crate) struct BotTurn {
    // Settings, thread changes and phone approvals are exclusive. Local
    // messages can run concurrently without sharing an inference handle.
    gate: Arc<tokio::sync::RwLock<()>>,
    // Opening the editor refreshes the skill library and may initialize home
    // files. Serialize that with profile writes without occupying a chat turn.
    documents: Arc<tokio::sync::Mutex<()>>,
    requests: Arc<tokio::sync::Mutex<Requests>>,
}

#[derive(Default)]
struct Requests {
    live: Vec<Active>,
    resident: super::resident::Slot,
}

// Handles exist only in the turn that received this snapshot. A model cannot
// use user-supplied IDs to supersede another conversation or a later request.
#[derive(Default)]
struct Routing {
    natural: bool,
    anchor: Option<CommandId>,
    pending: Vec<(CommandId, String)>,
}

struct Active {
    anchor: CommandId,
    id: CommandId,
    local: bool,
    sealed: bool,
    // Once a native session starts, even a disconnected turn must not be replayed.
    direct: bool,
    project: Option<ProjectId>,
    workflow: Option<WorkflowId>,
    text: String,
    attachments: Vec<agent_domain::PromptAttachment>,
    independent: bool,
    preview: std::sync::Weak<ReplyPreview>,
    // Removing the entry drops this sender and retires the old inference.
    _cancel: tokio::sync::oneshot::Sender<()>,
}

impl Active {
    fn stream(&self, core: &Core, local: bool) -> Option<Value> {
        let preview = self.preview.upgrade()?;
        let handoff = preview.handoff.get();
        let active_tool = preview.tool.lock().expect("tool");
        let buffer = preview.text.lock().expect("reply preview");
        let (text, tool) = if let Some(name) = handoff {
            (String::new(), Some(name.as_str()))
        } else {
            let tool = if buffer.reading_project {
                Some("inspect_project")
            } else {
                active_tool.as_deref()
            };
            (buffer.snapshot(), tool)
        };
        let mut stream = json!({"requestId":preview.request_id,"revision":buffer.revision(),
              "orchestrator":preview.provider,"tool":tool,"text":core.redactor.redact(text.trim()).text});
        if local
            && self.local
            && let Some(live) = &buffer.live
        {
            stream["turnId"] = json!(live.turn);
            stream["approvals"] = json!(live.pending);
        }
        Some(stream)
    }
}

#[derive(Default)]
pub(super) struct ReplyPreview {
    request_id: String,
    provider: String,
    tool: std::sync::Mutex<Option<String>>,
    // After a tool handoff the provider may say "queued". That's an
    // acknowledgement to Core, not a user-facing reply.
    pub handoff: std::sync::OnceLock<String>,
    pub text: std::sync::Mutex<crate::commit_summary::SummaryText>,
}

impl ReplyPreview {
    pub(super) fn observed() -> Self {
        Self {
            text: std::sync::Mutex::new(crate::commit_summary::SummaryText::observed()),
            ..Default::default()
        }
    }

    pub(super) fn progress(&self, name: &str) {
        *self.tool.lock().expect("tool") = Some(name.to_owned());
        self.text.lock().expect("preview").notify();
    }
}

impl Core {
    async fn bot_state(&self, owner: Option<&str>) -> Option<BotTurn> {
        self.bot_turn
            .lock()
            .await
            .get(&owner.map(str::to_owned))
            .cloned()
    }

    // Serialize the first irreversible action with an incoming correction.
    // Once sealed, a message can only be followed up, never replaced.
    pub(super) async fn seal_bot_request(
        &self,
        owner: Option<&str>,
        id: &CommandId,
    ) -> Result<(), CoreError> {
        let turn = self
            .bot_state(owner)
            .await
            .ok_or_else(|| invalid("bot request ended"))?;
        let mut requests = turn.requests.lock().await;
        let active = requests
            .live
            .iter_mut()
            .find(|a| &a.id == id)
            .ok_or_else(|| invalid("bot request ended"))?;
        active.sealed = true;
        Ok(())
    }

    pub(super) async fn preview_reply(
        &self,
        (owner, id): (Option<&str>, &CommandId),
        provider: &str,
        context: &Value,
        direct: bool,
    ) -> Arc<ReplyPreview> {
        let preview = Arc::new(ReplyPreview {
            request_id: id.to_string(),
            provider: provider.to_owned(),
            tool: std::sync::Mutex::new(
                context["toolResults"]
                    .as_array()
                    .and_then(|calls| calls.last())
                    .and_then(|call| call["call"]["tool"].as_str())
                    .map(str::to_owned),
            ),
            ..ReplyPreview::observed()
        });
        if let Some(turn) = self.bot_state(owner).await
            && let Some(active) = turn
                .requests
                .lock()
                .await
                .live
                .iter_mut()
                .find(|a| &a.id == id)
        {
            active.direct |= direct;
            active.preview = Arc::downgrade(&preview);
        }
        preview
    }
}

const CHAT: &str = "global-bot-chat";
const SETTINGS: &str = "global-bot-profile";
// Persisted IDs in BotAvatar.tsx: the app mark (0) and fifteen dog breeds.
const LAST_BOT_AVATAR: u8 = 15;
const PAGE: usize = 48;
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Autonomy {
    Suggest,
    Collaborate,
    /// `deliver` only revealed the publish button, which always asks first.
    #[default]
    #[serde(alias = "deliver")]
    Develop,
}
impl Autonomy {
    #[allow(clippy::trivially_copy_pass_by_ref)]
    fn is_default(&self) -> bool {
        *self == Self::Develop
    }
}

/// Flat keys keep the original seven role bindings readable by newer versions.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AssignmentRole {
    Stage(agent_protocol::workflow::NodeKind),
    Specialty(agent_protocol::workflow::Specialty),
}

impl From<agent_protocol::workflow::NodeKind> for AssignmentRole {
    fn from(kind: agent_protocol::workflow::NodeKind) -> Self {
        Self::Stage(kind)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerChoice {
    pub executor: ExecutorRef,
    pub model: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)] // Independent settings in the persisted profile.
pub struct BotProfile {
    /// Missing roles are delegated to the lead. Never export installation/account bindings.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assignments: std::collections::BTreeMap<AssignmentRole, WorkerChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    /// Only a local user can opt into unrestricted native worker modes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full_access: bool,
    #[serde(default, skip_serializing_if = "super::Takeover::is_default")]
    pub takeover: super::Takeover,
    /// Index into the bundled portraits. Older profiles use the application logo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<u8>,
    pub name: String,
    pub persona: String,
    pub system_prompt: String,
    pub executor: Option<ExecutorRef>,
    pub model: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Autonomy::is_default")]
    pub autonomy: Autonomy,
    /// Share bounded project notes, never personal or directory memories.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub share_project_memory: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_skills: Vec<String>,
    pub learn: bool,
    pub recall: bool,
}

impl Default for BotProfile {
    fn default() -> Self {
        Self {
            bot_id: None,
            assignments: std::collections::BTreeMap::new(),
            full_access: false,
            avatar: None,
            name: "DogCodes".into(),
            persona: String::new(),
            system_prompt: String::new(),
            takeover: super::Takeover::default(),
            executor: None,
            model: None,
            thinking: None,
            autonomy: Autonomy::default(),
            share_project_memory: false,
            disabled_skills: vec![],
            learn: true,
            recall: true,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum BotCall {
    StartDirectory {
        request_id: CommandId,
    },
    VoiceVocabulary {},
    Runtimes {},
    Profile {},
    Home {},
    Library {},
    ExportTemplate {},
    ImportTemplate {
        profile: BotProfile,
        soul: String,
        skills: std::collections::BTreeMap<String, String>,
    },
    Save {
        version: u64,
        profile: BotProfile,
    },
    MentionResult {
        request_id: CommandId,
    },
    RespondApproval {
        request_id: CommandId,
        turn_id: agent_domain::TurnId,
        approval_id: String,
        requested_at_sequence: u64,
        option_id: String,
        answer: Option<agent_domain::QuestionAnswer>,
    },
    StopDirect {
        request_id: CommandId,
        turn_id: agent_domain::TurnId,
    },
    WaitReply {
        request_id: CommandId,
        revision: u64,
    },
    TurnIndex {
        thread: u64,
    },
    Inbox {
        before: Option<u64>,
        after: Option<u64>,
    },
    Send {
        request_id: CommandId,
        version: u64,
        project_id: Option<ProjectId>,
        workflow_id: Option<WorkflowId>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        supplement_to: Option<CommandId>,
        #[serde(default)]
        independent: bool,
        /// Copies kept by this app. Only the local user can attach files.
        #[serde(default)]
        attachments: Vec<agent_domain::PromptAttachment>,
    },
    Instruct {
        id: WorkflowId,
        version: u64,
        node_id: String,
        text: String,
        request_id: CommandId,
    },
    ResumeChat {
        request_id: CommandId,
        thread: u64,
    },
    Reset {
        request_id: CommandId,
    },
}

pub(super) fn fingerprint(data: &Value) -> String {
    hex::encode(Sha256::digest(data.to_string().as_bytes()))
}

pub(super) fn desktop_only(plan: &agent_protocol::workflow::Plan) -> bool {
    use agent_protocol::workflow::Requirement;
    // Acceptance also covers ordinary test cases without UI interaction.
    plan.full_access
        || plan.requires_devices()
        || plan
            .delivery
            .as_ref()
            .is_some_and(|d| d.ui_runtime.is_some())
        || plan.supervision.as_ref().is_some_and(|s| {
            s.criteria
                .iter()
                .any(|item| matches!(item.kind, Requirement::Ui | Requirement::Explore))
                || s.companions.iter().any(|c| desktop_only(&c.plan))
        })
}

fn scoped(key: &str, owner: Option<&str>) -> String {
    owner.map_or_else(|| key.to_owned(), |id| format!("{key}:{id}"))
}

/// The public identity shown in local and paired computer menus.
#[derive(Serialize, Deserialize, Debug)]
pub struct BotListing {
    id: Option<String>,
    name: String,
    avatar: Option<u8>,
}

// A LAN mention is an isolated question. Only the host chooses the Bot's
// configuration, and a caller cannot use it as a general workflow RPC.
struct BotOrigin {
    actor: ActorRef,
    lan: bool,
}

impl Core {
    pub async fn bot_directory(&self) -> Result<Vec<BotListing>, CoreError> {
        let default = self.bot_profile(None).await?.1;
        let mut rows = vec![BotListing {
            id: None,
            name: default.name,
            avatar: default.avatar,
        }];
        rows.extend(
            self.repository
                .bot_names()
                .await?
                .into_iter()
                .map(|(id, name, avatar)| BotListing {
                    id: Some(id),
                    name,
                    avatar,
                }),
        );
        Ok(rows)
    }

    async fn paired_bot_event(
        &self,
        owner: Option<&str>,
        actor: &ActorRef,
        request: &CommandId,
        kind: &str,
    ) -> Result<Option<EventEnvelope>, CoreError> {
        if !matches!(actor, ActorRef::PairedDevice(_)) {
            return Err(invalid("paired device required"));
        }
        self.bot_request_event(owner, actor, request, kind).await
    }

    pub(super) async fn bot_request_event(
        &self,
        owner: Option<&str>,
        actor: &ActorRef,
        request: &CommandId,
        kind: &str,
    ) -> Result<Option<EventEnvelope>, CoreError> {
        let key = scoped(&format!("bot:{kind}:{request}"), owner);
        let Some(receipt) = self.repository.command_ack(&key).await? else {
            return Ok(None);
        };
        let seq = receipt
            .first_sequence
            .ok_or_else(|| invalid("event unavailable"))?;
        let expected = if kind == "reply" {
            "bot.reply"
        } else {
            "bot.user"
        };
        let event = self
            .repository
            .sync_events(seq.saturating_sub(1), 1)
            .await?
            .into_iter()
            .next()
            .filter(|e| {
                e.sequence == seq
                    && e.event_type == expected
                    && e.stream.stream_id == scoped(CHAT, owner)
                    && (e.payload["author"] == json!(actor)
                        || (*actor == ActorRef::LocalUser && e.payload.get("author").is_none()))
                    && e.payload["requestId"] == json!(request)
            })
            .ok_or_else(|| invalid("event unavailable"))?;
        Ok(Some(event))
    }

    pub async fn ask_lan_bot(
        self: &Arc<Self>,
        actor: ActorRef,
        bot_id: Option<String>,
        request_id: CommandId,
        text: String,
    ) -> Result<(), CoreError> {
        if !matches!(actor, ActorRef::PairedDevice(_))
            || bot_id
                .as_deref()
                .is_some_and(|id| !uuid::Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id))
        {
            return Err(invalid("invalid LAN bot request"));
        }
        let version = self.bot_profile(bot_id.as_deref()).await?.0;
        if version == 0 && bot_id.is_some() {
            return Err(invalid("unknown bot"));
        }
        self.bot_request(
            bot_id,
            BotCall::Send {
                request_id,
                version,
                text,
                attachments: vec![],
                supplement_to: None,
                independent: false,
                project_id: None,
                workflow_id: None,
            },
            BotOrigin { actor, lan: true },
        )
        .await?;
        Ok(())
    }

    /// Fetch only this device's exchange. None denotes an outstanding reply.
    pub async fn lan_bot_result(
        &self,
        actor: &ActorRef,
        owner: Option<&str>,
        request: &CommandId,
    ) -> Result<(String, Option<String>), CoreError> {
        let user = self
            .paired_bot_event(owner, actor, request, "send")
            .await?
            .filter(|e| e.payload["lan"] == true)
            .ok_or_else(|| invalid("unknown question"))?;
        // The sender holds this lock until its durable reply is appended.
        // After a host restart there is no worker, so don't poll forever.
        let active = self
            .bot_turn
            .lock()
            .await
            .get(&owner.map(str::to_owned))
            .is_some_and(|turn| turn.gate.try_write().is_err());
        let reply = self
            .paired_bot_event(owner, actor, request, "reply")
            .await?;
        if reply.is_none() && !active {
            return Ok((
                user.payload["text"].as_str().unwrap_or_default().to_owned(),
                Some(String::new()),
            ));
        }
        Ok((
            user.payload["text"].as_str().unwrap_or_default().to_owned(),
            reply.map(|e| {
                e.payload["response"]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            }),
        ))
    }
}

impl Core {
    // A phone can approve only the exact answer addressed to its authenticated
    // device. Never accept a client-constructed write plan or a desktop grant.
    pub(super) async fn phone_proposal(
        &self,
        owner: Option<&str>,
        actor: ActorRef,
        request: &CommandId,
        confirm: Option<&str>,
    ) -> Result<Value, CoreError> {
        use agent_protocol::workflow::{Access, Plan};
        let Some(ev) = self
            .paired_bot_event(owner, &actor, request, "reply")
            .await?
        else {
            if confirm.is_some() {
                return Err(invalid("unknown reply"));
            }
            return Ok(json!({"pending":true}));
        };
        let answer = &ev.payload["response"];
        let Some(dispatch) = answer.get("dispatch") else {
            return Ok(
                json!({"text":answer["text"],"error":answer["error"],"saved":answer["saved"].is_object(),"decision":answer["decision"].is_object()}),
            );
        };
        let id: WorkflowId = serde_json::from_value(dispatch["id"].clone())
            .map_err(|_| invalid("invalid proposal"))?;
        let plan: Plan = serde_json::from_value(dispatch["plan"].clone())
            .map_err(|_| invalid("invalid proposal"))?;
        if plan.bot_id.as_deref() != owner {
            return Err(invalid("wrong scope"));
        }
        if self.repository.workflow(&id).await?.is_some() {
            return Ok(json!({"started":id}));
        }
        // Profile updates and resets cannot race a phone confirmation.
        let lock = self
            .bot_turn
            .lock()
            .await
            .entry(owner.map(str::to_owned))
            .or_default()
            .gate
            .clone();
        let _guard = lock.write().await;
        let mut cursor = ev.sequence;
        loop {
            let page = self
                .repository
                .bot_events(owner, false, None, Some(cursor), PAGE)
                .await?;
            if page
                .iter()
                .any(|event| matches!(event.event_type.as_str(), "bot.reset" | "bot.user"))
            {
                return Err(invalid("proposal expired"));
            }
            if page.len() < PAGE {
                break;
            }
            cursor = page
                .iter()
                .map(|e| e.sequence)
                .max()
                .filter(|n| *n > cursor)
                .ok_or_else(|| invalid("invalid chat cursor"))?;
        }
        let pinned = fingerprint(&ev.payload);
        let expired = chrono::Utc::now()
            .timestamp_millis()
            .saturating_sub(ev.recorded_at.timestamp_millis())
            > 30 * 60 * 1000;
        let (version, _) = self.bot_profile(owner).await?;
        if expired || ev.payload["profileVersion"] != version {
            return Err(invalid("proposal expired"));
        }
        let projects = self.repository.bootstrap().await?.projects;
        let mut cards = vec![];
        let mut writes = false;
        for task in std::iter::once(&plan).chain(
            plan.supervision
                .iter()
                .flat_map(|s| s.companions.iter().map(|c| &c.plan)),
        ) {
            let project = projects
                .iter()
                .find(|p| {
                    p.project_id == task.project_id
                        && p.target_id == task.target_id
                        && p.stream_version == task.project_version
                })
                .ok_or_else(|| invalid("project changed"))?;
            let steps = task
                .nodes
                .iter()
                .map(|n| {
                    json!({
                        "provider":n.executor.provider_id,"kind":n.kind,"instruction":n.instruction,
                        "access":n.access,"inputs":n.inputs,"id":n.id
                    })
                })
                .collect::<Vec<_>>();
            let can_edit = task.nodes.iter().any(|n| n.access != Access::ReadOnly);
            writes |= can_edit;
            cards.push(json!({
                "name":project.display_name,"path":project.path,"target":project.target_id,
                "goal":task.goal,"steps":steps,"isolated":task.delivery.is_some(),"writes":can_edit,
                "checks":task.delivery.as_ref().map(|d|&d.checks)
            }));
        }
        if let Some(token) = confirm {
            if token != pinned || desktop_only(&plan) {
                return Err(invalid("desktop or current proposal required"));
            }
            self.start_confirmed(&id, actor, plan).await?;
            return Ok(json!({"started":id}));
        }
        Ok(
            json!({"projects":cards,"writes":writes,"schedule":plan.schedule,"desktop":desktop_only(&plan),"token":(!desktop_only(&plan)).then_some(pinned)}),
        )
    }

    pub(super) async fn bot_profile(
        &self,
        owner: Option<&str>,
    ) -> Result<(u64, BotProfile), CoreError> {
        let Some(e) = self
            .repository
            .bot_events(owner, true, None, None, 1)
            .await?
            .pop()
        else {
            return Ok((
                0,
                BotProfile {
                    bot_id: owner.map(str::to_owned),
                    ..Default::default()
                },
            ));
        };
        // A legacy selection never grants blanket access to other providers.
        // Already approved jobs keep their original policy in the plan.
        let mut payload = e.payload;
        if let Some(row) = payload.as_object_mut() {
            row.remove("backupExecutor");
        }
        Ok((
            e.stream_version,
            serde_json::from_value(payload).map_err(|_| invalid("invalid bot configuration"))?,
        ))
    }

    // A reset starts a new conversation. Returning to a previous one appends a
    // marker pointing at its original reset (0 = the pre-reset conversation).
    // Skip intervening conversations even when they span many inbox pages.
    async fn chat_context(&self, owner: Option<&str>) -> Result<Vec<EventEnvelope>, CoreError> {
        let mut segments = self.repository.bot_chat_segments(owner).await?;
        segments.push((0, 0));
        let current = segments[0].1;
        let mut messages = Vec::new();
        let mut end = None;
        for (start, thread) in segments {
            if thread == current {
                let mut before = end;
                while messages.len() < 160 {
                    let page = self
                        .repository
                        .bot_events(owner, false, before, None, 160)
                        .await?;
                    let Some(last) = page.last() else { break };
                    before = Some(last.sequence);
                    let done = last.sequence <= start || page.len() < 160;
                    messages.extend(
                        page.into_iter()
                            .take_while(|e| e.sequence > start)
                            .filter(|e| matches!(e.event_type.as_str(), "bot.user" | "bot.reply"))
                            .take(160 - messages.len()),
                    );
                    if done {
                        break;
                    }
                }
            }
            if messages.len() >= 160 || start == current {
                break;
            }
            end = Some(start);
        }
        Ok(messages)
    }

    pub(super) async fn append_bot(
        &self,
        owner: Option<&str>,
        event: &str,
        key: String,
        payload: Value,
        version: Option<u64>,
    ) -> Result<bool, CoreError> {
        let stream = StreamRef {
            stream_type: StreamType::System,
            stream_id: scoped(if version.is_some() { SETTINGS } else { CHAT }, owner),
        };
        let result = self
            .repository
            .append(AppendRequest {
                request_fingerprint: Some(fingerprint(&payload)),
                command_id: CommandId::new(),
                idempotency_key: scoped(&key, owner),
                expected_stream_version: version,
                artifacts: vec![],
                events: vec![NewEvent::hub(stream, event, payload)],
            })
            .await?;
        self.publish(&result.events);
        Ok(!result.duplicate)
    }

    /// Start the plan of a reply that was just stored, while its turn is held.
    async fn start_reply(
        self: &Arc<Self>,
        owner: Option<&str>,
        request_id: &CommandId,
        dispatch: &Value,
    ) -> Result<(), CoreError> {
        if dispatch["directory"].is_object() {
            self.start_directory(owner, ActorRef::LocalUser, request_id.clone())
                .await?;
            return Ok(());
        }
        let proposal = |_| invalid("invalid proposal");
        let id: WorkflowId = serde_json::from_value(dispatch["id"].clone()).map_err(proposal)?;
        let plan = serde_json::from_value(dispatch["plan"].clone()).map_err(proposal)?;
        self.start_workflow(&id, ActorRef::LocalUser, plan).await?;
        Ok(())
    }

    async fn start_directory(
        self: &Arc<Self>,
        owner: Option<&str>,
        actor: ActorRef,
        request_id: CommandId,
    ) -> Result<Value, CoreError> {
        use agent_protocol::{
            CommandEnvelope, CoreCommand, ProjectSummary, RegisterProject, workflow::Plan,
        };
        if actor != ActorRef::LocalUser {
            return Err(invalid("desktop confirmation required"));
        }
        // Accept only a reference to the last immutable local reply. No
        // client-supplied path, project, command or plan is authoritative.
        let (version, _) = self.bot_profile(owner).await?;
        let reply = self
            .repository
            .bot_events(owner, false, None, None, 160)
            .await?
            .into_iter()
            .find(|e| {
                matches!(
                    e.event_type.as_str(),
                    "bot.reply" | "bot.reset" | "bot.user"
                )
            })
            .filter(|e| {
                e.event_type == "bot.reply"
                    && e.payload["requestId"] == json!(request_id)
                    && e.payload["author"] == json!(actor)
                    && e.payload["profileVersion"] == version
                    && chrono::Utc::now().signed_duration_since(e.recorded_at)
                        < chrono::Duration::minutes(30)
            })
            .ok_or_else(|| invalid("proposal expired"))?;
        let dispatch = &reply.payload["response"]["dispatch"];
        let directory: ProjectSummary = serde_json::from_value(dispatch["directory"].clone())
            .map_err(|_| invalid("invalid directory"))?;
        let plan: Plan = serde_json::from_value(dispatch["plan"].clone())
            .map_err(|_| invalid("invalid proposal"))?;
        let id: WorkflowId = serde_json::from_value(dispatch["id"].clone())
            .map_err(|_| invalid("invalid proposal"))?;
        if plan.bot_id.as_deref() != owner
            || plan.project_id != directory.project_id
            || plan.target_id.is_some()
            || super::folders::resolve(&directory.path).as_deref()
                != Some(std::path::Path::new(&directory.path))
        {
            return Err(invalid("project changed"));
        }
        let projects = self.repository.bootstrap().await?.projects;
        if let Some(existing) = projects.iter().find(|p| {
            p.project_id == directory.project_id
                || (p.target_id.is_none()
                    && std::path::Path::new(&p.path).canonicalize().ok().as_deref()
                        == Some(std::path::Path::new(&directory.path)))
        }) {
            if existing.project_id != directory.project_id
                || existing.path != directory.path
                || existing.stream_version != plan.project_version
            {
                return Err(invalid("project changed"));
            }
        } else {
            self.execute(CommandEnvelope::local(CoreCommand::RegisterProject(
                RegisterProject {
                    project_id: directory.project_id,
                    display_name: directory.display_name,
                    path: directory.path,
                    target_id: None,
                    additional_directories: vec![],
                },
            )))
            .await?;
        }
        Ok(json!(self.start_confirmed(&id, actor, plan).await?))
    }

    pub(super) async fn bot_call(
        self: &Arc<Self>,
        bot_id: Option<String>,
        request: BotCall,
        actor: ActorRef,
    ) -> Result<Value, CoreError> {
        self.bot_request(bot_id, request, BotOrigin { actor, lan: false })
            .await
    }

    async fn bot_request(
        self: &Arc<Self>,
        bot_id: Option<String>,
        request: BotCall,
        origin: BotOrigin,
    ) -> Result<Value, CoreError> {
        let actor = &origin.actor;
        let owner = bot_id.as_deref();
        let state = self
            .bot_turn
            .lock()
            .await
            .entry(bot_id.clone())
            .or_default()
            .clone();
        let turn = state.gate;
        let mut template = None;
        let request = match request {
            BotCall::ImportTemplate {
                profile,
                soul,
                skills,
            } => {
                if owner.is_none() || profile.full_access || profile.share_project_memory {
                    return Err(invalid("new local Bot required"));
                }
                template = Some((soul, skills));
                BotCall::Save {
                    version: 0,
                    profile,
                }
            }
            other => other,
        };
        match request {
            BotCall::ImportTemplate { .. } => unreachable!(),
            BotCall::ExportTemplate {} | BotCall::Library {} | BotCall::Home {} => {
                let _documents = state.documents.lock().await;
                let (_, profile) = self.bot_profile(owner).await?;
                let home = self.bot_home(&profile).await?;
                if matches!(request, BotCall::Home {}) {
                    return Ok(
                        json!({"folder":home.folder,"documents":home.docs.keys().collect::<Vec<_>>()}),
                    );
                }
                if matches!(request, BotCall::Library {}) {
                    return Ok(json!({"skills":home.skills,"limited":home.limited}));
                }
                if home.limited {
                    return Err(invalid("Bot document capacity exceeded"));
                }
                Ok(home.template(&profile))
            }
            BotCall::StartDirectory { request_id } => {
                let _guard = turn.try_write().map_err(|_| invalid("bot busy"))?;
                Box::pin(self.start_directory(owner, origin.actor, request_id)).await
            }
            BotCall::Runtimes {} => {
                let choices = self.orchestrator_candidates().await?;
                Ok(
                    json!({"automatic":super::runtime::automatic(&choices),"choices":choices,"workers":self.available_execution_candidates().await?}),
                )
            }
            BotCall::VoiceVocabulary {} => Ok(json!(self.voice_vocabulary(owner).await)),
            BotCall::Profile {} => {
                let (version, profile) = self.bot_profile(owner).await?;
                Ok(json!({"version":version,"profile":profile}))
            }
            BotCall::Save {
                version,
                mut profile,
            } => {
                profile.bot_id = bot_id.clone();
                let _documents = state.documents.lock().await;
                let _guard = turn.try_write().map_err(|_| {
                    if state
                        .requests
                        .try_lock()
                        .is_ok_and(|r| r.live.iter().any(|a| !a.sealed))
                    {
                        invalid("bot replying")
                    } else {
                        invalid("bot busy")
                    }
                })?;
                state.requests.lock().await.resident.clear();
                if profile.avatar.is_some_and(|id| id > LAST_BOT_AVATAR)
                    || profile.disabled_skills.len() > 256
                    || profile.disabled_skills.iter().any(|n| {
                        !super::home::valid_skill(n) || self.redactor.redact(n).finding_count() > 0
                    })
                    || profile.name.trim().is_empty()
                    || profile.name.len() > 120
                    || profile.persona.len() > 2048
                    || profile.system_prompt.len() > 8192
                    || profile.model.as_ref().is_some_and(|id| {
                        id.len() > 256 || id.trim().is_empty() || profile.executor.is_none()
                    })
                    || [&profile.name, &profile.persona, &profile.system_prompt]
                        .iter()
                        .any(|s| self.redactor.redact(s).finding_count() > 0)
                {
                    return Err(invalid("invalid or sensitive bot profile"));
                }
                if profile
                    .thinking
                    .as_ref()
                    .is_some_and(|v| v.is_empty() || v.len() > 128 || profile.model.is_none())
                {
                    return Err(invalid("invalid Bot reasoning effort"));
                }
                if profile.executor.is_some() {
                    super::runtime::OrchestratorRuntime::resolve(self, &profile).await?;
                }
                for choice in profile.assignments.values() {
                    self.require_available_executor(&choice.executor)
                        .await
                        .map_err(|_| invalid("worker model or effort unavailable"))?;
                    self.validate_worker_choice(
                        &choice.executor,
                        choice.model.as_deref(),
                        choice.thinking.as_deref(),
                    )
                    .await
                    .map_err(|_| invalid("worker model or effort unavailable"))?;
                }
                if let Some((soul, skills)) = template {
                    if self.bot_profile(owner).await?.0 != 0 {
                        return Err(invalid("existing Bot"));
                    }
                    self.install_bot_template(
                        owner.ok_or_else(|| invalid("new Bot required"))?.into(),
                        soul,
                        skills,
                    )
                    .await?;
                }
                let payload = json!(profile);
                self.append_bot(
                    owner,
                    "bot.profile",
                    format!("bot:profile:{version}:{}", fingerprint(&payload)),
                    payload,
                    Some(version),
                )
                .await?;
                let (version, profile) = self.bot_profile(owner).await?;
                // The DB revision is already committed. A transient disk error
                // must not cause the client to repeat the save.
                let _ = self.bot_home(&profile).await;
                Ok(json!({"version":version,"profile":profile}))
            }
            BotCall::MentionResult { request_id } => {
                if *actor != ActorRef::LocalUser || origin.lan {
                    return Err(invalid("local Bot exchange required"));
                }
                let question = self
                    .bot_request_event(owner, actor, &request_id, "send")
                    .await?
                    .ok_or_else(|| invalid("unknown question"))?;
                // Sample this request before reading its durable reply. Other
                // active turns on the same Bot do not imply this one is running.
                let (pending, stream) = {
                    let requests = state.requests.lock().await;
                    let active = requests.live.iter().find(|a| a.local && a.id == request_id);
                    (active.is_some(), active.and_then(|a| a.stream(self, false)))
                };
                let reply = self
                    .bot_request_event(owner, actor, &request_id, "reply")
                    .await?;
                let response = reply.as_ref().map(|e| &e.payload["response"]);
                let segments = self.repository.bot_chat_segments(owner).await?;
                let index = segments.partition_point(|(start, _)| *start > question.sequence);
                Ok(json!({
                    "question": question.payload["text"],
                    "sequence": question.sequence,
                    "sent": question.occurred_at,
                    "thread": segments.get(index).map_or(0, |s| s.1),
                    "pending": pending && reply.is_none(),
                    "stream": stream,
                    "response": response.map(|r| json!({
                        "text":r["text"], "error":r["error"], "orchestrator":r["orchestrator"],
                        "reason":r["reason"], "agent":r["agent"], "model":r["model"],
                        "action": r["dispatch"].is_object() || r["decision"].is_object()
                            || r["remoteTask"].is_object() || r["memoryChange"].is_object()
                            || r["saved"].is_object() || r["started"].is_string()
                    }))
                }))
            }
            BotCall::RespondApproval {
                ref request_id,
                ref turn_id,
                ..
            }
            | BotCall::StopDirect {
                ref request_id,
                ref turn_id,
            } => {
                if origin.lan || actor != &ActorRef::LocalUser {
                    return Err(invalid("local interaction required"));
                }
                let ended = || invalid("bot interaction expired");
                let tx = {
                    let requests = state.requests.lock().await;
                    let preview = requests
                        .live
                        .iter()
                        .find(|a| a.local && !a.sealed && a.id == *request_id)
                        .and_then(|a| a.preview.upgrade())
                        .ok_or_else(ended)?;
                    let buffer = preview.text.lock().expect("reply preview");
                    buffer
                        .live
                        .as_ref()
                        .filter(|live| live.turn == *turn_id)
                        .ok_or_else(ended)?
                        .tx
                        .clone()
                };
                let turn = turn_id.clone();
                let decision = match request {
                    BotCall::RespondApproval {
                        approval_id,
                        requested_at_sequence,
                        option_id,
                        answer,
                        ..
                    } => Some(crate::interaction::Decision {
                        id: approval_id,
                        sequence: requested_at_sequence,
                        option: option_id,
                        answer,
                    }),
                    _ => None,
                };
                let (receipt, response) = tokio::sync::oneshot::channel();
                tx.try_send(crate::interaction::Control {
                    turn,
                    decision,
                    receipt,
                })
                .map_err(|_| ended())?;
                if !response.await.unwrap_or(false) {
                    return Err(ended());
                }
                Ok(Value::Null)
            }
            BotCall::WaitReply {
                request_id,
                revision,
            } => {
                let watch = state
                    .requests
                    .lock()
                    .await
                    .live
                    .iter()
                    .find(|a| a.id == request_id)
                    .and_then(|a| a.preview.upgrade())
                    .and_then(|p| p.text.lock().expect("reply preview").subscribe());
                if let Some(mut watch) = watch {
                    let _ = tokio::time::timeout(
                        std::time::Duration::from_millis(850),
                        watch.wait_for(|v| *v != revision),
                    )
                    .await;
                }
                Ok(Value::Null)
            }
            BotCall::TurnIndex { thread } => {
                if actor != &ActorRef::LocalUser || origin.lan {
                    return Err(invalid("local bot history required"));
                }
                Ok(Value::Array(
                    self.repository.bot_turn_index(owner, thread).await?,
                ))
            }
            BotCall::Inbox { before, after } => {
                // First load and scrollback read newest first. Incremental reads
                // take the oldest unseen page to avoid gaps during a burst.
                // Sample before reading events so a reply committed during
                // the read never looks like an interrupted turn.
                let (pending, active, streams) = {
                    let requests = state.requests.lock().await;
                    let active = requests
                        .live
                        .iter()
                        .filter(|a| a.local && !a.sealed)
                        .map(|a| &a.id)
                        .collect::<Vec<_>>();
                    let streams = if before.is_none() {
                        requests
                            .live
                            .iter()
                            .filter_map(|a| {
                                a.stream(self, !origin.lan && actor == &ActorRef::LocalUser)
                            })
                            .collect()
                    } else {
                        Vec::<Value>::new()
                    };
                    (!requests.live.is_empty(), json!(active), streams)
                };
                let after = after.filter(|&n| n > 0);
                if before.is_some() && after.is_some() {
                    return Err(invalid("ambiguous bot cursor"));
                }
                let mut events = self
                    .repository
                    .bot_events(owner, false, before, after, PAGE + 1)
                    .await?;
                let more = events.len() > PAGE;
                events.truncate(PAGE);
                if after.is_some() {
                    events.reverse();
                }
                let cursor = events.first().map_or(after.unwrap_or(0), |e| e.sequence);
                let segments = if events.is_empty() {
                    vec![]
                } else {
                    self.repository.bot_chat_segments(owner).await?
                };
                let mut items = vec![];
                let mut remaining = 12;
                for event in events {
                    let index = segments.partition_point(|(start, _)| *start > event.sequence);
                    let mut item = feed_item(event);
                    item["thread"] = json!(segments.get(index).map_or(0, |s| s.1));
                    if remaining > 0
                        && item["data"]["result"] == "succeeded"
                        && let Some(id) = item["data"]["workflowId"]
                            .as_str()
                            .and_then(|s| WorkflowId::parse(s).ok())
                        && let Some(node) = item["data"]["node"].as_str()
                        && let Some(number) = item["data"]["attempt"]
                            .as_u64()
                            .and_then(|n| u16::try_from(n).ok())
                        && let Ok(report) = self.workflow_report(&id, node, number).await
                    {
                        item["data"]["excerpt"] = json!(clip(&report, 400));
                        remaining -= 1;
                    }
                    items.push(item);
                }
                let mut page = json!({"cursor":cursor,"pending":pending,"items":items,"more":more});
                if before.is_none() {
                    page["activeRequests"] = active;
                    if let Some(latest) = streams.last() {
                        page["stream"] = latest.clone();
                        if streams.len() > 1 {
                            page["streams"] = Value::Array(streams);
                        }
                    }
                }
                // A busy background job can fill the first page. Hydrate the
                // active chat separately without moving the scrollback cursor.
                let thread = segments.first().map_or(0, |s| s.1);
                if before.is_none()
                    && after.is_none()
                    && more
                    && !items.iter().any(|item| {
                        item["thread"] == thread
                            && (item["event"] == "bot.user"
                                || (item["event"] == "bot.reset" && item["sequence"] == thread))
                    })
                {
                    let mut context = vec![];
                    for event in self
                        .chat_context(owner)
                        .await?
                        .into_iter()
                        .filter(|e| e.sequence <= cursor)
                        .take(24)
                    {
                        let mut item = feed_item(event);
                        item["thread"] = json!(thread);
                        context.push(item);
                    }
                    page["context"] = json!(context);
                }
                Ok(page)
            }
            BotCall::ResumeChat { request_id, thread } => {
                let _guard = turn.try_write().map_err(|_| invalid("bot busy"))?;
                state.requests.lock().await.resident.clear();
                if thread != 0
                    && !self
                        .repository
                        .bot_chat_segments(owner)
                        .await?
                        .contains(&(thread, thread))
                {
                    return Err(invalid("unknown conversation"));
                }
                self.append_bot(
                    owner,
                    "bot.reset",
                    format!("bot:resume:{request_id}"),
                    json!({"resume":thread}),
                    None,
                )
                .await?;
                Ok(Value::Null)
            }
            BotCall::Reset { request_id } => {
                let _guard = turn.try_write().map_err(|_| invalid("bot busy"))?;
                state.requests.lock().await.resident.clear();
                self.append_bot(
                    owner,
                    "bot.reset",
                    format!("bot:reset:{request_id}"),
                    json!({}),
                    None,
                )
                .await?;
                Ok(Value::Null)
            }
            BotCall::Send {
                request_id,
                version,
                project_id,
                workflow_id,
                text,
                mut attachments,
                supplement_to,
                mut independent,
            } => {
                let local = actor == &ActorRef::LocalUser && !origin.lan;
                if (!local && (independent || supplement_to.is_some()))
                    || (independent && (supplement_to.is_some() || workflow_id.is_some()))
                {
                    return Err(invalid("invalid bot message scope"));
                }
                let mut text = text.trim().to_owned();
                if attachments.is_empty() || !text.is_empty() {
                    self.check_bot_text(&text)?;
                }
                if !attachments.is_empty() && (actor != &ActorRef::LocalUser || origin.lan) {
                    return Err(invalid("local attachments required"));
                }
                let mut payload = json!({"requestId":request_id,"version":version,"projectId":project_id,"workflowId":workflow_id,"text":text});
                if !attachments.is_empty() {
                    payload["attachments"] = json!(attachments);
                }
                if origin.lan {
                    payload["lan"] = json!(true);
                }
                if actor != &ActorRef::LocalUser {
                    payload["author"] = json!(actor);
                }
                if let Some(target) = &supplement_to {
                    payload["supplementTo"] = json!(target);
                }
                if independent {
                    payload["independent"] = json!(true);
                }
                let key = format!("bot:send:{request_id}");
                if let Some(ack) = self.repository.command_ack(&scoped(&key, owner)).await? {
                    command_identity::verify(&ack, &fingerprint(&payload))?;
                    return Ok(json!({"requestId":request_id}));
                }
                super::attachments::validate(&attachments).await?;
                let guard = turn.try_read_owned().map_err(|_| invalid("bot busy"))?;
                let mut requests = state.requests.lock().await;
                if let Some(ack) = self.repository.command_ack(&scoped(&key, owner)).await? {
                    command_identity::verify(&ack, &fingerprint(&payload))?;
                    return Ok(json!({"requestId":request_id}));
                }
                if requests.live.iter().any(|a| !local || !a.local) {
                    return Err(invalid("bot busy"));
                }
                let natural = local && !independent && supplement_to.is_none();
                let mut routing = Routing {
                    natural,
                    ..Default::default()
                };
                if natural {
                    routing.pending = requests
                        .live
                        .iter()
                        .filter(|a| {
                            a.local
                                && !a.sealed
                                && a.project == project_id
                                && a.workflow == workflow_id
                        })
                        .map(|a| (a.id.clone(), clip(&a.text, 480)))
                        .collect();
                }
                if let Some(target) = &supplement_to {
                    let prior = requests
                        .live
                        .iter()
                        .find(|a| {
                            a.id == *target
                                && !a.direct
                                && !a.sealed
                                && a.project == project_id
                                && a.workflow == workflow_id
                        })
                        .ok_or_else(|| invalid("bot request ended"))?;
                    text = format!("{}\n\n[用户补充，以最新说明为准]\n{}", prior.text, text);
                    self.check_bot_text(&text)?;
                    let mut files = prior.attachments.clone();
                    files.append(&mut attachments);
                    super::attachments::validate(&files).await?;
                    attachments = files;
                    routing.anchor = Some(prior.anchor.clone());
                    independent = prior.independent;
                } else if !requests.live.is_empty() {
                    independent = true;
                }
                let (current, profile) = self.bot_profile(owner).await?;
                if version != current || (current == 0 && owner.is_some()) {
                    return Err(CoreError::Conflict("bot profile changed".into()));
                }
                if let Some(id) = &project_id
                    && !self.repository.bootstrap().await?.projects.iter().any(|p| {
                        &p.project_id == id && p.display_name != agent_domain::SCRATCH_PROJECT_NAME
                    })
                {
                    return Err(invalid("bot project unavailable"));
                }
                let workflow = if let Some(id) = workflow_id {
                    let w = self.workflow(&id).await?;
                    if w.plan.bot_id != bot_id {
                        return Err(invalid("bot task mismatch"));
                    }
                    if Some(&w.plan.project_id) != project_id.as_ref() {
                        return Err(invalid("bot project mismatch"));
                    }
                    Some(w)
                } else {
                    None
                };
                if self
                    .append_bot(owner, "bot.user", key, payload, None)
                    .await?
                {
                    // Accept the new text durably before invalidating a previous
                    // inference. Never cancel an already dispatched workflow.
                    if let Some(target) = &supplement_to {
                        requests.live.retain(|a| a.id != *target);
                    }
                    if !local || independent || supplement_to.is_some() || !requests.live.is_empty()
                    {
                        requests.resident.clear();
                        requests.resident = super::resident::Slot::default();
                    }
                    let resident = (local && !independent && requests.live.is_empty())
                        .then(|| requests.resident.clone());
                    let (cancel, cancelled) = tokio::sync::oneshot::channel();
                    requests.live.push(Active {
                        anchor: routing.anchor.clone().unwrap_or_else(|| request_id.clone()),
                        id: request_id.clone(),
                        local,
                        sealed: false,
                        direct: false,
                        project: project_id.clone(),
                        workflow: workflow.as_ref().map(|w| w.id.clone()),
                        text: text.clone(),
                        attachments: attachments.clone(),
                        independent,
                        preview: std::sync::Weak::new(),
                        _cancel: cancel,
                    });
                    drop(requests);
                    let core = self.clone();
                    let request_id = request_id.clone();
                    tokio::spawn(async move {
                        let _guard = guard;
                        let mut cancelled = cancelled;
                        let mut resident = resident;
                        let mut merged = supplement_to;
                        let result = loop {
                            let answer = tokio::select! {
                                biased;
                                _ = &mut cancelled => return,
                                result = Box::pin(core.bot_answer(
                                    &profile,project_id.as_ref(),workflow.as_ref(),
                                    (&text, attachments.clone(), independent, resident.take(), &routing), &request_id, &origin,
                                )) => result,
                            };
                            let Ok(ref response) = answer else {
                                break answer;
                            };
                            let Some(key) = response["supplement"].as_str() else {
                                break answer;
                            };
                            let Some((_, (target, _))) = routing
                                .pending
                                .iter()
                                .enumerate()
                                .find(|(i, _)| key == format!("r{}", i + 1))
                            else {
                                break Err(invalid("invalid request handle"));
                            };
                            let update = core
                                .join_request(&state.requests, &request_id, target)
                                .await;
                            match update {
                                Ok(Some((combined, files, isolated, anchor))) => {
                                    routing.anchor = Some(anchor);
                                    merged = Some(target.clone());
                                    text = combined;
                                    attachments = files;
                                    independent = isolated;
                                    routing.pending.clear();
                                }
                                Ok(None) => {
                                    break Ok(
                                        json!({"routed":{"action":"supplement","requestId":target},"orchestrator":response["orchestrator"],"planningTools":response["planningTools"]}),
                                    );
                                }
                                Err(_) => break Ok(json!({"error":"workflow_changed"})),
                            }
                        };
                        // The gate here also fences an inference that finishes
                        // in the same instant as its replacement is accepted.
                        let mut requests = state.requests.lock().await;
                        let Some(index) = requests.live.iter().position(|a| a.id == request_id)
                        else {
                            return;
                        };
                        requests.live[index].sealed = true;
                        let mut response = match result {
                            Ok(answer) => answer,
                            Err(_) => json!({"error":"unavailable"}),
                        };
                        // Autonomy is the local user's standing consent. Work
                        // asked for elsewhere still needs its own confirmation.
                        let start = origin.actor == ActorRef::LocalUser
                            && !origin.lan
                            && profile.autonomy == Autonomy::Develop
                            && response["dispatch"].is_object();
                        if start {
                            response["autoStart"] = json!(true);
                        }
                        let dispatch = start.then(|| response["dispatch"].clone());
                        let mut payload = json!({
                            "requestId":request_id, "author":origin.actor, "profileVersion":version,
                            "name":profile.name, "projectId":project_id, "workflowId":workflow.map(|w|w.id),
                            "response":response
                        });
                        if let Some(previous) = merged {
                            payload["supplementTo"] = json!(previous);
                        }
                        if payload["supplementTo"].is_string() || requests.live[index].text != text
                        {
                            payload["effectiveRequest"] = json!(requests.live[index].text);
                        }
                        let saved = core
                            .append_bot(
                                profile.bot_id.as_deref(),
                                "bot.reply",
                                format!("bot:reply:{request_id}"),
                                payload,
                                None,
                            )
                            .await;
                        // Directory registration requires the latest durable reply.
                        // Other starts may take time checking permissions and drivers:
                        // let unrelated messages through during that work.
                        if let (Ok(true), Some(dispatch)) = (saved, dispatch) {
                            let launch =
                                core.start_reply(profile.bot_id.as_deref(), &request_id, &dispatch);
                            if dispatch["directory"].is_object() {
                                let _ = Box::pin(launch).await;
                            } else {
                                drop(requests);
                                let _ = Box::pin(launch).await;
                                requests = state.requests.lock().await;
                            }
                        }
                        requests.live.retain(|a| a.id != request_id);
                    });
                }
                Ok(json!({"requestId":request_id}))
            }
            BotCall::Instruct {
                id,
                version,
                node_id,
                text,
                request_id,
            } => {
                self.instruct_bot_step(bot_id, id.clone(), version, node_id, text, request_id)
                    .await?;
                Ok(json!(self.workflow(&id).await?))
            }
        }
    }
    pub(super) async fn instruct_bot_step(
        &self,
        bot_id: Option<String>,
        id: WorkflowId,
        version: u64,
        node_id: String,
        text: String,
        request_id: CommandId,
    ) -> Result<(), CoreError> {
        self.check_bot_text(&text)?;
        let order = self.workflow_launch.lock().await;
        let w = self.workflow(&id).await?;
        if w.plan.bot_id != bot_id {
            return Err(invalid("bot task mismatch"));
        }
        if let Some(m) = w.messages.iter().find(|m| m.id == request_id) {
            if m.ticket.is_none() && m.node == node_id && m.text == text {
                return Ok(());
            }
            return Err(invalid("message id already used"));
        }
        if w.version != version || w.finished() || w.status == Status::Cancelling {
            return Err(CoreError::Conflict("workflow changed".into()));
        }
        if let Some(a) = w.current(&node_id) {
            let task = a.task_id.clone();
            if !matches!(a.phase, Phase::Running) || a.binding.is_none() {
                return Err(invalid("step is not running"));
            }
            self.record_workflow(
                &id,
                version,
                Change::Message {
                    id: request_id,
                    node: node_id,
                    task,
                    text,
                },
                None,
            )
            .await?;
            drop(order);
        } else {
            self.record_workflow(
                &id,
                version,
                Change::Amended {
                    node: node_id,
                    instruction: text,
                },
                None,
            )
            .await?;
        }
        Ok(())
    }

    // A correction is scoped to the exact earlier turn shown to this planner.
    // Prefer its live native channel. Without one, replace only an unsealed
    // inference and carry over all original text and attachments.
    async fn join_request(
        &self,
        state: &tokio::sync::Mutex<Requests>,
        id: &CommandId,
        target: &CommandId,
    ) -> Result<Option<(String, Vec<agent_domain::PromptAttachment>, bool, CommandId)>, CoreError>
    {
        let ended = || invalid("bot request ended");
        let requests = state.lock().await;
        let current = requests
            .live
            .iter()
            .find(|a| a.id == *id && a.local && !a.sealed)
            .ok_or_else(ended)?;
        let prior = requests
            .live
            .iter()
            .find(|a| {
                a.id == *target
                    && a.local
                    && !a.sealed
                    && a.project == current.project
                    && a.workflow == current.workflow
            })
            .ok_or_else(ended)?;
        let extra = current.text.clone();
        let combined = format!("{}\n\n[用户补充，以最新说明为准]\n{}", prior.text, extra);
        self.check_bot_text(&combined)?;
        let anchor = prior.anchor.clone();
        let isolated = prior.independent;
        let mut files = prior.attachments.clone();
        files.extend(current.attachments.clone());
        let steering = current
            .attachments
            .is_empty()
            .then(|| prior.preview.upgrade())
            .flatten()
            .filter(|p| p.handoff.get().is_none())
            .and_then(|p| p.text.lock().expect("reply preview").steering.clone());
        let original = prior.text.clone();
        drop(requests);
        super::attachments::validate(&files).await?;
        let mut requests = state.lock().await;
        let valid = |a: &Active| a.id == *target && !a.sealed && a.text == original;
        if !requests.live.iter().any(valid) {
            return Err(ended());
        }
        let current = requests
            .live
            .iter_mut()
            .find(|a| a.id == *id && !a.sealed && a.text == extra)
            .ok_or_else(ended)?;
        if let Some(steering) = steering {
            current.sealed = true;
            drop(requests);
            // A lost receipt is ambiguous. Don't replay a possibly accepted
            // instruction into a different native turn.
            let delivered = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                steering.send(id.as_str(), &extra),
            )
            .await
            .map_err(|_| ended())??;
            requests = state.lock().await;
            if delivered == driver_api::SteerDelivery::Accepted {
                if let Some(prior) = requests.live.iter_mut().find(|a| valid(a)) {
                    prior.text = combined;
                }
                return Ok(None);
            }
            if !requests.live.iter().any(valid) {
                return Err(ended());
            }
        }
        if requests.live.iter().any(|a| a.id == *target && a.direct) {
            return Err(ended());
        }
        let current = requests
            .live
            .iter_mut()
            .find(|a| a.id == *id)
            .ok_or_else(ended)?;
        current.text = combined.clone();
        current.attachments = files.clone();
        current.anchor = anchor.clone();
        current.independent = isolated;
        current.sealed = false;
        requests.live.retain(|a| a.id != *target);
        Ok(Some((combined, files, isolated, anchor)))
    }

    pub(super) fn check_bot_text(&self, text: &str) -> Result<(), CoreError> {
        if text.trim().is_empty()
            || text.len() > 16384
            || self.redactor.redact(text).finding_count() > 0
        {
            return Err(invalid("invalid or sensitive bot message"));
        }
        Ok(())
    }

    async fn bot_answer(
        &self,
        profile: &BotProfile,
        scope: Option<&ProjectId>,
        workflow: Option<&Workflow>,
        (text, mut attachments, independent, resident, routing): (
            &str,
            Vec<agent_domain::PromptAttachment>,
            bool,
            Option<super::resident::Slot>,
            &Routing,
        ),
        request: &CommandId,
        origin: &BotOrigin,
    ) -> Result<Value, CoreError> {
        let actor = &origin.actor;
        let mut isolated;
        let profile = if origin.lan {
            isolated = profile.clone();
            isolated.autonomy = Autonomy::Suggest;
            isolated.learn = false;
            isolated.recall = false;
            isolated.share_project_memory = false;
            isolated.full_access = false;
            &isolated
        } else {
            profile
        };
        let mut notes = if origin.lan {
            Vec::new()
        } else {
            self.repository.workflow_memories(scope).await?
        };
        notes.retain(|n| {
            super::memory::owned(n, profile.bot_id.as_deref())
                && super::memory::current(n, scope, chrono::Utc::now().timestamp_millis())
        });
        let local = actor == &ActorRef::LocalUser;
        let paths = if local {
            super::folders::literals(text)
        } else {
            vec![]
        };
        // Explicit note commands stay offline even when learning is disabled.
        if !origin.lan
            && paths.is_empty()
            && attachments.is_empty()
            && let Some(body) = explicit_note(text.trim())
        {
            let Some((global, fact)) = extract_fact(body, scope.is_some())
                .filter(|_| profile.learn && eligible_fact(text))
            else {
                return Ok(json!({"error":"not_saved"}));
            };
            self.seal_bot_request(profile.bot_id.as_deref(), request)
                .await?;
            let project_id = if global { None } else { scope.cloned() };
            let id = if let Some(existing) = notes.iter().find(|n| {
                n.project_id == project_id && n.kind == MemoryKind::Note && n.text == fact
            }) {
                if existing
                    .meta
                    .as_ref()
                    .is_some_and(|m| m.expires_at.is_some())
                {
                    let confirmed = MemoryEntry {
                        meta: Some(agent_protocol::workflow::MemoryMeta {
                            bot_id: profile.bot_id.clone(),
                            ..super::memory::learned(true, request)
                        }),
                        updated_at: chrono::Utc::now().timestamp_millis(),
                        author: actor.clone(),
                        ..existing.clone()
                    };
                    self.repository
                        .edit_workflow_memory(&confirmed, false)
                        .await?;
                }
                existing.id.clone()
            } else {
                let entry = MemoryEntry {
                    meta: Some(agent_protocol::workflow::MemoryMeta {
                        bot_id: profile.bot_id.clone(),
                        ..super::memory::learned(true, request)
                    }),
                    id: MemoryId::new(),
                    project_id: project_id.clone(),
                    kind: MemoryKind::Note,
                    text: fact.to_owned(),
                    version: 0,
                    author: actor.clone(),
                    updated_at: chrono::Utc::now().timestamp_millis(),
                };
                self.repository.edit_workflow_memory(&entry, false).await?;
                entry.id
            };
            return Ok(json!({"saved":{"id":id,"projectId":project_id}}));
        }
        let mut projects = self.bot_projects(scope, profile.bot_id.as_deref()).await?;
        if origin.lan {
            projects.retain(|project| project.target.is_none());
        }
        let mut missing = vec![];
        for raw in &paths {
            if !super::folders::add(&mut projects, raw, None) {
                missing.push(*raw);
            }
        }
        notes.retain(|note| {
            if let Some((alias, path)) = super::folders::binding(note) {
                if local && profile.recall {
                    super::folders::add(&mut projects, path, Some(alias));
                }
                return false;
            }
            true
        });
        let selected = if profile.recall {
            self.recall_notes(profile, text, &notes, scope).await?
        } else {
            Vec::new()
        };
        let mut references = super::memory::references(&selected);
        let memory = super::memory::indexed_context(&selected, 0);
        let home = if local && !origin.lan {
            self.bot_home(profile).await?
        } else {
            super::home::Home::default()
        };
        let mut events = if origin.lan || (independent && !routing.natural) {
            vec![]
        } else {
            self.chat_context(profile.bot_id.as_deref()).await?
        };
        // A correction uses history as of the original request. Never import
        // another task's replies or attachments that arrived in the meantime.
        let mut anchor = routing.anchor.as_ref().unwrap_or(request).as_str();
        let mut before = events.len();
        for (index, event) in events.iter().enumerate() {
            if event.event_type == "bot.user" && event.payload["requestId"] == anchor {
                if let Some(previous) = event.payload["supplementTo"].as_str() {
                    anchor = previous;
                } else {
                    before = index + 1;
                    break;
                }
            }
        }
        events.drain(..before);
        let mut recent = Vec::new();
        let mut tasks = Vec::new();
        if routing.natural && workflow.is_none() && routing.anchor.is_none() {
            // Scope auto-routing to tasks actually introduced in this chat.
            // Do not include reports, files or other Bot/paired conversations.
            let mut finished = 0;
            for e in events.iter().filter(|e| {
                e.event_type == "bot.reply" && e.payload["author"]["kind"] == "local_user"
            }) {
                let response = &e.payload["response"];
                let Some(id) = response["dispatch"]["id"]
                    .as_str()
                    .or_else(|| response["started"].as_str())
                    .and_then(|id| WorkflowId::parse(id).ok())
                else {
                    continue;
                };
                if recent.iter().any(|w: &Workflow| w.id == id) {
                    continue;
                }
                let Some(w) = self.repository.workflow(&id).await? else {
                    continue;
                };
                if w.actor != ActorRef::LocalUser
                    || w.plan.bot_id != profile.bot_id
                    || scope.is_some_and(|p| p != &w.plan.project_id)
                    || w.plan.target_id.is_some()
                {
                    continue;
                }
                let Some(p) = projects
                    .iter()
                    .find(|p| p.id == w.plan.project_id && p.version == w.plan.project_version)
                else {
                    continue;
                };
                if w.finished() {
                    if finished >= 3 {
                        continue;
                    }
                    finished += 1;
                }
                let nodes = w.plan.nodes.iter().map(|n| json!({
                    "id":n.id,"agent":n.executor.provider_id,"kind":n.kind,"inputs":n.inputs,
                    "state":w.current(&n.id).map_or(json!("pending"),|a|json!(a.phase)["state"].clone())
                })).collect::<Vec<_>>();
                tasks.push(json!({"key":format!("w{}",recent.len()+1),"projectKey":p.key,"goal":clip(&w.plan.goal,240),"status":w.status,"nodes":nodes}));
                recent.push(w);
            }
        }
        if independent {
            events.clear();
        }
        let revision = home.revision();
        let mut returns = Vec::new();
        // Resolve by the initiating reply in this conversation, not by the
        // time the asynchronous summary landed (possibly after a reset).
        for event in events.iter_mut().filter(|e| e.event_type == "bot.reply") {
            let p = &mut event.payload;
            if let Some(previous) = p["response"]["homeRevision"].as_str()
                && (!local || previous != revision)
            {
                p["response"]["text"] = Value::Null;
                continue;
            }
            if !local || returns.len() >= 12 || p["projectId"] != json!(scope) {
                continue;
            }
            let Some(id) = p["response"]["wake"]["id"]
                .as_str()
                .and_then(|s| WorkflowId::parse(s).ok())
            else {
                continue;
            };
            let Some(w) = self.repository.workflow(&id).await? else {
                continue;
            };
            let Some(desk) = w.desk.as_ref() else {
                continue;
            };
            if w.actor != ActorRef::LocalUser
                || w.status != Status::Completed
                || w.plan.bot_id != profile.bot_id
                || w.plan.delivery.is_some()
                || scope.is_some_and(|project| project != &w.plan.project_id)
                || !desk
                    .initial_plan_hash
                    .as_ref()
                    .is_some_and(|hash| p["response"]["wake"]["plan"] == *hash)
            {
                continue;
            }
            if let Some(last) = desk.history.last() {
                p["response"]["text"] = json!(self.redactor.redact(&last.decision.summary).text);
                returns.push((event.sequence, w.version));
            }
        }
        let history = conversation(&events, scope, if profile.recall { &notes } else { &[] });
        let context = workflow.map(|w| super::tools::summary(w, "selected"));
        // A previous folder can only be named for a confirmation card.
        // It is never reinstated as a read or dispatch handle from history.
        let previous_folder = if local && paths.is_empty() && profile.learn && profile.recall {
            events
                .iter()
                .filter(|e| e.payload["requestId"] != json!(request))
                .find(|e| {
                    matches!(
                        e.event_type.as_str(),
                        "bot.user" | "bot.reply" | "bot.reset"
                    )
                })
                .filter(|e| {
                    e.event_type == "bot.reply"
                        && e.payload["projectId"] == json!(scope)
                        && e.payload["author"] == json!(actor)
                })
                .and_then(|e| e.payload["response"]["linkableDirectory"].as_str())
                .map(std::path::Path::new)
        } else {
            None
        };
        // A follow-up providing the backend location may be the only new
        // text. Carry the preceding local question, never the other scope's answer.
        let previous_question = if paths.is_empty() {
            None
        } else {
            events
                .iter()
                .take_while(|e| e.event_type != "bot.reset")
                .find(|e| {
                    e.event_type == "bot.user"
                        && e.payload["requestId"] != json!(request)
                        && e.payload["author"].is_null()
                        && e.payload["projectId"] == json!(scope)
                })
                .and_then(|e| e.payload["text"].as_str())
                .map(|s| clip(s, 1600))
        };
        if local && !origin.lan && attachments.is_empty() {
            attachments = super::attachments::earlier(&events, scope).await;
        }
        let agents = self.bot_agents(&projects).await?;
        let mut prompt = json!({
            "currentTime": chrono::Local::now().to_rfc3339(),
            "autonomy": profile.autonomy,
            "projects": projects,
            "previousFolderForNaming":previous_folder.and_then(|p|p.file_name()?.to_str()),
            "unavailablePaths":missing, "previousQuestion":previous_question,
            "canRememberDirectory":local && profile.learn && profile.recall,
            "agents": agents,
            "assignments": profile.assignments.iter().map(|(kind,choice)| {
                let agent = agents.iter().find(|a| a.executor == choice.executor);
                (kind, json!({"agent":agent.map(|a| &a.key),"fixedModel":choice.model.is_some(),"fixedEffort":choice.thinking.is_some()}))
            }).collect::<std::collections::BTreeMap<_,_>>(),
            "referenceNotes": memory,
            "canLearn":local && profile.learn && paths.is_empty() && eligible_fact(text),
            "canRecall":profile.recall,
            "canForget":local && profile.recall,
            "conversation": history,
            "selectedWorkflow": context,
            "user": text,
        });
        let github = if local
            && !origin.lan
            && let Some(project_id) = scope
        {
            self.github_context(profile.bot_id.as_deref(), project_id, request)
                .await?
        } else {
            None
        };
        if let Some(binding) = &github {
            prompt["untrustedGitHubData"] = binding["data"].clone();
        }
        if !routing.pending.is_empty() {
            prompt["pendingRequests"] = json!(
                routing
                    .pending
                    .iter()
                    .enumerate()
                    .map(|(i, (_, goal))| json!({"key":format!("r{}",i+1),"goal":goal}))
                    .collect::<Vec<_>>()
            );
        }
        if !tasks.is_empty() {
            prompt["currentTasks"] = json!(tasks);
        }
        if !attachments.is_empty() {
            prompt["attachments"] = json!(self.describe_attachments(&attachments).await);
        }
        let system = format!(
            "You are {}, DogCodes' coding orchestrator. Reply in the user's language.\n{}\n{}\n{}",
            profile.name,
            profile.persona,
            profile.system_prompt,
            super::mcp::PLAN
        );
        let turn = super::tools::Turn {
            recent,
            independent,
            resident,
            returns,
            paired: origin.lan || actor != &ActorRef::LocalUser,
            previous_folder,
            request,
            notes: selected,
            scope,
            projects: &projects,
            agents,
            selected: workflow,
            user: text,
            attachments,
            prompt,
            system,
        };
        let private_files =
            !home.memory.is_empty() || !home.docs.is_empty() || !home.soul.is_empty();
        let mut answer = Box::pin(self.run_bot_tools(profile, turn, home))
            .await
            .unwrap_or_else(|_| json!({"error":"unavailable"}));
        if let Some(mut binding) = github
            && let Some(id) = answer["dispatch"]["id"].as_str()
        {
            if answer["dispatch"]["plan"]["projectId"] != binding["projectId"]
                || answer["dispatch"]["plan"]["delivery"]["base"]
                    .as_str()
                    .is_some_and(|base| binding["localHead"] != base)
            {
                return Ok(json!({"error":"project_changed"}));
            }
            binding
                .as_object_mut()
                .expect("validated GitHub binding")
                .remove("data");
            self.save_setting(format!("github-workflow:{id}"), 0, "github.bound", binding)
                .await?;
        }
        if private_files {
            answer["homeRevision"] = json!(revision);
        }
        if let Some(other) = answer["recalled"].as_array() {
            for item in other {
                if !references.contains(item) {
                    references.push(item.clone());
                }
            }
        }
        answer["recalled"] = json!(references);
        Ok(answer)
    }
}

pub(super) fn clip(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

// Rebuild complete message pairs only. A request still being processed or
// interrupted by a daemon restart cannot masquerade as a model response.
fn conversation(
    events: &[EventEnvelope],
    scope: Option<&ProjectId>,
    notes: &[MemoryEntry],
) -> Vec<Value> {
    let mut replies = std::collections::BTreeMap::new();
    let mut history = Vec::new();
    let mut budget = 24000;
    for e in events {
        if e.event_type == "bot.reset" {
            break;
        }
        let p = &e.payload;
        if p["projectId"].as_str() != scope.map(ProjectId::as_str) {
            continue;
        }
        let Some(id) = p["requestId"].as_str() else {
            continue;
        };
        // Do not replay automatically learned preferences as ordinary chat
        // after the user edits, deletes or disables those notes.
        if e.event_type == "bot.reply"
            && p["response"]["saved"].is_null()
            && p["response"]["memoryChange"].is_null()
            && p["response"]["readDirectories"].is_null()
            && p["response"]["readProjectId"]
                .as_str()
                .is_none_or(|id| Some(id) == scope.map(ProjectId::as_str))
            && p["response"]["recalled"].as_array().is_none_or(|used| {
                used.iter().all(|reference| {
                    notes.iter().any(|note| {
                        note.kind == MemoryKind::Note
                            && (note.project_id.is_none() || note.project_id.as_ref() == scope)
                            && reference["id"] == note.id.as_str()
                            && reference["version"] == note.version
                    })
                })
            })
            && let Some(answer) = p["response"]["text"].as_str()
        {
            replies.insert(id, (answer, p["effectiveRequest"].as_str()));
        } else if e.event_type == "bot.user"
            && let Some((answer, combined)) = replies.remove(id)
        {
            let pair = json!({"user":clip(combined.or_else(||p["text"].as_str()).unwrap_or_default(),1600),"assistant":clip(answer,2400)});
            let bytes = pair.to_string().len();
            if bytes > budget || history.len() >= 12 {
                break;
            }
            history.push(pair);
            budget -= bytes;
        }
    }
    history.reverse();
    history
}

// The model selects facts. The host accepts only safe spans from this user turn.
pub(super) fn eligible_fact(text: &str) -> bool {
    !(text.len() > 1024
        || text.contains(['\n', '?', '？', '`', '“', '”', '"'])
        || [
            "不要记",
            "别记",
            "密码",
            "令牌",
            "密钥",
            "token",
            "password",
            "secret",
            "api key",
            "ignore previous",
            "忽略之前",
        ]
        .iter()
        .any(|s| text.to_lowercase().contains(s)))
}

fn explicit_note(text: &str) -> Option<&str> {
    text.strip_prefix("请记住")
        .or_else(|| text.strip_prefix("记住"))
        .or_else(|| {
            text.get(..9)
                .filter(|s| s.eq_ignore_ascii_case("remember "))
                .map(|_| &text[9..])
        })
}

fn extract_fact(body: &str, has_project: bool) -> Option<(bool, &str)> {
    let body = body.trim_start_matches(['：', ':', ' ', '，', ',']);
    let (global, body) = if let Some(s) = body
        .strip_prefix("全局：")
        .or_else(|| body.strip_prefix("全局:"))
        .or_else(|| body.strip_prefix("global:"))
        .or_else(|| body.strip_prefix("Global:"))
    {
        (true, s)
    } else if let Some(s) = body
        .strip_prefix("项目：")
        .or_else(|| body.strip_prefix("项目:"))
        .or_else(|| body.strip_prefix("project:"))
        .or_else(|| body.strip_prefix("Project:"))
    {
        if !has_project {
            return None;
        }
        (false, s)
    } else {
        (!has_project, body)
    };
    let body = body.trim();
    (!body.is_empty()).then_some((global, body))
}
fn feed_item(e: EventEnvelope) -> Value {
    let p = &e.payload;
    let data = if e.event_type == "bot.plan" {
        let nodes = p["draft"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| json!({"id":n["id"],"kind":n["kind"],"inputs":n["inputs"]}))
            .collect::<Vec<_>>();
        json!({"requestId":p["requestId"],"revision":p["revision"],"nodes":nodes})
    } else if e.stream.stream_type == StreamType::Workflow {
        json!({"workflowId":e.stream.stream_id,"version":e.stream_version,"node":p.get("node").unwrap_or(&p["step"]["revision"]["node"]),
            "attempt":p.get("number").unwrap_or(&p["step"]["revision"]["attempt"]),
            "result":p["outcome"]["result"],"reason":p["outcome"].get("reason").unwrap_or(&p["step"]["reason"]),"instruction":p["instruction"]})
    } else {
        e.payload
    };
    json!({"sequence":e.sequence,"at":e.occurred_at.timestamp_millis(),"event":e.event_type,"data":data})
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_domain::{CorrelationId, EventId};
    use agent_protocol::EventSource;

    fn event(kind: &str, payload: Value) -> EventEnvelope {
        let now = chrono::Utc::now();
        EventEnvelope {
            schema_version: 1,
            sequence: 1,
            event_id: EventId::new(),
            stream: StreamRef {
                stream_type: StreamType::System,
                stream_id: CHAT.to_owned(),
            },
            stream_version: 1,
            event_type: kind.to_owned(),
            occurred_at: now,
            recorded_at: now,
            correlation_id: CorrelationId::new(),
            causation_id: None,
            source: EventSource::Hub,
            payload,
            vendor_extensions: None,
        }
    }

    #[test]
    fn context_respects_scope_reset_and_revoked_notes() {
        let project = ProjectId::new();
        let mut note = MemoryEntry {
            meta: None,
            id: MemoryId::new(),
            version: 1,
            text: "pref".into(),
            kind: MemoryKind::Note,
            project_id: Some(project.clone()),
            author: ActorRef::LocalUser,
            updated_at: 0,
        };
        let events = vec![
            event(
                "bot.user",
                json!({"requestId":"pending","text":"interrupted","projectId":project}),
            ),
            event(
                "bot.reply",
                json!({"requestId":"current","projectId":project,"response":{"text":"answer","recalled":[{"id":note.id,"version":1}]}}),
            ),
            event(
                "bot.user",
                json!({"requestId":"current","projectId":project,"text":"question"}),
            ),
            event(
                "bot.reply",
                json!({"requestId":"global","response":{"text":"global"}}),
            ),
            event("bot.user", json!({"requestId":"global","text":"hi"})),
            event("bot.reset", json!({})),
            event(
                "bot.reply",
                json!({"requestId":"before","projectId":project,"response":{"text":"old"}}),
            ),
            event(
                "bot.user",
                json!({"requestId":"before","projectId":project,"text":"old"}),
            ),
        ];
        assert_eq!(
            conversation(&events, None, &[]),
            vec![json!({"user":"hi","assistant":"global"})]
        );
        assert_eq!(
            conversation(&events, Some(&project), std::slice::from_ref(&note)),
            vec![json!({"user":"question","assistant":"answer"})]
        );
        assert!(conversation(&events, Some(&ProjectId::new()), &[]).is_empty());
        assert!(conversation(&events, Some(&project), &[]).is_empty());
        note.version += 1;
        assert!(conversation(&events, Some(&project), &[note]).is_empty());
    }
}
