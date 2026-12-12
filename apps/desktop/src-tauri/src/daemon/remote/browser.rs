//! JPEG preview frames from the paired host's conversation browser.
use super::{Arc, Core, Value, failure, json, mpsc, response};
use agent_domain::TaskId;
use std::time::Duration;

pub(super) async fn subscribe(
    core: &Arc<Core>,
    args: Value,
    out: &mpsc::Sender<Value>,
    id: &str,
) -> Result<(), String> {
    let task: TaskId = serde_json::from_value(args).map_err(failure)?;
    if !core
        .bootstrap()
        .await
        .map_err(failure)?
        .tasks
        .iter()
        .any(|row| row.task_id == task)
    {
        return Err("Conversation unavailable.".into());
    }
    out.send(response(
        id,
        Ok(json!({"subscribed":true,"subscriptionId":id})),
    ))
    .await
    .map_err(|_| "connection closed")?;

    let mut last = Value::Null;
    loop {
        if out.is_closed() {
            return Ok(());
        }
        let frame = core
            .browser_use(&task, json!({"type":"frame"}))
            .await
            .unwrap_or_else(|error| json!({"open":false,"error":error}));
        // Browser frames are disposable. Leave queue space for replies and approvals.
        let changed = frame != last;
        if changed && out.capacity() > out.max_capacity().saturating_sub(3) {
            match out.try_send(json!({
                "type":"notification","subscriptionId":id,"method":"browser_watch","taskId":task,"event":frame,
            })) {
                Ok(()) => last = frame,
                Err(mpsc::error::TrySendError::Full(_)) => {}
                Err(mpsc::error::TrySendError::Closed(_)) => return Ok(()),
            }
        }
        let delay = if last["open"] != true {
            900
        } else if changed {
            32
        } else {
            90
        };
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}
