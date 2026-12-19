//! Desktop review of an immutable, verified candidate. Notes are resolved by the
//! host before recording the change, so replay never reads Git or image files.
use super::{Change, delivery, invalid};
use crate::{Core, CoreError};
use agent_domain::WorkflowId;
use agent_protocol::{ActorRef, workflow::Workflow};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt::Write};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewNote {
    owner: String,
    text: String,
    anchor: Anchor,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Anchor {
    Line {
        row: usize,
    },
    Region {
        tag: String,
        digest: String,
        rect: [u16; 4],
    },
}

fn hunk_line(part: &str, prefix: char) -> Option<usize> {
    part.strip_prefix(prefix)?.split(',').next()?.parse().ok()
}

// Row is the index in the exact redacted patch displayed by the client.
// Keep deleted lines on the base side, even for whole-file deletions.
fn location(diff: &str, row: usize) -> Option<String> {
    let mut file = None;
    let mut hunk = None;
    for (index, line) in diff.split('\n').enumerate().take(row.saturating_add(1)) {
        if line.starts_with("diff --git ") {
            file = None;
            hunk = None;
        } else if let Some(header) = line.strip_prefix("@@ ") {
            let mut parts = header.split_whitespace();
            hunk = Some((
                hunk_line(parts.next()?, '-')?,
                hunk_line(parts.next()?, '+')?,
            ));
        } else if let Some((old, new)) = &mut hunk {
            let sign = *line.as_bytes().first()?;
            if index == row && matches!(sign, b'+' | b'-' | b' ') {
                let (side, number) = if sign == b'-' {
                    ("base", *old)
                } else {
                    ("candidate", *new)
                };
                return Some(format!("{}:{number} ({side})", file?));
            }
            if sign != b'+' && sign != b'\\' {
                *old += 1;
            }
            if sign != b'-' && sign != b'\\' {
                *new += 1;
            }
        } else if let Some(path) = line
            .strip_prefix("--- a/")
            .or_else(|| line.strip_prefix("+++ b/"))
        {
            file = Some(path.trim_end_matches('\t'));
        } else if line.starts_with("+++ \"") || line.starts_with("--- \"") {
            file = Some(&line[4..]);
        }
    }
    None
}

impl Core {
    pub(super) async fn review_candidate(
        &self,
        id: &WorkflowId,
        version: u64,
        head: String,
        notes: Vec<ReviewNote>,
    ) -> Result<Workflow, CoreError> {
        let _lock = self.workflow_adoption.lock().await;
        let w = self.workflow(id).await?;
        let bad = || invalid("invalid delivery review");
        if w.version != version
            || !delivery::adoptable(&w, &head)
            || !(1..=12).contains(&notes.len())
        {
            return Err(bad());
        }
        let d = w.delivery.as_ref().ok_or_else(bad)?;
        if notes
            .iter()
            .any(|note| matches!(note.anchor, Anchor::Region { .. }))
        {
            delivery::evidence::verify_current(&w).await?;
        }
        let diff = if notes
            .iter()
            .any(|note| matches!(note.anchor, Anchor::Line { .. }))
        {
            self.delivery_diff(id, &head).await?
        } else {
            String::new()
        };
        let mut owners = BTreeSet::new();
        let mut feedback = format!("Review · {}", &head[..8]);
        for note in notes {
            self.check_bot_text(&note.text)?;
            if note.text.chars().count() > 500 {
                return Err(bad());
            }
            let anchor = match note.anchor {
                Anchor::Line { row } => location(&diff, row).ok_or_else(bad)?,
                Anchor::Region {
                    tag,
                    digest,
                    rect: [x, y, width, height],
                } => {
                    if width == 0
                        || height == 0
                        || x.saturating_add(width) > 10000
                        || y.saturating_add(height) > 10000
                        || !d.checks.iter().any(|v| {
                            v.head == head
                                && v.round == d.round
                                && v.screenshots.get(&tag) == Some(&digest)
                        })
                    {
                        return Err(bad());
                    }
                    format!(
                        "{tag} · x={}%, y={}%, w={}%, h={}%",
                        f32::from(x) / 100.,
                        f32::from(y) / 100.,
                        f32::from(width) / 100.,
                        f32::from(height) / 100.
                    )
                }
            };
            let _ = write!(
                feedback,
                "\n[{}] {anchor} — {}",
                note.owner,
                note.text.trim()
            );
            owners.insert(note.owner);
        }
        self.check_bot_text(&feedback)?;
        self.record_workflow(
            id,
            version,
            Change::ReviewRequested {
                head,
                owners,
                feedback,
            },
            None,
        )
        .await?;
        self.workflow(id).await
    }
}

pub(super) fn apply(
    w: &mut Workflow,
    head: &str,
    owners: BTreeSet<String>,
    feedback: String,
    at: i64,
) -> Result<(), CoreError> {
    let bad = || invalid("delivery review unavailable");
    if w.actor != ActorRef::LocalUser
        || !delivery::adoptable(w, head)
        || w.plan.delivery.as_ref().is_none_or(|p| p.candidates)
        || feedback.trim().is_empty()
        || feedback.chars().count() > 8000
        || w.plan
            .supervision
            .as_ref()
            .is_some_and(|s| s.parent.is_some())
    {
        return Err(bad());
    }
    let d = w.delivery.as_mut().ok_or_else(bad)?;
    d.ready = false;
    delivery::apply(w, delivery::Step::Rework { owners, feedback })?;
    if let Some(desk) = w.desk.as_mut() {
        let policy = w.plan.supervision.as_ref().ok_or_else(bad)?;
        if desk.approved.as_deref() != Some(head)
            || desk.publication.is_some()
            || desk.deadline <= at
            || desk.turns >= policy.max_turns
            || w.attempts.values().map(Vec::len).sum::<usize>()
                + w.delivery.as_ref().ok_or_else(bad)?.pending.len()
                > usize::from(policy.max_starts)
        {
            return Err(bad());
        }
        desk.approved = None;
        desk.pr_verified = false;
    }
    w.status = agent_protocol::workflow::Status::Active;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_patch_anchors() {
        let text = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -4,2 +4,2 @@\n-old\n+new\n same\n@@ -15 +16 @@\n-original\n+changed";
        assert_eq!(location(text, 3), None);
        assert_eq!(location(text, 4).unwrap(), "a:4 (base)");
        assert_eq!(location(text, 6).unwrap(), "a:5 (candidate)");
        assert_eq!(location(text, 9).unwrap(), "a:16 (candidate)");
        assert_eq!(location(text, 10), None);
    }
}
