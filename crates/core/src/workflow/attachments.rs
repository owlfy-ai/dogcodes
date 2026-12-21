//! Files a local user gives the Bot. The Bot has no file access of its own, so
//! Core shows it images and text excerpts. Assigned agents get the files.
use super::{Plan, invalid};
use crate::{Core, CoreError};
use agent_domain::{ProjectId, PromptAttachment};
use agent_protocol::EventEnvelope;
use serde_json::{Value, json};

/// How many earlier messages a follow-up may still refer to.
const RECENT_MESSAGES: usize = 6;
const EXCERPT_CHARS: usize = 24_000;
const ALL_EXCERPTS_CHARS: usize = 48_000;

/// Only verifiable copies kept by this app are accepted.
pub(super) async fn validate(items: &[PromptAttachment]) -> Result<(), CoreError> {
    if items
        .iter()
        .any(|item| item.integrity.is_none() || item.delivered_path.is_some())
    {
        return Err(invalid("invalid attachment"));
    }
    driver_api::attachments::validate(items)
        .await
        .map_err(CoreError::Driver)
}

/// Companion projects are part of the same authorization.
pub(super) async fn check(plan: &Plan) -> Result<(), CoreError> {
    validate(&plan.attachments).await?;
    for companion in plan.supervision.iter().flat_map(|s| &s.companions) {
        if companion.plan.attachments != plan.attachments {
            validate(&companion.plan.attachments).await?;
        }
    }
    Ok(())
}

/// The latest files of this chat, for a follow-up such as an answer to the
/// Bot's question. `events` are newest first and include the current message.
pub(super) async fn earlier(
    events: &[EventEnvelope],
    scope: Option<&ProjectId>,
) -> Vec<PromptAttachment> {
    let Some(items) = events
        .iter()
        .take_while(|e| e.event_type != "bot.reset")
        .filter(|e| e.event_type == "bot.user")
        .take(RECENT_MESSAGES + 1)
        .filter(|e| {
            e.payload["author"].is_null()
                && e.payload["lan"].is_null()
                && e.payload["projectId"] == json!(scope)
        })
        .find_map(|e| {
            serde_json::from_value::<Vec<PromptAttachment>>(e.payload["attachments"].clone())
                .ok()
                .filter(|items| !items.is_empty())
        })
    else {
        return vec![];
    };
    let mut readable = vec![];
    for item in items {
        if validate(std::slice::from_ref(&item)).await.is_ok() {
            readable.push(item);
        }
    }
    readable
}

impl Core {
    /// What the Bot reads about the files, without their location on disk.
    pub(super) async fn describe_attachments(&self, items: &[PromptAttachment]) -> Vec<Value> {
        let mut left = ALL_EXCERPTS_CHARS;
        let mut out = vec![];
        for item in items {
            let mut row = json!({"name":item.name,"type":item.mime_type,"bytes":item.integrity.as_ref().map(|v|v.byte_length)});
            if !driver_api::attachments::is_image(item)
                && let Ok(bytes) = driver_api::attachments::read_verified(item).await
                && let Ok(text) = String::from_utf8(bytes)
                && !text.contains('\0')
            {
                let excerpt =
                    super::bot::clip(&self.redactor.redact(&text).text, EXCERPT_CHARS.min(left));
                left = left.saturating_sub(excerpt.chars().count());
                row["truncated"] = json!(excerpt.ends_with('…') && !text.ends_with('…'));
                row["text"] = json!(excerpt);
            }
            out.push(row);
        }
        out
    }
}
