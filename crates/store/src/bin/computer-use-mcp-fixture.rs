//! Hermetic MCP fixture: no desktop capture or native input.
use serde_json::{Value, json};
use std::io::{BufRead, Write};

/// A fake form window for `run_steps`, with the driver's documented by-name
/// targeting and `expect` checks. Step messages copy the wording observed from
/// cua-driver 0.76.3 on a web field; the rest follows the driver's description, so it proves the proxy's handling and the audit
/// shape, not real application behaviour.
///
/// Fields: `Title`, `Subtitle`, `Notes` (text fields) and a `Save` button.
/// A value starting with `!drop:` is accepted but never committed, like an
/// application that ignores the write. `Save` shows the text `Saved` only when
/// `Title` holds a non-empty value.
#[derive(Default)]
struct Form {
    values: std::collections::BTreeMap<&'static str, String>,
    saved: bool,
}
const FIELDS: [&str; 3] = ["Title", "Subtitle", "Notes"];

impl Form {
    fn step(&mut self, step: &Value) -> Result<Value, (&'static str, Value)> {
        let (tool, args) = split(step);
        if let Some(tool) = tool {
            let name = args["name"].as_str();
            match tool {
                "set_value" => {
                    let name = name.ok_or(("missing_target", json!({})))?;
                    let field = Self::resolve(name, args["nth"].as_u64())?;
                    let value = args["value"].as_str().unwrap_or("");
                    let committed = !value.starts_with("!drop:");
                    if committed {
                        self.values.insert(field, value.into());
                    }
                    self.saved = false;
                    return Ok(
                        json!({"ok":true,"tool":tool,"message":if committed {"Sent (unverified) AXValue on [3] AXTextField. Commit unproven: web content echoes an AXValue write through accessibility whether or not the page took it."} else {"Sent (unverified) AXValue on [3] AXTextField."}}),
                    );
                }
                "click" if name == Some("Save") => {
                    self.saved = self.values.get("Title").is_some_and(|v| !v.is_empty());
                    return Ok(json!({"ok":true,"tool":tool}));
                }
                "click" | "type_text" | "press_key" | "hotkey" => {
                    return Ok(json!({"ok":true,"tool":tool}));
                }
                _ => return Err(("unsupported_tool", json!({}))),
            }
        }
        Ok(json!({"ok":true,"tool":null}))
    }
    /// Exact name wins over a substring; several matches list the candidates.
    fn resolve(name: &str, nth: Option<u64>) -> Result<&'static str, (&'static str, Value)> {
        let lower = name.to_lowercase();
        let exact: Vec<_> = FIELDS
            .iter()
            .filter(|f| f.to_lowercase() == lower)
            .collect();
        let found: Vec<_> = if exact.is_empty() {
            FIELDS
                .iter()
                .filter(|f| f.to_lowercase().contains(&lower))
                .collect()
        } else {
            exact
        };
        match (found.len(), nth) {
            (0, _) => Err(("not_found", json!({}))),
            (1, _) => Ok(found[0]),
            (_, Some(n)) if usize::try_from(n).is_ok_and(|n| n < found.len()) => {
                Ok(found[usize::try_from(n).unwrap_or(0)])
            }
            _ => Err(("ambiguous", json!({"candidates":found}))),
        }
    }
    fn holds(&self, check: &Value) -> bool {
        if let Some(text) = check["text"].as_str() {
            return text == "Saved" && self.saved;
        }
        let Some(name) = check["name"].as_str() else {
            return false;
        };
        let Ok(field) = Self::resolve(name, check["nth"].as_u64()) else {
            return false;
        };
        let value = self.values.get(field).map_or("", String::as_str);
        check["value"].as_str().is_none_or(|want| want == value)
            && check["value_contains"]
                .as_str()
                .is_none_or(|part| value.contains(part))
    }
    fn run(&mut self, args: &Value) -> Value {
        let mut report = vec![];
        let mut failed = None;
        for (index, step) in args["steps"].as_array().into_iter().flatten().enumerate() {
            let outcome = if split(step).0.is_some() {
                self.step(step)
            } else {
                Ok(json!({"ok":true,"tool":null}))
            };
            let outcome = outcome.and_then(|done| {
                let checks = step["expect"].as_array().cloned().unwrap_or_default();
                match checks.iter().find(|check| !self.holds(check)) {
                    Some(_) => Err(("expect", json!({}))),
                    None => Ok(done),
                }
            });
            match outcome {
                Ok(done) => report.push(done),
                Err((code, extra)) => {
                    let phase = if code == "expect" { "expect" } else { "find" };
                    report.push(json!({"ok":false,"phase":phase,"code":code,"detail":extra}));
                    failed = Some(index);
                    break;
                }
            }
        }
        let observation = args["observe"].is_object().then(|| {
            json!({"state":{"snapshot_id":"fixture:form","elements_complete":true,"truncated":false}})
        });
        json!({"content":[{"type":"text","text":"run_steps"}],"isError":failed.is_some(),
            "structuredContent":{"ok":failed.is_none(),"failed_step":failed,"steps":report,"observation":observation}})
    }
}

/// A step's tool and arguments, in the driver's three spellings.
fn split(step: &Value) -> (Option<&str>, Value) {
    if let Some(tool) = step["tool"].as_str() {
        let args = step.get("args").filter(|a| !a.is_null()).unwrap_or(step);
        return (Some(tool), args.clone());
    }
    for tool in ["click", "set_value", "type_text", "press_key", "hotkey"] {
        if let Some(args) = step.get(tool) {
            return (Some(tool), args.clone());
        }
    }
    (None, Value::Null)
}

fn main() {
    let mut form = Form::default();
    let home =
        std::path::PathBuf::from(std::env::var_os("CUA_DRIVER_RS_HOME").expect("fixture home"));
    std::fs::create_dir_all(&home).unwrap();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let request: Value = serde_json::from_str(&line).unwrap();
        let Some(id) = request.get("id") else {
            continue;
        };
        let result = match request["method"].as_str().unwrap_or("") {
            "initialize" => {
                json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}})
            }
            "tools/list" => {
                json!({"tools":(["get_window_state","click","run_script"].iter().map(|name|json!({"name":name,"description":"fixture","inputSchema":{"type":"object","properties":{}}})).collect::<Vec<_>>())})
            }
            "tools/call" => {
                let args = &request["params"]["arguments"];
                if request["params"]["name"] == "run_steps" {
                    form.run(args)
                } else if request["params"]["name"] == "click" {
                    std::fs::write(home.join("in-flight"), "yes").unwrap();
                    if let Some(delay) = args["delay_ms"].as_u64() {
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                    }
                    let path = home.join("effects");
                    let count = std::fs::read_to_string(&path)
                        .ok()
                        .and_then(|text| text.parse::<u64>().ok())
                        .unwrap_or(0);
                    std::fs::write(path, (count + 1).to_string()).unwrap();
                    json!({"content":[{"type":"text","text":"clicked"}],"structuredContent":{"effect":"confirmed"},"isError":false})
                } else {
                    json!({"content":[{"type":"image","mimeType":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a1XcAAAAASUVORK5CYII="},{"type":"text","text":"fixture state"}],"structuredContent":{"snapshot_id":"fixture:1"},"isError":false})
                }
            }
            _ => json!({}),
        };
        println!("{}", json!({"jsonrpc":"2.0","id":id,"result":result}));
        std::io::stdout().flush().unwrap();
    }
}
