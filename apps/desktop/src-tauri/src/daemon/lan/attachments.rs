//! LAN uploads never accept client paths. Only a receipt in this grant's
//! namespace can be used in a turn. Downloads resolve an item in its task.
use super::{Error, Grant, Project, Reply, Result, Shared, catalog};
use agent_protocol::AttachmentUploadRequest;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Transfer {
    pub file: AttachmentUploadRequest,
    pub step: Step,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub(super) enum Step {
    Begin,
    Chunk { offset: u64, bytes: String },
    Commit,
    Abort,
}

fn scoped(
    mut file: AttachmentUploadRequest,
    link: &str,
    p: &Project,
) -> Result<AttachmentUploadRequest> {
    if file.byte_length > 25 * 1024 * 1024 {
        return Err(Error::Invalid);
    }
    uuid::Uuid::parse_str(&file.upload_id).map_err(|_| Error::Invalid)?;
    let hash = Sha256::digest(format!(
        "lan/upload/{link}/{}/{}/{}",
        p.id, p.version, file.upload_id
    ));
    file.upload_id =
        uuid::Uuid::from_bytes(hash[..16].try_into().map_err(|_| Error::Invalid)?).to_string();
    Ok(file)
}

impl Shared {
    pub(super) async fn transfer(
        &self,
        grant: &Grant,
        project: &str,
        version: u64,
        transfer: Transfer,
    ) -> Result<Reply> {
        let snapshot = catalog::snapshot(&self.core).await?;
        let p = catalog::projects(&snapshot)
            .find(|p| p.id == project && p.version == version && grant.can_operate(p))
            .ok_or(Error::Denied)?;
        let file = scoped(transfer.file, &grant.id, &p)?;
        let store = self
            .control
            .upgrade()
            .ok_or(Error::Disabled)?
            .attachments
            .clone();
        tokio::task::spawn_blocking(move || {
            let mut completed = false;
            let offset = match transfer.step {
                Step::Begin => {
                    let state = store
                        .transfer_status(&file, true)
                        .map_err(|_| Error::Storage)?;
                    completed = state["state"] == "completed";
                    state["offset"]
                        .as_str()
                        .and_then(|s| s.parse().ok())
                        .ok_or(Error::Storage)?
                }
                Step::Chunk { offset, bytes } => {
                    let result = store
                        .transfer_chunk(&file, offset, &bytes)
                        .map_err(|_| Error::Storage)?;
                    result["offset"]
                        .as_str()
                        .and_then(|s| s.parse().ok())
                        .ok_or(Error::Storage)?
                }
                Step::Commit => {
                    store.transfer_commit(&file).map_err(|_| Error::Storage)?;
                    completed = true;
                    file.byte_length
                }
                Step::Abort => {
                    store.transfer_abort(&file).map_err(|_| Error::Storage)?;
                    0
                }
            };
            Ok(Reply::Transfer { offset, completed })
        })
        .await
        .map_err(|_| Error::Storage)?
    }

    pub(super) async fn uploaded(
        &self,
        files: Vec<AttachmentUploadRequest>,
        link: &str,
        p: &Project,
    ) -> Result<Vec<agent_domain::PromptAttachment>> {
        if files.is_empty() {
            return Ok(vec![]);
        }
        if files.len() > 16
            || files
                .iter()
                .map(|f| f.byte_length)
                .try_fold(0u64, u64::checked_add)
                .is_none_or(|n| n > 25 * 1024 * 1024)
        {
            return Err(Error::Invalid);
        }
        let store = self
            .control
            .upgrade()
            .ok_or(Error::Disabled)?
            .attachments
            .clone();
        let scoped = files
            .into_iter()
            .map(|file| scoped(file, link, p))
            .collect::<Result<Vec<_>>>()?;
        tokio::task::spawn_blocking(move || {
            scoped
                .iter()
                .map(|f| {
                    store
                        .receipt(f)
                        .map_err(|_| Error::Storage)?
                        .ok_or(Error::Denied)
                })
                .collect()
        })
        .await
        .map_err(|_| Error::Storage)?
    }
}

pub(super) async fn read(
    core: &agent_core::Core,
    store: Arc<crate::attachment_service::AttachmentStore>,
    task: &str,
    item: &str,
    index: usize,
    offset: usize,
) -> std::result::Result<serde_json::Value, String> {
    let items = core
        .timeline(&task.parse().map_err(|_| "Denied")?)
        .await
        .map_err(|_| "Denied")?;
    let path = items
        .iter()
        .find(|i| i.task_id.as_str() == task && i.item_id == item && i.kind == "user_message")
        .and_then(|i| i.attachments.get(index))
        .filter(|a| a.integrity.is_some())
        .ok_or("Denied")?
        .path
        .clone();
    tokio::task::spawn_blocking(move || {
        let data = store.read(&path)?;
        let end = offset.saturating_add(4 * 1024 * 1024).min(data.len());
        let chunk = data.get(offset..end).ok_or("Denied")?;
        Ok(serde_json::json!({"data":chunk, "eof": end == data.len()}))
    })
    .await
    .map_err(|_| "Denied")?
}
