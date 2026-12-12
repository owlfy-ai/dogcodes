//! Push changed frames at a bounded cadence. A dropped frame is eligible for retransmission.
use serde_json::{Value, json};
use std::{future::Future, time::Duration};

pub(crate) async fn pump<F, Fut>(
    device: Value,
    mut read: F,
    mut send: impl FnMut(Value) -> Result<bool, String>,
) -> Result<(), String>
where
    F: FnMut(Value) -> Fut,
    Fut: Future<Output = Result<Value, String>>,
{
    let mut previous = Value::Null;
    loop {
        let started = tokio::time::Instant::now();
        let response = read(json!({"type":"frame","preview":true,"previous":previous})).await;
        let delay = match response {
            Ok(frame) if frame["device"] != device => return Ok(()),
            Ok(frame) => {
                let delay = if frame["live"] == false || frame["mimeType"] != "image/jpeg" {
                    300
                } else if frame["image"].is_null() {
                    65
                } else {
                    33
                };
                if !frame["image"].is_null() {
                    let version = frame["version"].clone();
                    if send(frame)? {
                        previous = version;
                    }
                }
                delay
            }
            Err(error) => {
                send(json!({"error":error}))?;
                900
            }
        };
        tokio::time::sleep_until(started + Duration::from_millis(delay)).await;
    }
}
