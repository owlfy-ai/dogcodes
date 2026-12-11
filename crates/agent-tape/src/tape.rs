//! Tape format: one JSON object per line, one file per recorded process.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const TAPE_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Start {
        version: u32,
        args: Vec<String>,
    },
    /// Driver → agent (stdin).
    In(Line),
    /// Agent → driver (stdout).
    Out(Line),
    /// Agent diagnostics (stderr).
    Err {
        text: String,
    },
    /// `None`: the agent never exited on its own (it was killed or still running).
    Exit {
        code: Option<i32>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Line {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match serde_json::from_str::<Value>(raw) {
            Ok(frame) if frame.is_object() => Self {
                frame: Some(frame),
                text: None,
            },
            _ => Self {
                frame: None,
                text: Some(raw.to_owned()),
            },
        }
    }

    #[must_use]
    pub fn render(&self) -> String {
        match (&self.frame, &self.text) {
            (Some(frame), _) => frame.to_string(),
            (None, Some(text)) => text.clone(),
            (None, None) => String::new(),
        }
    }

    /// What a replayed input must agree on with its recording. Payloads are not
    /// compared: drivers legitimately vary paths, prompts and generated ids.
    #[must_use]
    pub fn key(&self) -> String {
        let Some(frame) = &self.frame else {
            return format!("text:{}", self.text.as_deref().unwrap_or_default());
        };
        if let Some(method) = frame["method"].as_str() {
            return format!("call:{method}");
        }
        if let Some(path) = response_id_path(frame) {
            return format!("reply:{}", frame.pointer(path).unwrap_or(&Value::Null));
        }
        if let Some(kind) = frame["type"].as_str() {
            let subtype = frame
                .pointer("/request/subtype")
                .or_else(|| frame.get("subtype"))
                .and_then(Value::as_str);
            return match subtype {
                Some(subtype) => format!("type:{kind}:{subtype}"),
                None => format!("type:{kind}"),
            };
        }
        format!("frame:{frame}")
    }

    /// The id the sender chose for a request the other side must answer.
    #[must_use]
    pub fn request_id(&self) -> Option<&Value> {
        let frame = self.frame.as_ref()?;
        if frame.get("method").is_some() {
            return frame.get("id");
        }
        if frame["type"] == "control_request" {
            return frame.get("request_id");
        }
        if response_id_path(frame).is_none() && frame["type"].is_string() {
            return frame.get("id");
        }
        None
    }

    /// Rewrites the id of a response so it answers the request actually sent.
    pub fn rewrite_response_id(&mut self, map: &[(Value, Value)]) {
        let Some(frame) = self.frame.as_mut() else {
            return;
        };
        let Some(path) = response_id_path(frame) else {
            return;
        };
        if let Some(id) = frame.pointer_mut(path)
            && let Some((_, actual)) = map.iter().find(|(recorded, _)| recorded == id)
        {
            *id = actual.clone();
        }
    }
}

/// JSON-RPC results/errors, Claude `control_response` and Pi `response`.
fn response_id_path(frame: &Value) -> Option<&'static str> {
    if frame.get("method").is_none()
        && frame.get("id").is_some()
        && (frame.get("result").is_some() || frame.get("error").is_some())
    {
        return Some("/id");
    }
    match frame["type"].as_str() {
        Some("control_response") => Some("/response/request_id"),
        Some("response") if frame.get("id").is_some() => Some("/id"),
        Some(kind) if kind.ends_with("_response") && frame.get("id").is_some() => Some("/id"),
        _ => None,
    }
}

/// Machine-specific values stored as placeholders, e.g. `{{WORKSPACE}}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Substitutions(pub Vec<(String, String)>);

impl Substitutions {
    /// Recorded value → placeholder. Longer values first, so a workspace
    /// inside the home directory keeps its own placeholder.
    #[must_use]
    pub fn hide(&self, text: &str) -> String {
        let mut pairs: Vec<_> = self
            .0
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .collect();
        pairs.sort_by_key(|(_, value)| std::cmp::Reverse(value.len()));
        pairs
            .iter()
            .fold(text.to_owned(), |text, (placeholder, value)| {
                text.replace(value.as_str(), placeholder)
            })
    }

    /// Placeholder → this machine's value (the first value given for it).
    #[must_use]
    pub fn reveal(&self, text: &str) -> String {
        let mut seen = Vec::new();
        let mut result = text.to_owned();
        for (placeholder, value) in &self.0 {
            if !seen.contains(placeholder) {
                result = result.replace(placeholder.as_str(), value);
                seen.push(placeholder.clone());
            }
        }
        result
    }

    pub fn map_line(&self, line: &mut Line, f: fn(&Self, &str) -> String) {
        if let Some(frame) = line.frame.as_mut() {
            map_strings(frame, &|text| f(self, text));
        }
        if let Some(text) = line.text.as_mut() {
            *text = f(self, text);
        }
    }
}

fn map_strings(value: &mut Value, f: &dyn Fn(&str) -> String) {
    match value {
        Value::String(text) => *text = f(text),
        Value::Array(items) => items.iter_mut().for_each(|item| map_strings(item, f)),
        Value::Object(fields) => fields.values_mut().for_each(|item| map_strings(item, f)),
        _ => {}
    }
}

const SECRET_KEYS: &[&str] = &[
    "apikey",
    "accesstoken",
    "refreshtoken",
    "idtoken",
    "token",
    "password",
    "secret",
    "clientsecret",
    "privatekey",
    "authorization",
    "cookie",
    "credentials",
    // Account identity: the same account signs in for recordings.
    "email",
    "organization",
    "organizationname",
    "organizationuuid",
    "accountuuid",
    "accountid",
    "userid",
    "workspacename",
];

/// Replaces values of credential-like and account-identity fields. Recording still needs review
/// before a tape is committed; this only removes the obvious cases.
pub fn redact(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (key, item) in fields.iter_mut() {
                let normalized: String = key
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect::<String>()
                    .to_ascii_lowercase();
                if SECRET_KEYS.contains(&normalized.as_str()) && item.is_string() {
                    *item = Value::String("[REDACTED]".into());
                } else {
                    redact(item);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

/// Reads one process recording.
pub fn read(path: &std::path::Path) -> std::io::Result<Vec<Event>> {
    std::fs::read_to_string(path)?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_ignore_payloads_but_keep_protocol_shape() {
        let key = |value: Value| Line::parse(&value.to_string()).key();
        assert_eq!(
            key(json!({"id":7,"method":"session/new","params":{"cwd":"/a"}})),
            "call:session/new"
        );
        assert_eq!(
            key(json!({"id":"approval-1","result":{}})),
            r#"reply:"approval-1""#
        );
        assert_eq!(
            key(
                json!({"type":"control_request","request_id":"r1","request":{"subtype":"interrupt"}})
            ),
            "type:control_request:interrupt"
        );
        assert_eq!(
            key(json!({"type":"control_response","response":{"request_id":"perm-1"}})),
            r#"reply:"perm-1""#
        );
        assert_eq!(Line::parse("codex-cli 1.0").key(), "text:codex-cli 1.0");
    }

    #[test]
    fn placeholders_round_trip_nested_paths() {
        let subs = Substitutions(vec![
            ("{{HOME}}".into(), "/Users/me".into()),
            ("{{WORKSPACE}}".into(), "/Users/me/work/app".into()),
        ]);
        let hidden = subs.hide("/Users/me/work/app/src and /Users/me/.codex");
        assert_eq!(hidden, "{{WORKSPACE}}/src and {{HOME}}/.codex");
        let other = Substitutions(vec![
            ("{{HOME}}".into(), "/home/ci".into()),
            ("{{WORKSPACE}}".into(), "/tmp/w".into()),
        ]);
        assert_eq!(other.reveal(&hidden), "/tmp/w/src and /home/ci/.codex");
    }

    #[test]
    fn redaction_covers_credential_fields_only() {
        let mut value =
            json!({"account":{"email":"a@b.c","plan":"pro"},"accessToken":"x","sessionId":"s"});
        redact(&mut value);
        assert_eq!(
            value,
            json!({"account":{"email":"[REDACTED]","plan":"pro"},"accessToken":"[REDACTED]","sessionId":"s"})
        );
    }
}
