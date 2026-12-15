//! The user folder remains an ordinary folder. Only the private database has
//! an index, history and worktrees. Refuse to reinterpret a broken checkout.
use super::{git, oid, snapshot};
use agent_protocol::workflow::ShadowSource;
use std::{collections::BTreeSet, ffi::OsStr, path::Path};

type Result<T> = std::result::Result<T, &'static str>;

pub(in crate::workflow) async fn classify(path: &Path) -> Result<Option<ShadowSource>> {
    if !path.is_absolute() || !path.is_dir() || path.is_symlink() {
        return Err("repository_root_required");
    }
    let root = path.canonicalize().map_err(|_| "workspace_missing")?;
    if root.join(".git").symlink_metadata().is_ok() {
        if git::run(path, &["rev-parse", "--verify", "HEAD^{commit}"])
            .await
            .is_ok()
        {
            return Ok(None);
        }
        // Only a genuine unborn branch qualifies. A missing object, detached
        // HEAD or unfinished repository operation cannot become a folder.
        let admin = root.join(".git");
        let branch = git::run(path, &["symbolic-ref", "HEAD"]).await?;
        if !admin.is_dir()
            || admin.is_symlink()
            || !branch.starts_with("refs/heads/")
            || !git::run(path, &["rev-parse", "--show-prefix"])
                .await?
                .is_empty()
            || !git::run(path, &["for-each-ref", "--count=1"])
                .await?
                .is_empty()
            || root.join(".gitmodules").exists()
            || [
                "index.lock",
                "MERGE_HEAD",
                "rebase-apply",
                "rebase-merge",
                "info/sparse-checkout",
            ]
            .iter()
            .any(|p| admin.join(p).exists())
        {
            return Err("repository_busy");
        }
        return Ok(Some(ShadowSource::Unborn));
    }
    if root.parent().is_none()
        || root
            .ancestors()
            .skip(1)
            .any(|p| p.join(".git").symlink_metadata().is_ok())
        || (root.join("HEAD").exists() && root.join("objects").is_dir())
    {
        return Err("repository_root_required");
    }
    Ok(Some(ShadowSource::Folder))
}

const EXCLUDES: &str = "node_modules/\ntarget/\ndist/\nbuild/\n.next/\n.nuxt/\n.cache/\n.dart_tool/\n.gradle/\n.venv/\nvenv/\n__pycache__/\ncoverage/\nPods/\n.DS_Store\n.svn/\n.hg/\n.idea/\n.env*\n.ssh/\n.aws/\n.gnupg/\n.kube/\n.dogcodes-*\n*.log\n*.zip\n*.tar.gz\n*.dmg\n*.apk\n*.ipa\n*.app/\n";

pub(super) async fn capture(root: &Path, db: &Path, kind: &ShadowSource) -> Result<String> {
    let scratch = tempfile::tempdir().map_err(|_| "snapshot_unavailable")?;
    let index = scratch.path().join("index");
    let excludes = scratch.path().join("exclude");
    tokio::fs::write(&excludes, EXCLUDES)
        .await
        .map_err(|_| "snapshot_unavailable")?;
    let date = OsStr::new("2000-01-01T00:00:00Z");
    let env = [
        ("GIT_DIR", db.as_os_str()),
        ("GIT_WORK_TREE", root.as_os_str()),
        ("GIT_INDEX_FILE", index.as_os_str()),
        ("GIT_AUTHOR_DATE", date),
        ("GIT_COMMITTER_DATE", date),
    ];
    git::run_with(root, &["read-tree", "--empty"], &env).await?;
    let exclude = format!(
        "--exclude-from={}",
        excludes.to_str().ok_or("unsupported_filename")?
    );
    let mut args = vec!["ls-files", "--others", "-z", "--exclude-standard", &exclude];
    // The temporary GIT_DIR has no knowledge of the original local exclusions.
    let info = root.join(".git/info");
    let local = info.join("exclude");
    let local_arg;
    if *kind == ShadowSource::Unborn && local.is_file() {
        if info.is_symlink() || local.is_symlink() {
            return Err("snapshot_sensitive");
        }
        local_arg = format!(
            "--exclude-from={}",
            local.to_str().ok_or("unsupported_filename")?
        );
        args.push(&local_arg);
    }
    let listed = git::run_with(root, &args, &env).await?;
    let mut paths = BTreeSet::new();
    let mut bytes = 0u64;
    for file in listed.split_terminator('\0') {
        if file.ends_with('/') || snapshot::sensitive(file) {
            continue;
        }
        if file.contains('\\') || file.split('/').any(|p| matches!(p, "" | "." | "..")) {
            return Err("unsupported_filename");
        }
        let meta = tokio::fs::symlink_metadata(root.join(file))
            .await
            .map_err(|_| "project_changed")?;
        if !meta.is_file() {
            continue;
        }
        bytes = bytes.saturating_add(meta.len());
        paths.insert(file);
        if paths.len() > 50_000 || bytes > 512 * 1024 * 1024 || meta.len() > 64 * 1024 * 1024 {
            return Err("folder_too_large");
        }
    }
    if !paths.is_empty() {
        let spec = scratch.path().join("paths");
        let mut pathspec = paths.iter().copied().collect::<Vec<_>>().join("\0");
        pathspec.push('\0');
        tokio::fs::write(&spec, pathspec)
            .await
            .map_err(|_| "snapshot_unavailable")?;
        let arg = format!(
            "--pathspec-from-file={}",
            spec.to_str().ok_or("unsupported_filename")?
        );
        git::run_with(
            root,
            &[
                "--literal-pathspecs",
                "add",
                "-f",
                "--pathspec-file-nul",
                &arg,
            ],
            &env,
        )
        .await?;
    }
    let tree = git::run_with(root, &["write-tree"], &env).await?;
    let staged = git::run(db, &["ls-tree", "-rz", &tree]).await?;
    for entry in staged.split_terminator('\0') {
        let (meta, path) = entry.split_once('\t').ok_or("snapshot_unavailable")?;
        if !(meta.starts_with("100644 blob ") || meta.starts_with("100755 blob "))
            || !paths.remove(path)
        {
            return Err("snapshot_sensitive");
        }
    }
    if !paths.is_empty() || classify(root).await?.as_ref() != Some(kind) {
        return Err("project_changed");
    }
    let base = git::run_with(
        root,
        &[
            "commit-tree",
            &tree,
            "-m",
            "DogCodes private folder baseline",
        ],
        &env,
    )
    .await?;
    if !oid(&base) {
        return Err("snapshot_unavailable");
    }
    Ok(base)
}

#[cfg(test)]
mod tests {
    use super::snapshot::Snapshot;
    use super::*;
    use std::fs;

    #[tokio::test]
    async fn workflow_shadow_folder_and_unborn_are_private_and_repeatable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let empty = Snapshot::capture(root, None).await.unwrap();
        assert_eq!(empty.shadow, Some(ShadowSource::Folder));
        assert!(
            empty
                .read(&["ls-tree", &empty.base])
                .await
                .unwrap()
                .is_empty()
        );
        for path in ["node_modules", "dist", ".ssh"] {
            fs::create_dir(root.join(path)).unwrap();
            fs::write(root.join(path).join("hidden"), "secret").unwrap();
        }
        fs::write(root.join(".gitignore"), "ignore.me\n").unwrap();
        for path in [
            ".env",
            "ignore.me",
            "key.pem",
            "credentials.json",
            "src file.ts",
        ] {
            fs::write(root.join(path), "draft").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join(".env"), root.join("env-link")).unwrap();
        let snap = Snapshot::capture(root, None).await.unwrap();
        assert_eq!(
            snap.read(&["ls-tree", "-r", "--name-only", &snap.base])
                .await
                .unwrap(),
            ".gitignore\nsrc file.ts"
        );
        assert_eq!(Snapshot::capture(root, None).await.unwrap().base, snap.base);
        assert!(!root.join(".git").exists());
        git::run(root, &["init"]).await.unwrap();
        fs::create_dir_all(root.join(".git/info")).unwrap();
        fs::write(root.join(".git/info/exclude"), "local-only\n").unwrap();
        fs::write(root.join("local-only"), "private").unwrap();
        git::run(root, &["add", "src file.ts"]).await.unwrap();
        fs::write(root.join("src file.ts"), "edited").unwrap();
        let unborn = Snapshot::capture(root, None).await.unwrap();
        assert_eq!(unborn.shadow, Some(ShadowSource::Unborn));
        assert_ne!(unborn.base, snap.base);
        assert_eq!(
            unborn
                .read(&["ls-tree", "-r", "--name-only", &unborn.base])
                .await
                .unwrap(),
            ".gitignore\nsrc file.ts"
        );
        assert_eq!(
            git::run(root, &["show", ":src file.ts"]).await.unwrap(),
            "draft"
        );
        assert!(git::source_head(root).await.is_err());
        assert!(Snapshot::capture(&root.join("dist"), None).await.is_err());
    }
}
