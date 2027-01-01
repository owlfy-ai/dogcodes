use super::invalid;
use crate::{AppendRequest, Core, CoreError};
use agent_domain::CommandId;
use agent_protocol::{NewEvent, StreamRef, StreamType};
use serde_json::{Value, json};

impl Core {
    pub(super) async fn save_setting(
        &self,
        key: String,
        version: u64,
        kind: &str,
        data: Value,
    ) -> Result<(), CoreError> {
        let command_id = CommandId::new();
        let event = NewEvent::hub(
            StreamRef {
                stream_type: StreamType::System,
                stream_id: key,
            },
            kind,
            data,
        );
        let outcome = self
            .repository
            .append(AppendRequest {
                idempotency_key: format!("workflow-setting:{command_id}"),
                command_id,
                request_fingerprint: None,
                expected_stream_version: Some(version),
                artifacts: vec![],
                events: vec![event],
            })
            .await?;
        self.publish(&outcome.events);
        Ok(())
    }
    pub(crate) async fn dispatch_paused(&self, owner: Option<&str>) -> Result<bool, CoreError> {
        let Some((_, v)) = self.repository.workflow_setting(&key(owner)).await? else {
            return Ok(false);
        };
        v["paused"]
            .as_bool()
            .ok_or_else(|| invalid("invalid dispatch gate"))
    }
    pub(super) async fn dispatch_gate(
        &self,
        owner: Option<&str>,
        change: Option<bool>,
        expected: Option<u64>,
    ) -> Result<Value, CoreError> {
        let _order = self.workflow_launch.lock().await;
        let key = key(owner);
        let (version, value) = self
            .repository
            .workflow_setting(&key)
            .await?
            .unwrap_or((0, json!({"paused":false})));
        if let Some(paused) = change
            && value["paused"] != paused
        {
            if expected != Some(version) {
                return Err(CoreError::Conflict("dispatch gate changed".into()));
            }
            self.save_setting(key, version, "bot.dispatch_gate", json!({"paused":paused}))
                .await?;
            return Ok(json!({"version":version+1,"paused":paused}));
        }
        Ok(json!({"version":version,"paused":value["paused"]}))
    }
}
fn key(owner: Option<&str>) -> String {
    owner.map_or_else(|| "bot-dispatch".into(), |id| format!("bot-dispatch:{id}"))
}
