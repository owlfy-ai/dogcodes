//! Transient execution state, independent of the agent's claimed progress.
use agent_domain::TaskId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityMode {
    #[default]
    Idle,
    Observing,
    Background,
    Foreground,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerActivity {
    pub operation_id: Option<String>,
    pub task_id: Option<TaskId>,
    pub tool: Option<String>,
    pub mode: ActivityMode,
    pub preparing: bool,
    /// A fallback-capable batch or app launch may front without necessarily doing so.
    pub foreground_possible: bool,
}

pub(super) struct ActivityHub {
    pub state: watch::Sender<ComputerActivity>,
    presented: watch::Sender<Option<(String, bool)>>,
    pub notice_required: AtomicBool,
    pub previews: tokio::sync::broadcast::Sender<super::ComputerPreview>,
}
impl Default for ActivityHub {
    fn default() -> Self {
        Self {
            state: watch::channel(ComputerActivity::default()).0,
            presented: watch::channel(None).0,
            notice_required: AtomicBool::new(false),
            // Previews are transient: a slow viewer skips stale ones.
            previews: tokio::sync::broadcast::channel(16).0,
        }
    }
}
impl ActivityHub {
    pub fn begin(self: &Arc<Self>, task: &TaskId, tool: &str, args: &Value) -> ActivityGuard {
        let (mode, foreground_possible) = classify(tool, args);
        let id = uuid::Uuid::new_v4().to_string();
        self.state.send_replace(ComputerActivity {
            operation_id: Some(id.clone()),
            task_id: Some(task.clone()),
            tool: Some(tool.into()),
            mode,
            preparing: mode == ActivityMode::Foreground,
            foreground_possible,
        });
        ActivityGuard {
            hub: self.clone(),
            id,
        }
    }
    pub fn presented(&self, id: &str) -> bool {
        let state = self.state.borrow();
        if state.operation_id.as_deref() != Some(id) || state.mode != ActivityMode::Foreground {
            return false;
        }
        self.presented.send_replace(Some((id.into(), true)));
        true
    }
    pub fn unavailable(&self, id: &str) -> bool {
        if self.state.borrow().operation_id.as_deref() != Some(id) {
            return false;
        }
        self.presented.send_replace(Some((id.into(), false)));
        true
    }
}

pub(super) struct ActivityGuard {
    hub: Arc<ActivityHub>,
    id: String,
}
impl ActivityGuard {
    pub async fn before_input(&self) -> Result<(), String> {
        if self.hub.state.borrow().mode != ActivityMode::Foreground {
            return Ok(());
        }
        if self.hub.notice_required.load(Ordering::Acquire) {
            let mut presented = self.hub.presented.subscribe();
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    if let Some((id, ready)) = presented.borrow_and_update().as_ref()
                        && id == &self.id {
                        if !ready { return Err("computer_escape_unavailable; foreground input was not sent; background delivery remains available".into()); }
                        break;
                    }
                    presented
                        .changed()
                        .await
                        .map_err(|_| "computer_notice_disconnected")?;
                }
                // Give the human time to see the painted warning before input starts.
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                Ok::<_, String>(())
            })
            .await
            .map_err(|_| {
                "computer_notice_unavailable; foreground input was not sent".to_string()
            })??;
        }
        self.hub.state.send_if_modified(|state| {
            if state.operation_id.as_deref() != Some(&self.id) {
                return false;
            }
            state.preparing = false;
            true
        });
        Ok(())
    }
}
impl Drop for ActivityGuard {
    fn drop(&mut self) {
        self.hub.state.send_if_modified(|state| {
            if state.operation_id.as_deref() != Some(&self.id) {
                return false;
            }
            *state = ComputerActivity::default();
            true
        });
    }
}

/// The tool and arguments of one `run_steps` step, in any of the driver's
/// three spellings: `{tool,args}`, `{tool,<args beside it>}` or `{<tool>:args}`.
fn step_parts(step: &Value) -> (Option<&str>, Value) {
    const TOOLS: &[&str] = &[
        "click",
        "double_click",
        "right_click",
        "set_value",
        "type_text",
        "press_key",
        "hotkey",
        "scroll",
        "drag",
        "move_cursor",
    ];
    if let Some(tool) = step["tool"].as_str() {
        let args = match step.get("args") {
            Some(args) if !args.is_null() => args.clone(),
            _ => step.clone(),
        };
        return (Some(tool), args);
    }
    step.as_object()
        .and_then(|object| object.iter().find(|(key, _)| TOOLS.contains(&key.as_str())))
        .map_or((None, Value::Null), |(key, args)| {
            (Some(key.as_str()), args.clone())
        })
}

/// The verification class of a step message, from fixed phrases only.
fn message_class(message: &str) -> Option<&'static str> {
    if message.contains("Commit unproven") {
        Some("commit_unproven")
    } else if message.contains("effect not verified") {
        Some("effect_not_verified")
    } else if message.contains("(unverified)") {
        Some("sent_unverified")
    } else {
        None
    }
}

/// How a `run_steps` call was written, for comparing agent behaviour across
/// releases. Only tool names, argument key names and counts are kept: never a
/// value, label, title or typed text.
pub(super) fn batch_shape(args: &Value, result: Option<&Value>) -> Value {
    const NAMED: &[&str] = &["role", "name", "nth", "app", "window"];
    let steps = args["steps"].as_array().map_or(&[][..], Vec::as_slice);
    let mut tools = std::collections::BTreeMap::<String, u64>::new();
    let (mut named, mut tokened, mut pointed, mut expects, mut waits, mut checks) =
        (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    for step in steps {
        let (tool, step_args) = step_parts(step);
        match tool {
            Some(tool) => {
                *tools.entry(tool.into()).or_default() += 1;
                let has = |key: &str| step_args.get(key).is_some_and(|value| !value.is_null());
                named += u64::from(NAMED.iter().any(|key| has(key)));
                tokened += u64::from(has("element_token") || has("element_index"));
                pointed += u64::from(has("x") && has("y"));
            }
            None => checks += 1,
        }
        expects += u64::from(step.get("expect").is_some());
        waits += u64::from(step.get("wait_for").is_some());
    }
    let structured = result.map(|result| &result["structuredContent"]);
    let failed = structured
        .and_then(|content| content["failed_step"].as_u64())
        .map(|index| {
            (
                index,
                usize::try_from(index)
                    .ok()
                    .and_then(|index| structured.map(|content| &content["steps"][index])),
            )
        });
    let short = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .filter(|text| text.len() <= 40)
            .map(str::to_owned)
    };
    // The driver reports how far a write was verified only in each step's `message`
    // text (observed on cua-driver 0.76.3: "Commit unproven: web content echoes an
    // AXValue write ...", "Sent, effect not verified: ..."), not in a field. Keep the
    // class of that message from a fixed phrase list and never the message itself,
    // which can quote page content. Key names are kept too so a change in the report
    // shape shows up in the audit.
    let mut verification = std::collections::BTreeMap::<&str, u64>::new();
    let mut result_keys = std::collections::BTreeSet::<String>::new();
    for step in structured
        .and_then(|content| content["steps"].as_array())
        .map_or(&[][..], Vec::as_slice)
    {
        if let Some(object) = step.as_object() {
            result_keys.extend(object.keys().filter(|key| key.len() <= 40).cloned());
        }
        if let Some(class) = step["message"].as_str().and_then(message_class) {
            *verification.entry(class).or_default() += 1;
        }
    }
    serde_json::json!({
        "verification": verification,
        "resultKeys": result_keys,
        "steps": steps.len(),
        "tools": tools,
        "named": named,
        "tokened": tokened,
        "pointed": pointed,
        "expects": expects,
        "waits": waits,
        "checkOnly": checks,
        "observe": args["observe"].is_object(),
        "foregroundFallback": args["foreground_fallback"] == true,
        "failedStep": failed.map(|(index, _)| index),
        "failedPhase": failed.and_then(|(_, step)| short(step.map(|step| &step["phase"]))),
        "failedCode": failed.and_then(|(_, step)| short(step.map(|step| &step["code"]))),
    })
}

fn foreground(args: &Value) -> bool {
    args["delivery_mode"] == "foreground"
        || args["scope"] == "desktop"
        || args["target"]["kind"] == "desktop"
}

/// Route-based classification, not a claim that a background write was verified.
fn classify(tool: &str, args: &Value) -> (ActivityMode, bool) {
    if matches!(
        tool,
        "list_apps"
            | "list_windows"
            | "get_window_state"
            | "get_desktop_state"
            | "zoom"
            | "verify_state"
    ) {
        return (ActivityMode::Observing, false);
    }
    if tool == "launch_app" {
        return (ActivityMode::Foreground, true);
    }
    if foreground(args) {
        return (ActivityMode::Foreground, false);
    }
    if tool == "run_steps" {
        if args["foreground_fallback"] == true {
            return (ActivityMode::Foreground, true);
        }
        if args["steps"].as_array().is_some_and(|steps| {
            steps.iter().any(|step| {
                if step.get("tool").is_some() {
                    // Cua also accepts flat steps, `{tool, delivery_mode, ...}`,
                    // whose arguments sit beside `tool` instead of in `args`.
                    foreground(&step["args"]) || foreground(step)
                } else {
                    step.as_object()
                        .is_some_and(|object| object.values().any(foreground))
                }
            })
        }) {
            return (ActivityMode::Foreground, false);
        }
    }
    (ActivityMode::Background, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn classifications_cover_both_batch_shapes_fallback_and_desktop_aliases() {
        assert_eq!(
            classify("get_desktop_state", &json!({})),
            (ActivityMode::Observing, false)
        );
        assert_eq!(
            classify("click", &json!({"x":1,"y":2})),
            (ActivityMode::Background, false)
        );
        for args in [
            json!({"scope":"desktop"}),
            json!({"target":{"kind":"desktop"}}),
            json!({"delivery_mode":"foreground"}),
        ] {
            assert_eq!(classify("click", &args).0, ActivityMode::Foreground);
        }
        for step in [
            json!({"tool":"hotkey","args":{"delivery_mode":"foreground"}}),
            json!({"tool":"hotkey","delivery_mode":"foreground","keys":["cmd","v"]}),
            json!({"tool":"scroll","scope":"desktop","direction":"down"}),
            json!({"hotkey":{"delivery_mode":"foreground"}}),
        ] {
            assert_eq!(
                classify("run_steps", &json!({"steps":[step]})).0,
                ActivityMode::Foreground
            );
        }
        assert_eq!(
            classify(
                "run_steps",
                &json!({"foreground_fallback":true,"steps":[{"click":{}}]})
            ),
            (ActivityMode::Foreground, true)
        );
        assert_eq!(
            classify("launch_app", &json!({"start_minimized":true})),
            (ActivityMode::Foreground, true)
        );
    }
    #[test]
    fn batch_shape_classifies_messages_without_keeping_them() {
        let result = json!({"structuredContent":{"steps":[
            {"ok":true,"tool":"set_value","message":"Sent (unverified) AXValue on [3]. Commit unproven: web content echoes ... \"Quarterly plan\""},
            {"ok":true,"tool":"set_value","message":"Sent (unverified) AXValue on [7]."},
            {"ok":true,"tool":"click","message":"Sent, effect not verified: Performed AXPress on [13] AXButton \"Save\"."},
            {"ok":true,"tool":"click","message":"something new and unknown"},
            {"ok":true,"tool":"click"}]}});
        let shape = batch_shape(&json!({"steps":[]}), Some(&result));
        assert_eq!(
            shape["verification"],
            json!({"commit_unproven":1,"effect_not_verified":1,"sent_unverified":1})
        );
        let text = shape.to_string();
        assert!(!text.contains("Quarterly plan") && !text.contains("AXPress"));
    }
    #[test]
    fn batch_shape_counts_spellings_and_never_keeps_values() {
        let args = json!({"observe":{},"steps":[
            {"set_value":{"role":"textfield","name":"Title","value":"secret-title"},
             "expect":[{"name":"Title","value":"secret-title"}]},
            {"tool":"click","args":{"element_token":"t1"}},
            {"tool":"click","x":1,"y":2},
            {"wait_for":{"text":"private text"}},
            {"expect":[{"text":"Saved"}]}]});
        let result = json!({"structuredContent":{"failed_step":1,"steps":[
            {"ok":true,"tool":"set_value"},
            {"ok":false,"phase":"find","code":"ambiguous"}]}});
        let shape = batch_shape(&args, Some(&result));
        assert_eq!(shape["steps"], 5);
        assert_eq!(shape["tools"], json!({"click":2,"set_value":1}));
        assert_eq!(shape["named"], 1);
        assert_eq!(shape["tokened"], 1);
        assert_eq!(shape["pointed"], 1);
        assert_eq!(shape["expects"], 2);
        assert_eq!(shape["waits"], 1);
        assert_eq!(shape["checkOnly"], 2);
        assert_eq!(shape["observe"], true);
        assert_eq!(shape["failedStep"], 1);
        assert_eq!(shape["failedPhase"], "find");
        assert_eq!(shape["failedCode"], "ambiguous");
        assert_eq!(shape["verification"], json!({}));
        assert_eq!(shape["resultKeys"], json!(["code", "ok", "phase", "tool"]));
        let text = shape.to_string();
        for secret in ["secret-title", "private text", "Title"] {
            assert!(!text.contains(secret), "leaked {secret}");
        }
        assert_eq!(batch_shape(&json!({}), None)["steps"], 0);
    }
    #[tokio::test(start_paused = true)]
    async fn foreground_waits_for_matching_painted_notice_and_lead_time() {
        let hub = Arc::new(ActivityHub::default());
        hub.notice_required.store(true, Ordering::Release);
        let guard = hub.begin(
            &TaskId::new(),
            "click",
            &json!({"delivery_mode":"foreground"}),
        );
        let id = hub.state.borrow().operation_id.clone().unwrap();
        let pending = tokio::spawn(async move { guard.before_input().await });
        tokio::task::yield_now().await;
        assert!(!pending.is_finished());
        assert!(!hub.presented("old-notice"));
        assert!(hub.presented(&id));
        tokio::task::yield_now().await;
        assert!(!pending.is_finished());
        tokio::time::advance(std::time::Duration::from_secs(1)).await;
        assert!(pending.await.unwrap().is_ok());
        assert_eq!(hub.state.borrow().mode, ActivityMode::Idle);
    }
    #[tokio::test(start_paused = true)]
    async fn a_missing_notice_refuses_input_and_releases_transient_state() {
        let hub = Arc::new(ActivityHub::default());
        hub.notice_required.store(true, Ordering::Release);
        let guard = hub.begin(
            &TaskId::new(),
            "click",
            &json!({"delivery_mode":"foreground"}),
        );
        assert!(
            guard
                .before_input()
                .await
                .unwrap_err()
                .contains("foreground input was not sent")
        );
        drop(guard);
        assert_eq!(hub.state.borrow().mode, ActivityMode::Idle);
    }

    #[tokio::test]
    async fn a_missing_escape_observer_refuses_foreground_but_allows_background() {
        let hub = Arc::new(ActivityHub::default());
        hub.notice_required.store(true, Ordering::Release);
        let guard = hub.begin(
            &TaskId::new(),
            "click",
            &json!({"delivery_mode":"foreground"}),
        );
        assert!(!hub.unavailable("expired-operation"));
        let id = hub.state.borrow().operation_id.clone().unwrap();
        assert!(hub.unavailable(&id));
        assert!(
            guard
                .before_input()
                .await
                .unwrap_err()
                .contains("computer_escape_unavailable")
        );
        drop(guard);
        let background = hub.begin(&TaskId::new(), "click", &json!({}));
        assert!(background.before_input().await.is_ok());
    }
}
