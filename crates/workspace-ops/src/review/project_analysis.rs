//! Workspace reviews use metadata. Tool-free consultations use bounded frozen diff excerpts.
use super::ReviewSnapshot;
use super::service::ReviewContext;
use agent_domain::{RunId, TaskId, TurnId};
use serde::Deserialize;
use serde_json::{Value, json};

/// The parts of the core's review request that select what to analyze.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectReviewRequest {
    pub task_id: TaskId,
    pub consultation: Option<Value>,
    pub turn_id: Option<TurnId>,
    #[serde(default)]
    pub source_snapshot: Option<String>,
    pub run_id: RunId,
    pub retry_of: Option<RunId>,
}

pub async fn project_review_packet(
    state: &ReviewContext<'_>,
    request: &ProjectReviewRequest,
) -> Result<Value, String> {
    let _gate = state.review.gate.lock().await;
    let snapshot = {
        let cache = state
            .review
            .snapshots
            .lock()
            .map_err(|_| "backendText.m9840ff89")?;
        request
            .source_snapshot
            .as_ref()
            .and_then(|id| cache.get(id.strip_prefix("consult:").unwrap_or(id)))
            .filter(|snapshot| snapshot.task_id == request.task_id.as_str())
            .cloned()
            .ok_or("backendText.m463dcdc7")?
    };
    if let Some(c) = &request.consultation {
        let mode = c["mode"].as_str().ok_or("backendText.ma7d39297")?;
        let mut packet = metadata(&snapshot, mode != "review")?;
        packet["snapshotId"] = json!(request.source_snapshot);
        packet["excerpt"] = if matches!(mode, "compare" | "review") {
            let store = super::ReviewStore::open(state.review.directory.clone())?;
            json!(excerpt(&snapshot, &store)?)
        } else {
            json!("")
        };
        return Ok(packet);
    }
    assemble(&snapshot)
}

// Only changed hunks and a few context lines. Read the same immutable objects
// for every participant, never the live checkout, including on SSH targets.
fn excerpt(snapshot: &ReviewSnapshot, store: &super::ReviewStore) -> Result<String, String> {
    use agent_workspace::review::text::BlockKind;
    use redaction::{DeterministicRedactor, SecretRedactor};
    use std::fmt::Write;
    let mut text = String::new();
    let mut budget = 16 * 1024 * 1024;
    'roots: for (i, root) in snapshot.roots.iter().enumerate() {
        for file in &root.files {
            if text.len() > 48000 || budget == 0 {
                text.push_str("[remaining files omitted]");
                break 'roots;
            }
            let _ = writeln!(text, "#{} /{} {:?}", i + 1, file.path, file.kind);
            let name = file
                .path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_lowercase();
            let versions = file.before.iter().chain(&file.after);
            let size: u64 = versions.clone().map(|v| v.bytes).sum();
            if versions.clone().any(|v| v.binary)
                || size > budget
                || size > 2_000_000
                || name.starts_with(".env")
                || matches!(name.rsplit_once('.'), Some((_, "pem" | "key")))
                || name.contains("credentials")
            {
                text.push_str("[omitted]\n");
                continue;
            }
            budget -= size;
            let Some(plan) = root.text_plans.get(&file.path) else {
                text.push_str("[diff unavailable]\n");
                continue;
            };
            let (before, after) = super::read_text(store, file)?;
            let a = before.lines().collect::<Vec<_>>();
            let b = after.lines().collect::<Vec<_>>();
            for block in &plan.blocks {
                if block.kind == BlockKind::Equal {
                    continue;
                }
                let _ = writeln!(
                    text,
                    "@@ -{},{} +{},{} @@",
                    block.old_start + 1,
                    block.old_end - block.old_start,
                    block.new_start + 1,
                    block.new_end - block.new_start
                );
                for (lines, prefix, start, end) in [
                    (&b, " ", block.new_start.saturating_sub(3), block.new_start),
                    (&a, "-", block.old_start, block.old_end),
                    (&b, "+", block.new_start, block.new_end),
                    (&b, " ", block.new_end, block.new_end + 3),
                ] {
                    for line in lines.iter().take(end).skip(start) {
                        if text.len() > 48000 {
                            text.push_str("[remaining changes omitted]");
                            break 'roots;
                        }
                        if line.len() > 1600 {
                            text.push_str("[long line omitted]\n");
                            continue;
                        }
                        let _ = writeln!(text, "{prefix}{line}");
                    }
                }
            }
        }
    }
    Ok(DeterministicRedactor.redact(&text).text)
}

fn assemble(snapshot: &ReviewSnapshot) -> Result<Value, String> {
    metadata(snapshot, false)
}
fn metadata(snapshot: &ReviewSnapshot, allow_empty: bool) -> Result<Value, String> {
    if snapshot.roots.iter().any(|root| root.error.is_some()) {
        return Err("backendText.m78f6d7b6".into());
    }
    if !allow_empty && snapshot.roots.iter().all(|root| root.files.is_empty()) {
        return Err("backendText.mfcb49e5a".into());
    }
    let roots: Vec<_> = snapshot.roots.iter().map(|root| {
        let files: Vec<_> = root.files.iter().map(|file| json!({"path":file.path,"previousPath":file.previous_path,"kind":file.kind})).collect();
        json!({"rootId":root.root.id,"path":root.root.path,"git":root.root.git,"scopes":root.root.scopes,"mode":root.mode,"base":root.base,"target":root.target,"files":files,"excludedRoots":root.excluded_roots})
    }).collect();
    let scopes: Vec<_> = snapshot
        .roots
        .iter()
        .map(|root| {
            let mode = match root.mode {
                super::CompareMode::Uncommitted => "backendText.m1075313c",
                super::CompareMode::Unstaged => "backendText.m944994f5",
                super::CompareMode::Staged => "backendText.m847d376a",
                super::CompareMode::Committed => "backendText.mb665b16b",
                super::CompareMode::Branch => "backendText.m33c6a103",
                super::CompareMode::Session => "backendText.mdc24b257",
            };
            format!("{} · {}", root.root.path, mode)
        })
        .collect();
    Ok(
        json!({"taskId":snapshot.task_id,"snapshotId":snapshot.id,"scope":scopes.join("；"),"roots":roots}),
    )
}

#[cfg(test)]
mod tests {
    use super::super::{CompareMode, RootChanges};
    use super::*;
    use agent_workspace::review::{
        ChangeKind, FileChange, FileKind, FileVersion, ReviewStore, git::ReviewRoot,
    };
    use std::collections::BTreeMap;

    fn snapshot(store: &ReviewStore) -> ReviewSnapshot {
        let content = "frozen content\n";
        ReviewSnapshot {
            id: "snapshot".into(),
            task_id: "task".into(),
            roots: vec![RootChanges {
                root: ReviewRoot {
                    id: "root".into(),
                    path: "/not/a/live/path".into(),
                    git: true,
                    scopes: vec![],
                },
                mode: CompareMode::Staged,
                base: "base-hash".into(),
                target: "index-hash".into(),
                files: vec![FileChange {
                    path: "new.rs".into(),
                    previous_path: None,
                    kind: ChangeKind::Added,
                    before: None,
                    after: Some(FileVersion {
                        hash: store.put_blob(content.as_bytes()).unwrap(),
                        bytes: content.len() as u64,
                        kind: FileKind::File,
                        executable: false,
                        binary: false,
                    }),
                }],
                untracked: vec![],
                excluded_roots: vec![],
                error: None,
                statistics: BTreeMap::new(),
                text_plans: BTreeMap::new(),
                git_comparison: None,
            }],
        }
    }
    #[test]
    fn project_packet_preserves_scope_without_reading_blobs() {
        let dir = tempfile::tempdir().unwrap();
        let store = ReviewStore::open(dir.path().join("store")).unwrap();
        let mut snapshot = snapshot(&store);
        let mut second = snapshot.roots[0].clone();
        second.root.id = "second".into();
        second.root.path = "/other".into();
        snapshot.roots.push(second);
        let packet = assemble(&snapshot).unwrap();
        assert!(packet["roots"][0]["files"][0].get("after").is_none());
        assert!(!packet.to_string().contains("frozen content"));
        assert_eq!(packet["roots"][1]["rootId"], "second");
        assert_eq!(packet["roots"][0]["mode"], "staged");
        assert_eq!(packet["roots"][0]["base"], "base-hash");
        snapshot.roots[0].files[0].after.as_mut().unwrap().hash = "a".repeat(64);
        assert!(assemble(&snapshot).is_ok());
    }
    #[test]
    fn project_packet_rejects_partial_empty_but_allows_large_and_binary_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = ReviewStore::open(dir.path().join("store")).unwrap();
        let original = snapshot(&store);
        let mut partial = original.clone();
        partial.roots[0].error = Some("read failed".into());
        assert!(assemble(&partial).is_err());
        let mut empty = original.clone();
        empty.roots[0].files.clear();
        assert!(assemble(&empty).is_err());
        let mut oversized = original.clone();
        oversized.roots[0].files[0].after.as_mut().unwrap().bytes = 768_001;
        assert!(assemble(&oversized).is_ok());
        let mut binary = original;
        binary.roots[0].files[0].after.as_mut().unwrap().binary = true;
        assert!(assemble(&binary).is_ok());
    }
    #[test]
    fn consultation_reads_only_frozen_changes_and_omits_sensitive_files() {
        let temp = tempfile::tempdir().unwrap();
        let store = ReviewStore::open(temp.path().into()).unwrap();
        let mut snap = snapshot(&store);
        super::super::prepare_statistics(&mut snap.roots[0], &store);
        let text = excerpt(&snap, &store).unwrap();
        assert!(text.contains("+frozen content"), "{text}");
        for path in [
            ".env.local",
            "keys/client.PEM",
            "server.Key",
            ".pem",
            ".key",
        ] {
            snap.roots[0].files[0].path = path.into();
            let text = excerpt(&snap, &store).unwrap();
            assert!(text.contains("[omitted]"), "{text}");
            assert!(!text.contains("frozen content"));
        }
        snap.roots[0].files.clear();
        assert!(metadata(&snap, true).is_ok());
        assert!(assemble(&snap).is_err());
    }
}
