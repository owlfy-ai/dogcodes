//! Keep continuations on the original tree even if the page changes between calls.
use super::chromium::Browser;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_REF: AtomicU64 = AtomicU64::new(1);
const PAGE_SIZE: usize = 220;
const MAX_ROWS: usize = 20_000;

#[derive(Clone, Debug)]
pub(super) struct Node {
    pub id: u64,
    pub session: String,
    pub owners: Vec<(String, u64)>,
}

#[derive(Default)]
pub(super) struct Snapshot {
    metadata: Value,
    rows: Vec<Value>,
    refs: HashMap<u64, Node>,
}

impl Snapshot {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn resolve(&self, reference: u64) -> Result<Node, String> {
        self.refs
            .get(&reference)
            .cloned()
            .ok_or_else(|| "Stale element ref. Read a new browser snapshot.".into())
    }

    pub async fn read(&mut self, browser: &mut Browser, offset: usize) -> Result<Value, String> {
        if offset == 0 {
            self.clear();
            *self = Self::capture(browser).await?;
        } else if offset >= self.rows.len() {
            return Err("Invalid snapshot offset. Read a fresh snapshot.".into());
        }
        let mut result = self.metadata.clone();
        let end = (offset + PAGE_SIZE).min(self.rows.len());
        result["elements"] = json!(&self.rows[offset..end]);
        result["offset"] = json!(offset);
        result["total"] = json!(self.rows.len());
        result["truncated"] = json!(end < self.rows.len() || result["incomplete"] == true);
        if end < self.rows.len() {
            result["nextOffset"] = json!(end);
        }
        Ok(result)
    }

    async fn capture(browser: &mut Browser) -> Result<Self, String> {
        let mut snapshot = Self {
            metadata: browser.metadata().await?,
            ..Self::default()
        };
        let mut sessions = vec![(browser.root(), None, vec![])];
        let mut visited = std::collections::HashSet::new();
        while let Some((session, frame_ref, owners)) = sessions.pop() {
            if !visited.insert(session.clone()) {
                continue;
            }
            if !owners.is_empty() && browser.enable_session(&session).await.is_err() {
                snapshot.metadata["incomplete"] = json!(true);
                continue;
            }
            let mut bounds = HashMap::new();
            // One layout query avoids a round trip per element over SSH.
            if let Ok(layout) = browser
                .in_session(
                    &session,
                    "DOMSnapshot.captureSnapshot",
                    json!({"computedStyles":[]}),
                )
                .await
            {
                for doc in layout["documents"].as_array().into_iter().flatten() {
                    for (index, node) in doc["layout"]["nodeIndex"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        if let Some(id) = node.as_u64().and_then(|i| {
                            doc["nodes"]["backendNodeId"][usize::try_from(i).ok()?].as_u64()
                        }) {
                            bounds.insert(id, doc["layout"]["bounds"][index].clone());
                        }
                    }
                }
            }
            let frames = browser
                .in_session(&session, "Page.getFrameTree", json!({}))
                .await?;
            let mut queue = vec![(&frames["frameTree"], true)];
            while let Some((frame, main)) = queue.pop() {
                if snapshot.rows.len() >= MAX_ROWS {
                    snapshot.metadata["incomplete"] = json!(true);
                    break;
                }
                let frame_id = &frame["frame"]["id"];
                let mut params = json!({});
                if !main {
                    params["frameId"] = frame_id.clone();
                }
                let tree = match browser
                    .in_session(&session, "Accessibility.getFullAXTree", params)
                    .await
                {
                    Ok(tree) => tree,
                    Err(error) if main => return Err(error),
                    Err(_) => {
                        snapshot.metadata["incomplete"] = json!(true);
                        continue;
                    }
                };
                let owner = if main {
                    frame_ref
                } else {
                    let owner = browser
                        .in_session(&session, "DOM.getFrameOwner", json!({"frameId":frame_id}))
                        .await
                        .ok();
                    owner
                        .and_then(|o| o["backendNodeId"].as_u64())
                        .and_then(|id| {
                            snapshot
                                .refs
                                .iter()
                                .find(|(_, v)| v.id == id && v.session == session)
                                .map(|(r, _)| *r)
                        })
                };
                snapshot.append(&tree, owner, &bounds, &session, &owners);
                queue.extend(
                    frame["childFrames"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .rev()
                        .map(|f| (f, false)),
                );
            }
            let children = browser.events().frames.clone();
            for (frame, (child, parent)) in children {
                if parent != session || visited.contains(&child) {
                    continue;
                }
                let Ok(owner) = browser
                    .in_session(&session, "DOM.getFrameOwner", json!({"frameId":frame}))
                    .await
                else {
                    snapshot.metadata["incomplete"] = json!(true);
                    continue;
                };
                let Some(id) = owner["backendNodeId"].as_u64() else {
                    continue;
                };
                let reference = snapshot
                    .refs
                    .iter()
                    .find(|(_, n)| n.session == session && n.id == id)
                    .map(|(r, _)| *r);
                let mut chain = owners.clone();
                chain.push((session.clone(), id));
                sessions.push((child, reference, chain));
            }
        }
        Ok(snapshot)
    }

    fn append(
        &mut self,
        tree: &Value,
        owner: Option<u64>,
        bounds: &HashMap<u64, Value>,
        session: &str,
        owners: &[(String, u64)],
    ) {
        let mut parents = HashMap::new();
        for node in tree["nodes"].as_array().into_iter().flatten() {
            if self.rows.len() >= MAX_ROWS {
                self.metadata["incomplete"] = json!(true);
                break;
            }
            let parent = node["parentId"]
                .as_str()
                .and_then(|key| parents.get(key).copied())
                .or(owner);
            let mut row = json!({});
            let mut current = parent;
            if node["ignored"] != true {
                if let Some(id) = node["backendDOMNodeId"].as_u64() {
                    let reference = NEXT_REF.fetch_add(1, Ordering::Relaxed);
                    self.refs.insert(
                        reference,
                        Node {
                            id,
                            session: session.into(),
                            owners: owners.to_vec(),
                        },
                    );
                    row["ref"] = json!(reference);
                    current = Some(reference);
                    if let Some(rect) = bounds.get(&id) {
                        row["bounds"] = rect.clone();
                    }
                }
                if let Some(reference) = parent {
                    row["parentRef"] = json!(reference);
                }
                if let Some(reference) = owner {
                    row["frameRef"] = json!(reference);
                }
                for field in ["role", "name", "value", "description"] {
                    let value = &node[field]["value"];
                    if let Some(text) = value.as_str().filter(|s| !s.is_empty()) {
                        row[field] = json!(text.chars().take(240).collect::<String>());
                    } else if value.is_number() {
                        row[field] = value.clone();
                    }
                }
                for prop in node["properties"].as_array().into_iter().flatten() {
                    if let Some(
                        name @ ("checked" | "disabled" | "expanded" | "selected" | "focused"
                        | "readonly" | "required" | "pressed" | "level" | "editable"),
                    ) = prop["name"].as_str()
                    {
                        row[name] = prop["value"]["value"].clone();
                    }
                }
                self.rows.push(row);
            }
            if let (Some(key), Some(reference)) = (node["nodeId"].as_str(), current) {
                parents.insert(key, reference);
            }
        }
    }
}
