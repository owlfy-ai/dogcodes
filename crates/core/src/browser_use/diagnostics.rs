use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
pub(super) struct Events {
    pub console: VecDeque<Value>,
    pub network: VecDeque<Value>,
    pub dialog: Option<Value>,
    pub frames: HashMap<String, (String, String)>,
}

fn push(rows: &mut VecDeque<Value>, row: Value) {
    if rows.len() >= 100 {
        rows.pop_front();
    }
    rows.push_back(row);
}

fn brief(value: &Value) -> String {
    let text = value.as_str().unwrap_or_default();
    let lower = text.to_ascii_lowercase();
    if [
        "bearer ",
        "password",
        "authorization",
        "cookie",
        "secret",
        "token",
        "api_key",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        return "[redacted]".into();
    }
    text.chars().take(300).collect()
}

fn path(url: &Value) -> String {
    url.as_str()
        .and_then(|s| url::Url::parse(s).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map(|url| {
            format!("{}{}", url.origin().ascii_serialization(), url.path())
                .chars()
                .take(400)
                .collect()
        })
        .unwrap_or_default()
}

impl Events {
    pub fn observe(&mut self, event: &Value) {
        let p = &event["params"];
        match event["method"].as_str().unwrap_or_default() {
            "Target.attachedToTarget" if p["targetInfo"]["type"] == "iframe" => {
                if let (Some(id), Some(session), Some(parent)) = (
                    p["targetInfo"]["targetId"].as_str(),
                    p["sessionId"].as_str(),
                    event["sessionId"].as_str(),
                ) {
                    self.frames
                        .insert(id.into(), (session.into(), parent.into()));
                }
            }
            "Target.detachedFromTarget" => self.frames.retain(|_, (session, parent)| {
                p["sessionId"] != *session && p["sessionId"] != *parent
            }),
            "Page.javascriptDialogOpening" => {
                self.dialog = Some(
                    json!({"type":p["type"],"message":brief(&p["message"]),"session":event["sessionId"]}),
                );
            }
            "Page.javascriptDialogClosed" => self.dialog = None,
            "Runtime.consoleAPICalled" => {
                let args: Vec<_> = p["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(5)
                    .map(|arg| match &arg["value"] {
                        Value::Number(_) | Value::Bool(_) => arg["value"].to_string(),
                        Value::String(_) => brief(&arg["value"]),
                        _ => brief(&arg["description"]),
                    })
                    .collect();
                push(
                    &mut self.console,
                    json!({"level":p["type"],"message":args.join(" ").chars().take(500).collect::<String>()}),
                );
            }
            "Runtime.exceptionThrown" => push(
                &mut self.console,
                json!({"level":"error","message":brief(&p["exceptionDetails"]["exception"]["description"])}),
            ),
            "Network.requestWillBeSent" => {
                let url = path(&p["request"]["url"]);
                if !url.is_empty() {
                    push(
                        &mut self.network,
                        json!({"id":p["requestId"],"url":url,"method":p["request"]["method"],"kind":p["type"]}),
                    );
                }
            }
            "Network.responseReceived" | "Network.loadingFailed" => {
                if let Some(row) = self
                    .network
                    .iter_mut()
                    .rev()
                    .find(|r| r["id"] == p["requestId"])
                {
                    if p["errorText"].is_string() {
                        row["error"] = json!(brief(&p["errorText"]));
                    } else {
                        row["status"] = p["response"]["status"].clone();
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_bound_storage_and_omit_private_request_fields() {
        let mut events = Events::default();
        for id in 0..130 {
            events.observe(&json!({"method":"Network.requestWillBeSent","params":{
                "requestId":id, "request":{"url":"https://example.org/path?q=private#private",
                "headers":{"Authorization":"private"},"postData":"private","method":"POST"}
            }}));
        }
        events.observe(&json!({"method":"Network.responseReceived","params":{"requestId":129,"response":{"status":422}}}));
        assert_eq!(events.network.len(), 100);
        assert_eq!(events.network[99]["status"], 422);
        assert_eq!(events.network[99]["url"], "https://example.org/path");
        assert!(!json!(events.network).to_string().contains("private"));
        events.observe(&json!({"method":"Runtime.consoleAPICalled","params":{"type":"log","args":[{"value":"Bearer private"}]}}));
        assert_eq!(events.console[0]["message"], "[redacted]");
    }
}
