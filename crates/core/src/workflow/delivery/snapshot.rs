//! Pin the visible working tree without writing objects, refs or the index in
//! the user's repository. A preview owns its temporary Git database. At launch
//! recreate the same commit in the delivery database and check its identity.
use super::{git, oid};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, &'static str>;

pub(in crate::workflow) struct Snapshot {
    pub shadow: Option<agent_protocol::workflow::ShadowSource>,
    pub base: String,
    pub source_head: Option<String>,
    repo: PathBuf,
    alternate: Option<PathBuf>,
    _scratch: Option<tempfile::TempDir>,
}

pub(super) fn sensitive(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let file = lower.rsplit('/').next().unwrap_or("");
    lower.split('/').any(|part| {
        matches!(
            part,
            ".git"
                | ".ssh"
                | ".aws"
                | ".gnupg"
                | ".kube"
                | ".docker"
                | ".azure"
                | ".secrets"
                | "node_modules"
        )
    }) || file.starts_with(".env")
        || file.starts_with(".dogcodes-")
        || file.contains("credentials")
        || file.contains("private_key")
        || matches!(
            file,
            ".gitmodules"
                | ".gitconfig"
                | ".pypirc"
                | ".npmrc"
                | "secrets.json"
                | "auth.json"
                | ".yarnrc.yml"
                | ".netrc"
                | "id_rsa"
                | "id_ed25519"
        )
        || matches!(
            file.rsplit_once('.').map(|(_, ext)| ext),
            Some("pem" | "key" | "pfx" | "p12" | "jks" | "keystore")
        )
}

// A worker may unpack a full baseline into a scratch directory for comparison.
// Never infer that a directory is disposable from its name. Exclude it from
// retry only when every visible file is an exact copy of the approved baseline.
// The old worktree stays intact, and ordinary snapshots never use this filter.
async fn baseline_copies(path: &Path, status: &str, base: &str) -> BTreeSet<String> {
    let mut candidates = std::collections::BTreeMap::<&str, BTreeSet<&str>>::new();
    for row in status.split_terminator('\0') {
        if let Some((dir, name)) = row.strip_prefix("?? ").and_then(|s| s.split_once('/'))
            && dir.starts_with('.')
            && !matches!(dir, "." | ".." | ".git")
            && !dir.contains('\\')
        {
            candidates.entry(dir).or_default().insert(name);
        }
    }
    let mut copies = BTreeSet::new();
    if candidates.is_empty() {
        return copies;
    }
    let Ok(tree) = git::run(path, &["ls-tree", "-rz", base]).await else {
        return copies;
    };
    let mut entries = Vec::new();
    for row in tree.split_terminator('\0') {
        let Some((meta, name)) = row.split_once('\t') else {
            return copies;
        };
        let Some((mode, hash)) = meta.split_once(" blob ") else {
            return copies;
        };
        if !matches!(mode, "100644" | "100755")
            || name.contains('\\')
            || name
                .split('/')
                .any(|s| matches!(s, "" | "." | ".." | ".git"))
        {
            return copies;
        }
        entries.push((name, mode, hash));
    }
    if entries.is_empty() {
        return copies;
    }
    'candidate: for (dir, files) in candidates {
        if entries.len() != files.len() || !entries.iter().all(|(name, _, _)| files.contains(name))
        {
            continue;
        }
        for batch in entries.chunks(48) {
            let mut paths = Vec::new();
            for (name, _mode, _) in batch {
                let file = format!("{dir}/{name}");
                let Ok(meta) = tokio::fs::symlink_metadata(path.join(&file)).await else {
                    continue 'candidate;
                };
                if !meta.is_file() {
                    continue 'candidate;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if (meta.permissions().mode() & 0o100 != 0) != (*_mode == "100755") {
                        continue 'candidate;
                    }
                }
                paths.push(file);
            }
            let mut args = vec!["hash-object", "--no-filters", "--"];
            args.extend(paths.iter().map(String::as_str));
            let Ok(hashes) = git::run(path, &args).await else {
                continue 'candidate;
            };
            if !hashes.lines().eq(batch.iter().map(|(_, _, hash)| *hash)) {
                continue 'candidate;
            }
        }
        copies.insert(dir.to_owned());
    }
    copies
}

async fn changes(path: &Path, resume_base: Option<&str>) -> Result<BTreeSet<String>> {
    let status = git::run(
        path,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )
    .await?;
    let copies = match resume_base {
        Some(base) => baseline_copies(path, &status, base).await,
        None => BTreeSet::new(),
    };
    let mut files = BTreeSet::new();
    let mut bytes = 0u64;
    for record in status.split_terminator('\0') {
        let flags = record.get(..2).ok_or("unsupported_filename")?;
        let file = record.get(3..).ok_or("unsupported_filename")?;
        if flags.contains('U') || matches!(flags, "AA" | "DD") || file.ends_with('/') {
            return Err("repository_busy");
        }
        if file.is_empty()
            || file.contains('\\')
            || file.split('/').any(|s| matches!(s, "" | "." | ".."))
        {
            return Err("unsupported_filename");
        }
        if flags == "??"
            && file
                .split_once('/')
                .is_some_and(|(dir, _)| copies.contains(dir))
        {
            continue;
        }
        match tokio::fs::symlink_metadata(path.join(file)).await {
            Ok(meta) => {
                if !meta.is_file() || sensitive(file) {
                    return Err("snapshot_sensitive");
                }
                bytes = bytes.saturating_add(meta.len());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // A newly staged file already deleted from disk is absent from HEAD too.
                if flags == "AD" {
                    continue;
                }
                if !flags.contains('D') {
                    return Err("project_changed");
                }
            }
            Err(_) => return Err("snapshot_unavailable"),
        }
        files.insert(file.to_owned());
        if files.len() > 4096 || bytes > 128 * 1024 * 1024 {
            return Err("snapshot_too_large");
        }
    }
    Ok(files)
}

impl Snapshot {
    pub(in crate::workflow) async fn capture(path: &Path, db: Option<&Path>) -> Result<Self> {
        Self::capture_inner(path, db, None).await
    }

    pub(super) async fn resume(path: &Path, db: &Path, baseline: &str) -> Result<Self> {
        Self::capture_inner(path, Some(db), Some(baseline)).await
    }

    async fn capture_inner(
        path: &Path,
        db: Option<&Path>,
        resume_base: Option<&str>,
    ) -> Result<Self> {
        if db.is_none()
            && let Some(kind) = super::shadow::classify(path).await?
        {
            let scratch = tempfile::tempdir().map_err(|_| "snapshot_unavailable")?;
            let repo = git::init_db(scratch.path(), "").await?;
            let base = super::shadow::capture(path, &repo, &kind).await?;
            return Ok(Self {
                shadow: Some(kind),
                base,
                source_head: None,
                repo,
                alternate: None,
                _scratch: Some(scratch),
            });
        }
        let head = git::source_head(path).await?;
        let files = changes(path, resume_base).await?;
        if files.is_empty() {
            return Ok(Self {
                shadow: None,
                base: head,
                source_head: None,
                repo: path.into(),
                alternate: None,
                _scratch: None,
            });
        }

        let scratch = tempfile::tempdir().map_err(|_| "snapshot_unavailable")?;
        let (repo, alternate) = if let Some(db) = db {
            // The caller fetched HEAD. No dependency on the original object database.
            (db.to_owned(), None)
        } else {
            let db = git::init_db(scratch.path(), &head).await?;
            let objects = git::run(
                path,
                &[
                    "rev-parse",
                    "--path-format=absolute",
                    "--git-path",
                    "objects",
                ],
            )
            .await?;
            let alt = std::env::join_paths([objects]).map_err(|_| "unsupported_filename")?;
            (db, Some(PathBuf::from(alt)))
        };
        let index = scratch.path().join("index");
        let paths = scratch.path().join("paths");
        let mut spec = Vec::new();
        for file in &files {
            spec.extend_from_slice(file.as_bytes());
            spec.push(0);
        }
        tokio::fs::write(&paths, spec)
            .await
            .map_err(|_| "snapshot_unavailable")?;
        // Use a private Git directory as well as a private index. In particular,
        // project-local clean filters and hooks must not run during planning.
        let date = OsStr::new("2000-01-01T00:00:00Z");
        let mut env = vec![
            ("GIT_DIR", repo.as_os_str()),
            ("GIT_WORK_TREE", path.as_os_str()),
            ("GIT_INDEX_FILE", index.as_os_str()),
            ("GIT_AUTHOR_DATE", date),
            ("GIT_COMMITTER_DATE", date),
        ];
        if let Some(objects) = &alternate {
            env.push(("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects.as_os_str()));
        }
        git::run_with(path, &["read-tree", &head], &env).await?;
        let arg = format!(
            "--pathspec-from-file={}",
            paths.to_str().ok_or("unsupported_filename")?
        );
        git::run_with(
            path,
            &[
                "--literal-pathspecs",
                "add",
                "-A",
                "-f",
                "--pathspec-file-nul",
                &arg,
            ],
            &env,
        )
        .await?;
        let tree = git::run_with(path, &["write-tree"], &env).await?;
        let raw = git::run_with(
            path,
            &[
                "diff-tree",
                "-r",
                "--no-renames",
                "--raw",
                "-z",
                &head,
                &tree,
            ],
            &env,
        )
        .await?;
        // A listed file could have been replaced with a directory or link
        // between status and add. Reject any extra entry, including ignored files.
        let mut entries = raw.split_terminator('\0');
        while let Some(entry) = entries.next() {
            if !matches!(
                entry.split_whitespace().nth(1),
                Some("000000" | "100644" | "100755")
            ) || !entries.next().is_some_and(|file| files.contains(file))
            {
                return Err("snapshot_sensitive");
            }
        }
        let base = git::run_with(
            path,
            &[
                "commit-tree",
                &tree,
                "-p",
                &head,
                "-m",
                "DogCodes private working tree",
            ],
            &env,
        )
        .await?;
        if !oid(&base) || git::source_head(path).await? != head {
            return Err("project_changed");
        }
        Ok(Self {
            base,
            shadow: None,
            source_head: Some(head),
            repo,
            alternate,
            _scratch: Some(scratch),
        })
    }

    pub(in crate::workflow) async fn read(&self, args: &[&str]) -> Result<String> {
        if let Some(objects) = &self.alternate {
            git::run_with(
                &self.repo,
                args,
                &[("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects.as_os_str())],
            )
            .await
        } else {
            git::run(&self.repo, args).await
        }
    }
}

/// Compare tracked content against the authorized snapshot, not the user's
/// index. New paths are separately protected by git apply's creation checks.
pub(super) async fn check_adoption(
    project: &Path,
    db: &Path,
    base: &str,
    head: &str,
) -> Result<()> {
    let scratch = tempfile::tempdir().map_err(|_| "snapshot_unavailable")?;
    let index = scratch.path().join("index");
    let env = [
        ("GIT_DIR", db.as_os_str()),
        ("GIT_WORK_TREE", project.as_os_str()),
        ("GIT_INDEX_FILE", index.as_os_str()),
    ];
    git::run_with(project, &["read-tree", base], &env).await?;
    let args = [
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--name-only",
        "--no-renames",
        "-z",
        base,
    ];
    let mut incoming = args.to_vec();
    incoming.extend([head, "--"]);
    let delta = git::run(db, &incoming).await?;
    let touched: BTreeSet<_> = delta.split_terminator('\0').collect();
    let mut local = args.to_vec();
    local.push("--");
    let changed = git::run_with(project, &local, &env).await?;
    if changed
        .split_terminator('\0')
        .any(|file| touched.contains(file))
    {
        return Err("project_changed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    async fn project() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        git::run(dir, &["init"]).await.unwrap();
        fs::write(dir.join(".gitignore"), ".env\n").unwrap();
        fs::write(dir.join("package.json"), "{}").unwrap();
        fs::write(dir.join("old.ts"), "old").unwrap();
        git::run(dir, &["add", "."]).await.unwrap();
        git::run(dir, &["commit", "-m", "fixture"]).await.unwrap();
        root
    }

    #[tokio::test]
    async fn workflow_snapshot_is_repeatable_and_leaves_the_real_index_alone() {
        let root = project().await;
        let dir = root.path();
        let head = git::source_head(dir).await.unwrap();
        assert_eq!(Snapshot::capture(dir, None).await.unwrap().base, head);
        fs::write(dir.join("package.json"), "staged").unwrap();
        git::run(dir, &["add", "package.json"]).await.unwrap();
        fs::write(dir.join("package.json"), "visible").unwrap();
        fs::remove_file(dir.join("old.ts")).unwrap();
        fs::write(dir.join("新 功能.tsx"), "new").unwrap();
        fs::write(dir.join(".env"), "excluded").unwrap();
        let original_index = fs::read(dir.join(".git/index")).unwrap();
        let before = git::run(dir, &["count-objects", "-v"]).await.unwrap();
        let preview = Snapshot::capture(dir, None).await.unwrap();
        assert_eq!(preview.source_head.as_ref(), Some(&head));
        assert_eq!(
            preview
                .read(&["show", &format!("{}:package.json", preview.base)])
                .await
                .unwrap(),
            "visible"
        );
        assert_eq!(
            preview
                .read(&["show", &format!("{}:新 功能.tsx", preview.base)])
                .await
                .unwrap(),
            "new"
        );
        assert!(
            preview
                .read(&["show", &format!("{}:.env", preview.base)])
                .await
                .is_err()
        );
        assert!(
            preview
                .read(&["show", &format!("{}:old.ts", preview.base)])
                .await
                .is_err()
        );
        let private = tempfile::tempdir().unwrap();
        git::init(private.path(), dir.to_str().unwrap(), &head)
            .await
            .unwrap();
        let db = private.path().join("objects.git");
        let actual = Snapshot::capture(dir, Some(&db)).await.unwrap();
        assert_eq!(actual.base, preview.base);
        assert_eq!(
            git::run(&db, &["show", &format!("{}:新 功能.tsx", actual.base)])
                .await
                .unwrap(),
            "new"
        );
        assert_eq!(
            git::run(dir, &["count-objects", "-v"]).await.unwrap(),
            before
        );
        assert_eq!(fs::read(dir.join(".git/index")).unwrap(), original_index);
        assert_eq!(git::source_head(dir).await.unwrap(), head);
        check_adoption(dir, &db, &actual.base, &head).await.unwrap();
        fs::write(dir.join("package.json"), "later").unwrap();
        assert_ne!(
            Snapshot::capture(dir, None).await.unwrap().base,
            actual.base
        );
        assert_eq!(
            check_adoption(dir, &db, &actual.base, &head).await,
            Err("project_changed")
        );
    }

    #[tokio::test]
    async fn workflow_snapshot_refuses_secrets_and_merge_state() {
        let root = project().await;
        let dir = root.path();
        fs::write(dir.join("auth.pem"), "local").unwrap();
        assert_eq!(
            Snapshot::capture(dir, None).await.err(),
            Some("snapshot_sensitive")
        );
        fs::write(dir.join(".git/MERGE_HEAD"), "busy").unwrap();
        assert_eq!(
            Snapshot::capture(dir, None).await.err(),
            Some("repository_busy")
        );
    }

    #[tokio::test]
    #[ignore = "explicit local Git project, no model or network"]
    async fn workflow_snapshot_local_probe() {
        let path = PathBuf::from(std::env::var_os("DOGCODES_SNAPSHOT_PROJECT").unwrap())
            .canonicalize()
            .unwrap();
        let state = || {
            git::run(
                &path,
                &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
            )
        };
        let before = state().await.unwrap();
        let preview = Snapshot::capture(&path, None).await.unwrap();
        let head = preview
            .source_head
            .as_ref()
            .expect("use a modified repository");
        let root = tempfile::tempdir().unwrap();
        git::init(root.path(), path.to_str().unwrap(), head)
            .await
            .unwrap();
        let db = root.path().join("objects.git");
        let snapshot = Snapshot::capture(&path, Some(&db)).await.unwrap();
        assert_eq!(snapshot.base, preview.base);
        git::run(&db, &["fsck", "--connectivity-only", &snapshot.base])
            .await
            .unwrap();
        check_adoption(&path, &db, &snapshot.base, head)
            .await
            .unwrap();
        assert_eq!(before, state().await.unwrap());
        assert_eq!(git::source_head(&path).await.as_ref(), Ok(head));
    }
}
