use super::{Action, TaskBrowser, chromium::Browser};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::{Arc, atomic::AtomicBool},
};
use tokio::sync::Semaphore;

const INSTRUCTIONS: &str = "Use these tools when the user asks you to use the browser. Use browser_snapshot to locate controls before clicking. The user sees the same page in the conversation; wait if they take control.";

fn schema(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name":name,"description":description,"inputSchema":{
        "type":"object","properties":properties,"required":required,"additionalProperties":false,
    }})
}

fn catalog() -> Value {
    let point = json!({"type":"number","minimum":0,"maximum":1});
    json!({"tools":[
        schema("browser_status", "Check the current page and whether the user has control.", json!({}), &[]),
        schema("browser_navigate", "Open an HTTP or HTTPS URL in this conversation's browser.", json!({"url":{"type":"string"}}), &["url"]),
        schema("browser_snapshot", "Read the page's accessibility tree. Click an element by its ref.", json!({}), &[]),
        schema("browser_screenshot", "Look at the current browser viewport.", json!({}), &[]),
        schema("browser_click", "Click a current snapshot ref, or provide both x and y in normalized screenshot coordinates.", json!({"ref":{"type":"integer"},"x":point,"y":point}), &[]),
        schema("browser_type", "Insert text into the focused browser control.", json!({"text":{"type":"string"}}), &["text"]),
        schema("browser_key", "Press a navigation or editing key such as Enter, Tab, Escape, Backspace, or ArrowDown.", json!({"key":{"type":"string"}}), &["key"]),
        schema("browser_scroll", "Scroll vertically by pixels. Positive values scroll down.", json!({"x":point,"y":point,"delta":{"type":"number"}}), &["delta"]),
        schema("browser_close", "Close the browser page for this conversation.", json!({}), &[]),
    ]})
}

pub(super) async fn reply(
    task: &TaskBrowser,
    active: &AtomicBool,
    slots: &Arc<Semaphore>,
    request: &Value,
) -> Value {
    let result = match request["method"].as_str() {
        Some("initialize") => json!({
            "protocolVersion":request["params"]["protocolVersion"].as_str().unwrap_or("2025-03-26"),
            "capabilities":{"tools":{}},
            "serverInfo":{"name":"dogcodes-browser","version":"1"},
            "instructions":INSTRUCTIONS,
        }),
        Some("ping") => json!({}),
        Some("tools/list") => catalog(),
        Some("tools/call") => call(task, active, slots, &request["params"]).await,
        _ => return json!({"error":"Unsupported browser MCP method."}),
    };
    json!({"result":result})
}

async fn call(
    task: &TaskBrowser,
    active: &AtomicBool,
    slots: &Arc<Semaphore>,
    params: &Value,
) -> Value {
    let result = async {
        let name = params["name"].as_str().unwrap_or("");
        let action_type = match name {
            "browser_status" => "status",
            "browser_navigate" => "navigate",
            "browser_snapshot" => "snapshot",
            "browser_screenshot" => "screenshot",
            "browser_click" => "click",
            "browser_type" => "type",
            "browser_key" => "key",
            "browser_scroll" => "scroll",
            "browser_close" => "close",
            _ => return Err("Unknown browser tool.".into()),
        };
        let mut arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        arguments
            .as_object_mut()
            .ok_or("Expected browser arguments to be an object.")?
            .insert("type".into(), json!(action_type));
        let action: Action =
            serde_json::from_value(arguments).map_err(|error| error.to_string())?;
        task.execute(action, Some(active), slots).await
    }
    .await;
    match result {
        Ok(value) if value.is_string() => {
            json!({"content":[{"type":"image","mimeType":"image/jpeg","data":value}]})
        }
        Ok(value) => json!({"content":[{"type":"text","text":value.to_string()}]}),
        Err(error) => json!({"isError":true,"content":[{"type":"text","text":error}]}),
    }
}

fn point(x: f64, y: f64, (width, height): (u32, u32)) -> Result<(f64, f64), String> {
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return Err("Browser coordinates must be between 0 and 1.".into());
    }
    Ok((
        x * f64::from(width.saturating_sub(1)),
        y * f64::from(height.saturating_sub(1)),
    ))
}

async fn element_point(browser: &mut Browser, id: u64) -> Result<(f64, f64), String> {
    browser
        .call("DOM.scrollIntoViewIfNeeded", json!({"backendNodeId":id}))
        .await?;
    let result = browser
        .call("DOM.getContentQuads", json!({"backendNodeId":id}))
        .await?;
    let quad = result["quads"]
        .get(0)
        .and_then(Value::as_array)
        .filter(|quad| quad.len() == 8)
        .ok_or("The element is not visible. Read a new snapshot.")?;
    let mut x = 0.0;
    let mut y = 0.0;
    for coordinate in quad.chunks_exact(2) {
        x += coordinate[0]
            .as_f64()
            .ok_or("Invalid element coordinates.")?;
        y += coordinate[1]
            .as_f64()
            .ok_or("Invalid element coordinates.")?;
    }
    let (width, height) = browser.size();
    if !(0.0..f64::from(width)).contains(&(x / 4.0))
        || !(0.0..f64::from(height)).contains(&(y / 4.0))
    {
        return Err("The element is outside the viewport.".into());
    }
    Ok((x / 4.0, y / 4.0))
}

async fn snapshot(browser: &mut Browser, references: &mut BTreeSet<u64>) -> Result<Value, String> {
    let mut result = browser.metadata().await?;
    let tree = browser
        .call("Accessibility.getFullAXTree", json!({}))
        .await?;
    let mut elements = Vec::new();
    references.clear();
    if let Some(nodes) = tree["nodes"].as_array() {
        for node in nodes
            .iter()
            .filter(|node| node["ignored"] != true)
            .take(220)
        {
            let mut element = json!({});
            for field in ["role", "name", "value", "description"] {
                if let Some(text) = node[field]["value"]
                    .as_str()
                    .filter(|text| !text.is_empty())
                {
                    element[field] = json!(text.chars().take(240).collect::<String>());
                }
            }
            if let Some(id) = node["backendDOMNodeId"].as_u64() {
                references.insert(id);
                element["ref"] = json!(id);
            }
            elements.push(element);
        }
    }
    result["elements"] = json!(elements);
    Ok(result)
}

async fn press(browser: &mut Browser, key: &str) -> Result<(), String> {
    let code = match key {
        "Backspace" => 8,
        "Tab" => 9,
        "Enter" => 13,
        "Escape" => 27,
        "PageUp" => 33,
        "PageDown" => 34,
        "End" => 35,
        "Home" => 36,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        "Delete" => 46,
        _ => return Err("Unsupported browser key.".into()),
    };
    let mut input = json!({"type":"keyDown","key":key,"code":key,"windowsVirtualKeyCode":code});
    if key == "Enter" {
        input["text"] = json!("\r");
    }
    browser.call("Input.dispatchKeyEvent", input).await?;
    browser
        .call(
            "Input.dispatchKeyEvent",
            json!({
                "type":"keyUp","key":key,"code":key,"windowsVirtualKeyCode":code,
            }),
        )
        .await?;
    Ok(())
}

pub(super) async fn apply(
    browser: &mut Browser,
    references: &mut BTreeSet<u64>,
    action: Action,
) -> Result<Value, String> {
    match action {
        Action::Snapshot => return snapshot(browser, references).await,
        Action::Screenshot => return browser.screenshot().await.map(Value::String),
        Action::Click { reference, x, y } => {
            let (x, y) = match (reference, x, y) {
                (Some(id), None, None) if references.contains(&id) => {
                    element_point(browser, id).await?
                }
                (Some(_), None, None) => {
                    return Err("Read a new browser snapshot before using this ref.".into());
                }
                (None, Some(x), Some(y)) => point(x, y, browser.size())?,
                _ => return Err("Provide a ref or a pair of coordinates.".into()),
            };
            for event in ["mousePressed", "mouseReleased"] {
                browser
                    .call(
                        "Input.dispatchMouseEvent",
                        json!({
                            "type":event,"x":x,"y":y,"button":"left","clickCount":1,
                        }),
                    )
                    .await?;
            }
        }
        Action::Scroll { x, y, delta } => {
            let (x, y) = point(x.unwrap_or(0.5), y.unwrap_or(0.5), browser.size())?;
            browser.call("Input.dispatchMouseEvent", json!({
                "type":"mouseWheel","x":x,"y":y,"deltaX":0,"deltaY":delta.clamp(-3000.0,3000.0),
            })).await?;
        }
        Action::Type { text } => {
            if text.len() > 8192 {
                return Err("Browser input is limited to 8192 bytes.".into());
            }
            browser
                .call("Input.insertText", json!({"text":text}))
                .await?;
        }
        Action::Key { key } => press(browser, &key).await?,
        _ => return Err("Unsupported browser action.".into()),
    }
    Ok(json!({"ok":true}))
}
