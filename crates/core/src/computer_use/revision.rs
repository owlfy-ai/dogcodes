//! Attach Cua's `ui_tree_revision` stale-UI guard to single actions.
//!
//! The driver advances a window's revision only when one of its tree reads sees
//! the rows change, and refuses an action planned from an older revision before
//! delivering any input. Agents rarely pass the argument themselves, so the
//! proxy supplies the revision of the read the action's target came from: the
//! read that minted an `element_token`, or, for window pixels, the latest read
//! that returned a screenshot. Only reads returned to the agent count; the
//! host's display-only previews never become planning reads.
//!
//! `run_steps` steps are left alone: a batch's own waits re-read the window and
//! would make its later, intentionally chained steps look stale.
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

pub(super) const ARG: &str = "ui_tree_revision";
/// The actions Cua accepts the argument on.
const TOOLS: &[&str] = &[
    "click",
    "double_click",
    "right_click",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "hotkey",
    "set_value",
];
/// Matches the driver's own per-window snapshot memory.
const SNAPSHOTS_PER_WINDOW: usize = 8;
const WINDOWS: usize = 64;

type Window = (i64, u64);

struct Planned {
    /// The latest tree read the agent received.
    tree: u64,
    /// The revision current when the agent last received a screenshot.
    framed: Option<u64>,
    snapshots: VecDeque<(String, u64)>,
    used: u64,
}

#[derive(Default)]
pub(super) struct Revisions {
    windows: HashMap<Window, Planned>,
    reads: u64,
}

impl Revisions {
    /// Remember what a returned read lets the agent plan from.
    pub fn observe(&mut self, tool: &str, result: &Value) {
        if result["isError"] == true {
            return;
        }
        let state = match tool {
            "get_window_state" => &result["structuredContent"],
            "run_steps" => &result["structuredContent"]["observation"]["state"],
            _ => return,
        };
        if state["display_only"] == true {
            return;
        }
        let (Some(pid), Some(window_id)) = (state["pid"].as_i64(), state["window_id"].as_u64())
        else {
            return;
        };
        let window = (pid, window_id);
        let screenshot = state["screenshot_width"].is_number();
        let Some(tree) = state[ARG]
            .as_u64()
            .or_else(|| self.windows.get(&window).map(|planned| planned.tree))
        else {
            // A screenshot of a window no tree read has covered: nothing to pin.
            return;
        };
        self.reads += 1;
        let used = self.reads;
        let planned = self.windows.entry(window).or_insert_with(|| Planned {
            tree,
            framed: None,
            snapshots: VecDeque::new(),
            used,
        });
        planned.tree = tree;
        planned.used = used;
        if screenshot {
            planned.framed = Some(tree);
        }
        if let (Some(snapshot), Some(revision)) =
            (state["snapshot_id"].as_str(), state[ARG].as_u64())
            && !planned.snapshots.iter().any(|(known, _)| known == snapshot)
        {
            if planned.snapshots.len() >= SNAPSHOTS_PER_WINDOW {
                planned.snapshots.pop_front();
            }
            planned.snapshots.push_back((snapshot.to_owned(), revision));
        }
        if self.windows.len() > WINDOWS
            && let Some(oldest) = self
                .windows
                .iter()
                .min_by_key(|(_, planned)| planned.used)
                .map(|(window, _)| *window)
        {
            self.windows.remove(&oldest);
        }
    }

    /// Add the planning revision to a single action. Returns what was added.
    pub fn attach(&self, tool: &str, args: &mut Value) -> Option<u64> {
        if !TOOLS.contains(&tool)
            || args.get(ARG).is_some()
            || args["scope"] == "desktop"
            || args["target"]["kind"] == "desktop"
        {
            return None;
        }
        let window = match (args["pid"].as_i64(), args["window_id"].as_u64()) {
            (Some(pid), Some(window_id)) => Some((pid, window_id)),
            _ => None,
        };
        let revision = if let Some(token) = args["element_token"].as_str() {
            let snapshot = token.split_once(':')?.0;
            let (owner, revision) = self.windows.iter().find_map(|(owner, planned)| {
                planned
                    .snapshots
                    .iter()
                    .find(|(known, _)| known == snapshot)
                    .map(|(_, revision)| (*owner, *revision))
            })?;
            // The driver checks pid/window_id first; never pin another window.
            if window.is_some_and(|window| window != owner) {
                return None;
            }
            revision
        } else {
            let planned = self.windows.get(&window?)?;
            let pixels = ["x", "y", "from_x", "from_y", "to_x", "to_y"]
                .iter()
                .any(|key| args.get(*key).is_some());
            if pixels {
                planned.framed?
            } else {
                planned.tree
            }
        };
        args[ARG] = json!(revision);
        Some(revision)
    }
}

/// The driver's `stale_revision` refusal reason, if this result is one.
pub(super) fn refusal(result: &Value) -> Option<&str> {
    let refusal = &result["structuredContent"]["refusal"];
    (refusal["code"] == "stale_revision").then(|| refusal["reason"].as_str().unwrap_or(""))
}

pub(super) fn explain(result: &mut Value, revision: u64) {
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        content.push(json!({"type":"text","text":format!(
            "dog.codes attached ui_tree_revision {revision} from your last read of this target. A later read saw the window change, so nothing was delivered. Read the window again (since: <snapshot_id>) and plan this action from that read; do not resend it unchanged."
        )}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pid: i64, window: u64, snapshot: &str, revision: u64, screenshot: bool) -> Value {
        let mut state = json!({"pid":pid,"window_id":window,"snapshot_id":snapshot,"ui_tree_revision":revision});
        if screenshot {
            state["screenshot_width"] = json!(800);
        }
        json!({"content":[],"structuredContent":state})
    }

    #[test]
    fn tokens_carry_the_revision_of_the_read_that_minted_them() {
        let mut revisions = Revisions::default();
        revisions.observe("get_window_state", &read(7, 9, "s00000001", 10, false));
        revisions.observe("get_window_state", &read(7, 9, "s00000002", 20, false));
        let mut old = json!({"element_token":"s00000001:4"});
        assert_eq!(revisions.attach("click", &mut old), Some(10));
        assert_eq!(old[ARG], 10);
        let mut new = json!({"element_token":"s00000002:4","pid":7,"window_id":9});
        assert_eq!(revisions.attach("set_value", &mut new), Some(20));
        // A token from another window is never checked against this one.
        let mut mismatched = json!({"element_token":"s00000002:4","pid":7,"window_id":8});
        assert_eq!(revisions.attach("click", &mut mismatched), None);
        assert_eq!(
            revisions.attach("click", &mut json!({"element_token":"s0000000f:1"})),
            None
        );
    }

    #[test]
    fn pixels_use_the_latest_frame_and_keys_the_latest_tree() {
        let mut revisions = Revisions::default();
        revisions.observe("get_window_state", &read(7, 9, "s00000001", 10, true));
        revisions.observe("get_window_state", &read(7, 9, "s00000002", 20, false));
        let mut click = json!({"pid":7,"window_id":9,"x":5,"y":5});
        assert_eq!(revisions.attach("click", &mut click), Some(10));
        let mut key = json!({"pid":7,"window_id":9,"key":"return"});
        assert_eq!(revisions.attach("press_key", &mut key), Some(20));
        // A later screenshot-only read is a fresh frame of the current tree.
        let shot = json!({"content":[],"structuredContent":{"pid":7,"window_id":9,"screenshot_width":800}});
        revisions.observe("get_window_state", &shot);
        let mut click = json!({"pid":7,"window_id":9,"x":5,"y":5});
        assert_eq!(revisions.attach("click", &mut click), Some(20));
    }

    #[test]
    fn only_returned_single_reads_and_actions_are_involved() {
        let mut revisions = Revisions::default();
        let preview = json!({"structuredContent":{"pid":7,"window_id":9,"display_only":true,"screenshot_width":960,"ui_tree_revision":1}});
        revisions.observe("get_window_state", &preview);
        assert!(revisions.windows.is_empty());
        let observed = json!({"structuredContent":{"observation":{"state":{"pid":7,"window_id":9,"snapshot_id":"s00000003","ui_tree_revision":30,"screenshot_width":800}}}});
        revisions.observe("run_steps", &observed);
        let mut explicit = json!({"pid":7,"window_id":9,"x":1,"y":1,"ui_tree_revision":5});
        assert_eq!(revisions.attach("click", &mut explicit), None);
        assert_eq!(explicit[ARG], 5);
        for (tool, mut args) in [
            ("run_steps", json!({"pid":7,"window_id":9})),
            ("move_cursor", json!({"pid":7,"window_id":9,"x":1,"y":1})),
            (
                "scroll",
                json!({"pid":7,"window_id":9,"scope":"desktop","direction":"down"}),
            ),
            ("click", json!({"pid":7,"window_id":4,"x":1,"y":1})),
        ] {
            assert_eq!(revisions.attach(tool, &mut args), None, "{tool}");
        }
        let mut click = json!({"pid":7,"window_id":9,"x":1,"y":1});
        assert_eq!(revisions.attach("click", &mut click), Some(30));
    }

    #[test]
    fn refusals_are_recognized_by_reason() {
        let stale = json!({"isError":true,"structuredContent":{"status":"refused","refusal":{"code":"stale_revision","reason":"changed"}}});
        assert_eq!(refusal(&stale), Some("changed"));
        assert_eq!(refusal(&json!({"isError":true})), None);
    }
}
