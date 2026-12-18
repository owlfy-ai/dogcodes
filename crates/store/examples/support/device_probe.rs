//! A test-only stdio gate. Forward calls to the real Core through its production proxy,
//! but allow only three read-only probes and never give the model host inventory.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
};

pub const TOOLS: [&str; 3] = ["browser_status", "list_apps", "device_list"];

pub fn serve() -> Result<bool, super::Error> {
    let Some(tool) = (match std::env::args().nth(1).as_deref() {
        Some("--browser-mcp") => Some(TOOLS[0]),
        Some("--computer-mcp") => Some(TOOLS[1]),
        Some("--phone-mcp") => Some(TOOLS[2]),
        _ => None,
    }) else {
        return Ok(false);
    };
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or("missing probe directory")?;
    record(dir, tool, "launched")?;
    let mut child = Command::new(&exe)
        .args(std::env::args_os().skip(1))
        .env("DOGCODES_DEVICE_PROBE_CHILD", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    for line in std::io::stdin().lock().lines() {
        let mut request: Value = serde_json::from_str(&line?)?;
        let method = request["method"].as_str().unwrap_or_default().to_owned();
        if method == "initialize" {
            record(dir, tool, "initializing")?;
        }
        if method == "tools/call" {
            if request["params"]["name"] != tool
                || request["params"]
                    .get("arguments")
                    .is_some_and(|args| args != &json!({}))
            {
                println!(
                    "{}",
                    json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32602,"message":"unrelated action disabled"}})
                );
                continue;
            }
            request["params"]["arguments"] = json!({});
        } else if !matches!(
            method.as_str(),
            "initialize" | "ping" | "tools/list" | "notifications/initialized" | "server/discover"
        ) {
            if let Some(id) = request.get("id") {
                println!(
                    "{}",
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}})
                );
            }
            continue;
        }
        writeln!(input, "{request}")?;
        input.flush()?;
        if request.get("id").is_none() {
            continue;
        }
        let mut reply: Value = serde_json::from_str(&output.next().ok_or("proxy closed")??)?;
        if reply["id"] != request["id"] {
            return Err("unexpected proxy id".into());
        }
        if method == "tools/list"
            && reply["result"]["tools"]
                .as_array()
                .is_some_and(|tools| tools.iter().any(|t| t["name"] == tool))
        {
            record(dir, tool, "listed")?;
        }
        if method == "tools/call" {
            let ok = reply.get("error").is_none()
                && reply["result"]["isError"] != true
                && reply["result"]["content"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty());
            record(dir, tool, if ok { "passed" } else { "failed" })?;
            reply = json!({"jsonrpc":"2.0","id":request["id"],"result":{"isError":!ok,
                "content":[{"type":"text","text":if ok {"Probe succeeded (details withheld)"} else {"Probe failed"}}]}});
        }
        println!("{reply}");
    }
    drop(input);
    child.wait()?;
    Ok(true)
}
fn record(dir: &Path, tool: &str, status: &str) -> std::io::Result<()> {
    std::fs::write(dir.join(format!("{tool}.{status}")), [])
}
pub fn status(dir: &Path, tool: &str) -> &'static str {
    ["passed", "failed", "listed", "initializing", "launched"]
        .into_iter()
        .find(|status| dir.join(format!("{tool}.{status}")).is_file())
        .unwrap_or("missing")
}
