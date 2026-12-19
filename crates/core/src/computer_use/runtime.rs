//! One supervised, persistent stdio connection. Unknown actions are never replayed.
use base64::Engine as _;
use process_scope::OwnedChild;
use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

pub(super) const MAX_FRAME: usize = 24 * 1024 * 1024;
pub(crate) const TOOLS: &[&str] = &[
    "list_apps",
    "list_windows",
    "launch_app",
    "get_window_state",
    "get_desktop_state",
    "zoom",
    "click",
    "double_click",
    "right_click",
    "type_text",
    "set_value",
    "press_key",
    "hotkey",
    "scroll",
    "drag",
    "move_cursor",
    "invoke_menu",
    "set_window_frame",
    "verify_state",
    "run_steps",
];
pub(super) const INSTRUCTIONS: &str = include_str!("workflow.md");

pub(super) struct Driver {
    child: OwnedChild,
    input: process_scope::ProcessInput,
    output: BufReader<process_scope::ProcessOutput>,
    next_id: u64,
    catalog: Value,
    revisions: super::revision::Revisions,
}

impl Driver {
    pub async fn spawn(
        program: &Path,
        home: &Path,
        bundle_id: Option<&str>,
    ) -> Result<Self, String> {
        let mut command = tokio::process::Command::new(program);
        command
            .args(["mcp", "--direct"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env("DO_NOT_TRACK", "1")
            .env("CUA_DRIVER_RS_TELEMETRY_ENABLED", "0")
            // `mcp` starts a GitHub release lookup that DO_NOT_TRACK does not
            // cover and that would carry an inherited GH_TOKEN/GITHUB_TOKEN.
            // The bundled driver is pinned; updates ship with dog.codes.
            .env("CUA_DRIVER_RS_UPDATE_CHECK", "0")
            .env("CUA_DRIVER_RS_HOME", home)
            // The global switch authorizes ordinary host-desktop work. Do not inherit
            // a user's unrelated Cua manifest, recording or browser configuration.
            .env("CUA_DRIVER_PERMISSION_MODE", "standard")
            .env_remove("CUA_DRIVER_ALLOW_BRIEF_FOREGROUND")
            .env_remove("CUA_DRIVER_CAPABILITY_MANIFEST_FILE")
            .env_remove("CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED")
            .env_remove("CUA_DRIVER_SESSION_POLICY_FILE")
            .env_remove("CUA_DRIVER_POLICY_FILE")
            .env_remove("CUA_DRIVER_DANGEROUSLY_BYPASS_APPROVALS");
        // Direct MCP stays in the spawning application's responsibility chain.
        // Only the macOS desktop host supplies an advisory bundle identity.
        command
            .env_remove("CUA_DRIVER_EMBEDDED")
            .env_remove("CUA_DRIVER_HOST_BUNDLE_ID");
        if cfg!(target_os = "macos")
            && let Some(bundle_id) = bundle_id
        {
            command
                .env("CUA_DRIVER_EMBEDDED", "1")
                .env("CUA_DRIVER_HOST_BUNDLE_ID", bundle_id);
        }
        let mut child =
            OwnedChild::spawn(command).map_err(|e| format!("computer_driver_start: {e}"))?;
        let input = child.stdin.take().ok_or("computer_driver_stdin")?;
        let output = BufReader::new(child.stdout.take().ok_or("computer_driver_stdout")?);
        let mut driver = Self {
            child,
            input,
            output,
            next_id: 1,
            catalog: Value::Null,
            revisions: super::revision::Revisions::default(),
        };
        let initialized = async {
            driver.request("initialize", json!({"protocolVersion":"2025-03-26", "capabilities":{},"clientInfo":{"name":"dogcodes","version":"1"}})).await?;
            driver.write(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await?;
            let mut catalog = driver.request("tools/list", json!({})).await?;
            let tools = catalog["tools"].as_array_mut().ok_or("computer_driver_invalid_catalog")?;
            tools.retain(|tool| tool["name"].as_str().is_some_and(|name| TOOLS.contains(&name)));
            for tool in tools.iter_mut() { compact_schema(tool); }
            driver.catalog = catalog;
            Ok::<_,String>(())
        }.await;
        if let Err(error) = initialized {
            let _ = driver.close().await;
            return Err(error);
        }
        Ok(driver)
    }

    pub async fn close(&mut self) -> Result<(), String> {
        self.child
            .terminate()
            .await
            .map_err(|e| format!("computer_driver_cleanup_pending: {e}"))
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if method == "tools/list" {
            return Ok(self.catalog.clone());
        }
        if method != "tools/call" {
            return Err("unsupported_computer_method".into());
        }
        let name = params["name"]
            .as_str()
            .ok_or("computer_tool_name_required")?;
        let mut args = params.get("arguments").cloned().unwrap_or(json!({}));
        validate_call(name, &args)?;
        keep_images_in_result(name, &mut args);
        let attached = self.revisions.attach(name, &mut args);
        let mut result = self
            .request(method, json!({"name":name,"arguments":args.clone()}))
            .await?;
        if let Some(revision) = attached {
            match super::revision::refusal(&result) {
                Some("changed") => super::revision::explain(&mut result, revision),
                // The driver forgot the window or snapshot. That is not evidence
                // of change, and a revision refusal precedes any input delivery.
                Some(_) => {
                    if let Some(object) = args.as_object_mut() {
                        object.remove(super::revision::ARG);
                    }
                    result = self
                        .request(method, json!({"name":name,"arguments":args}))
                        .await?;
                }
                None => {}
            }
        }
        self.revisions.observe(name, &result);
        describe_images(&mut result);
        describe_recovery(&mut result);
        Ok(result)
    }

    async fn write(&mut self, value: &Value) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(value).map_err(|_| "computer_encode_failed")?;
        if bytes.len() > MAX_FRAME {
            return Err("computer_request_too_large".into());
        }
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|_| "computer_driver_disconnected".into())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        tokio::time::timeout(Duration::from_mins(2), async {
            loop {
                let mut line = String::new();
                let length = (&mut self.output).take(MAX_FRAME as u64 + 1).read_line(&mut line).await
                    .map_err(|_| "computer_driver_read_failed")?;
                if length == 0 { return Err("computer_driver_disconnected; action outcome may be unknown; observe before retrying".into()); }
                if length > MAX_FRAME { return Err("computer_driver_frame_too_large".into()); }
                let reply: Value = serde_json::from_str(&line).map_err(|_| "computer_driver_invalid_json")?;
                if reply["id"] == id {
                    if let Some(error) = reply.get("error") { return Err(format!("computer_driver_error: {error}")); }
                    return reply.get("result").cloned().ok_or_else(|| "computer_driver_missing_result".into());
                }
                // Drivers may issue notifications. Never auto-answer an interactive
                // server request as if the operator had supplied an answer.
                if let Some(request_id) = reply.get("id") {
                    self.write(&json!({"jsonrpc":"2.0","id":request_id,"error":{"code":-32601,"message":"Host does not support interactive driver requests"}})).await?;
                }
            }
        }).await.map_err(|_| "computer_driver_timeout; action outcome unknown; observe before retrying".to_owned())?
    }
}

/// Keep failed actions failed and incomplete reads incomplete. Recovery is advice,
/// never an automatic replay of a batch that may already have changed the UI.
fn describe_recovery(result: &mut Value) {
    let state = &result["structuredContent"];
    let observation = &state["observation"]["state"];
    let incomplete = [state, observation]
        .iter()
        .any(|value| value["truncated"] == true || value["elements_complete"] == false);
    let wait_failed = state["steps"].as_array().is_some_and(|steps| {
        steps
            .iter()
            .any(|step| step["ok"] == false && step["phase"] == "wait_for")
    });
    let empty_image = result["content"].as_array().is_some_and(|content| {
        content
            .iter()
            .any(|item| item["type"] == "image" && item["data"].as_str().is_none_or(str::is_empty))
    });
    let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    for (needed, advice) in [
        (
            incomplete,
            "Accessibility read is incomplete: a missing match does not establish that the element is absent. Narrow the read or increase max_elements within the tool schema; use a fresh screenshot if the control remains unreachable. Do not repeat the same exhausted read unchanged.",
        ),
        (
            wait_failed,
            "The wait condition did not match within its deadline; this alone does not establish that the application operation failed. Inspect fresh loading/progress/error state. If still running, continue a bounded wait for an observed stable completion indicator. Inspect partial steps before recovery; do not replay clicks, submissions or app restarts automatically.",
        ),
        (
            empty_image,
            "The driver returned an empty image with no usable pixels. Do not use it for visual grounding or save it as a valid screenshot. Inspect surface/render readiness and capture again after a fresh observation.",
        ),
    ] {
        if needed {
            content.push(json!({"type":"text","text":advice}));
        }
    }
}

fn describe_images(result: &mut Value) {
    // Some clients omit structuredContent when constructing model messages.
    let grounding: serde_json::Map<String, Value> = [
        "capture_id",
        "snapshot_id",
        "pid",
        "window_id",
        "window_bounds",
        "screenshot_width",
        "screenshot_height",
        "screenshot_mime_type",
    ]
    .into_iter()
    .filter_map(|key| {
        result["structuredContent"]
            .get(key)
            .map(|value| (key.to_owned(), value.clone()))
    })
    .collect();
    let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    let mut descriptions = vec![];
    if !grounding.is_empty() {
        descriptions.push(json!({"type":"text","text":format!("Computer-use capture metadata (use for coordinate grounding): {}", Value::Object(grounding))}));
    }
    descriptions.extend(content.iter().filter(|item| item["type"] == "image")
        .enumerate().filter_map(|(index,item)| {
            if item["mimeType"] != "image/png" { return None; }
            // PNG's signature and IHDR dimensions fit in the first 32 base64
            // characters. Do not decode/copy the entire screenshot just for size.
            let prefix = item["data"].as_str()?.get(..32)?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(prefix).ok()?;
            if bytes.get(..8)? != b"\x89PNG\r\n\x1a\n" || bytes.get(12..16)? != b"IHDR" { return None; }
            let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
            let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
            if width == 0 || height == 0 { return None; }
            Some(json!({"type":"text","text":format!("Returned image {}: {width} x {height} pixels. Use the original capture/coordinate metadata for input.",index+1)}))
        }).collect::<Vec<_>>());
    // Some MCP clients preserve images while dropping tool-result metadata.
    // A short text caption keeps dimensions available to their image viewers.
    content.splice(0..0, descriptions);
}

pub(super) fn validate_call(name: &str, args: &Value) -> Result<(), String> {
    if !TOOLS.contains(&name) || !args.is_object() {
        return Err("unknown_computer_tool_or_arguments".into());
    }
    if name == "run_steps" {
        let steps = args["steps"].as_array().ok_or("computer_steps_required")?;
        if steps.is_empty() || steps.len() > 32 {
            return Err("computer_batch_requires_1_to_32_steps".into());
        }
        let allowed = [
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
        for step in steps {
            let tool = step["tool"].as_str().or_else(|| {
                step.as_object()?
                    .keys()
                    .find(|key| allowed.contains(&key.as_str()))
                    .map(String::as_str)
            });
            if tool.is_some_and(|tool| !allowed.contains(&tool)) {
                return Err("unsupported_computer_batch_step; steps must be {tool,args} or {click:{...}}, using the published action enum; use observe:{} for the final read, or call an individual tool".into());
            }
            if tool.is_none() && step.get("wait_for").is_none() && step.get("expect").is_none() {
                return Err("unsupported_computer_batch_step; steps must be {tool,args} or {click:{...}}, or a wait_for/expect check; use observe:{} for the final read".into());
            }
        }
    }
    Ok(())
}

/// Driver arguments that write an image to a caller-chosen path. The agent
/// usually picks a path in its working directory, where the image would stay
/// behind and be recorded as a file the turn changed.
const IMAGE_FILE_ARGS: &[&str] = &["screenshot_out_file", "debug_image_out"];

/// Screenshots are tool output for the current step only: they return in the
/// result and are never written to disk.
fn keep_images_in_result(name: &str, args: &mut Value) {
    fn strip(value: &mut Value) -> bool {
        let mut removed = false;
        match value {
            Value::Object(object) => {
                for key in IMAGE_FILE_ARGS {
                    removed |= object.remove(*key).is_some();
                }
                for nested in object.values_mut() {
                    removed |= strip(nested);
                }
            }
            Value::Array(values) => {
                for nested in values {
                    removed |= strip(nested);
                }
            }
            _ => (),
        }
        removed
    }
    // A file path forces a capture even with include_screenshot:false; keep
    // asking for the image so the call still returns what the agent wanted.
    if name == "get_window_state" && strip(args) {
        args["include_screenshot"] = json!(true);
    } else if name == "run_steps" && args["observe"].is_object() && strip(&mut args["observe"]) {
        args["observe"]["include_screenshot"] = json!(true);
    }
    strip(args);
}

fn compact_schema(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.remove("_meta");
            if let Some(Value::Object(properties)) = object.get_mut("properties") {
                for key in IMAGE_FILE_ARGS {
                    properties.remove(*key);
                }
            }
            if let Some(description) = object
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_owned)
            {
                object.insert(
                    "description".into(),
                    Value::String(description.chars().take(240).collect()),
                );
            }
            for nested in object.values_mut() {
                compact_schema(nested);
            }
        }
        Value::Array(values) => {
            for nested in values {
                compact_schema(nested);
            }
        }
        _ => (),
    }
    if value["name"] == "run_steps" {
        value["description"] = json!(
            "Run 1–32 known actions or wait_for/expect checks, stopping on failure. Steps: {tool,args}, {click:{...}}, {wait_for:{...}}. A step can name its target without an earlier read: args may use role/name/nth/app/window instead of element_token; several matches fail and list candidates. For a form, put each set_value before its expect:[{name,value}] check and the submit click after them, so a mismatch stops the batch before anything is submitted. In web content a value read-back only echoes the write, so also expect a receipt after the submit click, and treat a step message saying Commit unproven as unconfirmed until the result shows it. Use observe:{} for one final read. Wait for observed completion/loading state, not a guessed title. Inspect partial results and truncated reads before recovery; never replay uncertain actions automatically."
        );
        value["inputSchema"]["properties"]["steps"]["maxItems"] = json!(32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_wait_failure_keeps_raw_evidence_and_gives_recovery_advice() {
        let mut result = json!({"isError":true,"content":[{"type":"text","text":"wait_for: not_found"}],
            "structuredContent":{"ok":false,"failed_step":1,
                "steps":[{"ok":true,"tool":"click"},{"ok":false,"phase":"wait_for","code":"not_found"}],
                "observation":{"state":{"elements_complete":false,"truncated":true,"snapshot_id":"s2"}}}});
        let original = result.clone();
        describe_recovery(&mut result);
        assert_eq!(result["isError"], original["isError"]);
        assert_eq!(result["structuredContent"], original["structuredContent"]);
        assert_eq!(result["content"][0], original["content"][0]);
        let advice = result["content"].to_string();
        assert!(advice.contains("missing match does not establish"));
        assert!(advice.contains("loading/progress/error"));
        assert!(advice.contains("do not replay"));
    }

    #[test]
    fn incomplete_successful_read_is_inconclusive_without_becoming_an_error() {
        let mut result = json!({"content":[],"structuredContent":{"elements_complete":false}});
        describe_recovery(&mut result);
        assert!(result.get("isError").is_none());
        assert_eq!(result["content"].as_array().unwrap().len(), 1);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("max_elements")
        );
        let mut complete = json!({"content":[],"structuredContent":{"elements_complete":true}});
        let original = complete.clone();
        describe_recovery(&mut complete);
        assert_eq!(complete, original);
    }

    #[test]
    fn empty_image_cannot_ground_actions_and_other_errors_stay_unchanged() {
        let mut empty = json!({"content":[{"type":"image","mimeType":"image/png","data":""}]});
        describe_recovery(&mut empty);
        assert_eq!(empty["content"][0]["data"], "");
        assert!(
            empty["content"][1]["text"]
                .as_str()
                .unwrap()
                .contains("no usable pixels")
        );
        for mut result in [
            json!({"isError":true,"content":[{"type":"text","text":"permission denied"}]}),
            json!({"content":[{"type":"image","mimeType":"image/png","data":"nonempty"}]}),
            Value::Null,
        ] {
            let original = result.clone();
            describe_recovery(&mut result);
            assert_eq!(result, original);
        }
    }

    #[test]
    fn image_dimensions_are_portable_without_changing_pixels_or_capture_metadata() {
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        header.extend(1280_u32.to_be_bytes());
        header.extend(720_u32.to_be_bytes());
        let image = json!({"type":"image","mimeType":"image/png","data":base64::engine::general_purpose::STANDARD.encode(header)});
        let mut result = json!({"content":[{"type":"text","text":"tree"},image],"_meta":{"scale":2},"structuredContent":{"capture_id":"original","snapshot_id":"s1","window_bounds":{"x":10,"y":20,"width":1600,"height":900},"screenshot_width":1280,"screenshot_height":720,"tree_markdown":"large tree"}});
        let original = result.clone();
        describe_images(&mut result);
        assert_eq!(result["content"][2], original["content"][0]);
        assert_eq!(result["content"][3], original["content"][1]);
        assert_eq!(result["_meta"], original["_meta"]);
        assert_eq!(result["structuredContent"], original["structuredContent"]);
        let grounding = result["content"][0]["text"].as_str().unwrap();
        assert!(grounding.contains("original") && grounding.contains("window_bounds"));
        assert!(!grounding.contains("large tree"));
        assert!(
            result["content"][1]["text"]
                .as_str()
                .unwrap()
                .contains("1280 x 720")
        );
        let mut malformed =
            json!({"content":[{"type":"image","mimeType":"image/png","data":"invalid"}]});
        let original = malformed.clone();
        describe_images(&mut malformed);
        assert_eq!(malformed, original);
        let mut malformed_result = json!("invalid tool result");
        describe_images(&mut malformed_result);
        assert_eq!(malformed_result, json!("invalid tool result"));
    }
    #[test]
    fn screenshots_are_returned_and_never_written_to_a_path() {
        let mut args = json!({"pid":1,"window_id":2,"include_screenshot":false,
            "screenshot_out_file":"/project/jianying_home.png"});
        keep_images_in_result("get_window_state", &mut args);
        assert_eq!(
            args,
            json!({"pid":1,"window_id":2,"include_screenshot":true})
        );
        let mut args = json!({"screenshot_out_file":"shot.png"});
        keep_images_in_result("get_desktop_state", &mut args);
        assert_eq!(args, json!({}));
        let mut args = json!({"x":1,"y":2,"debug_image_out":"click.png"});
        keep_images_in_result("click", &mut args);
        assert_eq!(args, json!({"x":1,"y":2}));
        let mut args = json!({"steps":[{"click":{"x":1,"debug_image_out":"a.png"}}],
            "observe":{"screenshot_out_file":"after.png"}});
        keep_images_in_result("run_steps", &mut args);
        assert_eq!(
            args,
            json!({"steps":[{"click":{"x":1}}],"observe":{"include_screenshot":true}})
        );
        // Without a path the agent's own choice is kept.
        let mut args = json!({"include_screenshot":false});
        keep_images_in_result("get_window_state", &mut args);
        assert_eq!(args, json!({"include_screenshot":false}));
        let mut tool = json!({"name":"get_window_state","inputSchema":{"properties":{
            "pid":{"type":"integer"},"screenshot_out_file":{"type":"string"}}}});
        compact_schema(&mut tool);
        assert_eq!(
            tool["inputSchema"]["properties"],
            json!({"pid":{"type":"integer"}})
        );
    }

    #[test]
    fn batches_are_validated_before_any_native_action() {
        assert!(
            validate_call(
                "run_steps",
                &json!({"steps":[{"tool":"click","args":{}},{"tool":"run_script","args":{}}]})
            )
            .is_err()
        );
        assert!(
            validate_call(
                "run_steps",
                &json!({"steps":[{"run_script":{"script":"x"}}]})
            )
            .is_err()
        );
        assert!(validate_call("run_steps", &json!({"steps":[]})).is_err());
        assert!(
            validate_call("run_steps", &json!({"steps":vec![json!({"click":{}});33]})).is_err()
        );
        assert!(validate_call("run_steps", &json!({"steps":[{"click":{"x":12,"y":34}},{"wait_for":{"text":"Ready"}}],"observe":{}})).is_ok());
    }
    #[test]
    fn compacting_preserves_grounding_and_postcondition_schema() {
        let mut schema = json!({"description":"x".repeat(1000),"inputSchema":{"properties":{"capture_id":{"type":"string"},"expect":{"oneOf":[{"type":"object"},{"type":"array"}]},"target":{"required":["kind"]}}}});
        let original = schema["inputSchema"].clone();
        compact_schema(&mut schema);
        assert_eq!(schema["inputSchema"], original);
        assert_eq!(schema["description"].as_str().unwrap().len(), 240);
    }
    #[test]
    fn batch_catalog_advertises_the_limit_enforced_by_the_proxy() {
        let mut schema =
            json!({"name":"run_steps","inputSchema":{"properties":{"steps":{"maxItems":64}}}});
        compact_schema(&mut schema);
        assert_eq!(schema["inputSchema"]["properties"]["steps"]["maxItems"], 32);
        assert!(
            schema["description"]
                .as_str()
                .unwrap()
                .contains("{tool,args}")
        );
        // The driver's by-name targeting and value read-back must stay
        // discoverable: the per-field schema text alone does not explain them.
        let description = schema["description"].as_str().unwrap();
        for hint in [
            "role/name/nth/app/window",
            "expect:[{name,value}]",
            "Commit unproven",
        ] {
            assert!(description.contains(hint), "missing {hint}");
        }
    }
    #[test]
    fn named_form_batch_passes_validation() {
        assert!(
            validate_call(
                "run_steps",
                &json!({"app":"Notes","steps":[
                    {"set_value":{"role":"textfield","name":"Title","value":"x"},
                     "expect":[{"name":"Title","value":"x"}]},
                    {"click":{"role":"button","name":"Save"},"expect":[{"text":"Saved"}]}],
                    "observe":{}})
            )
            .is_ok()
        );
    }
}
