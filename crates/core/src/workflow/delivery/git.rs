//! Private object database and worktrees. The selected project is only ever
//! queried for its baseline or read as a local fetch source.
use super::{Delivery, Path, PathBuf, Revision, Workflow, oid};
use agent_protocol::workflow::{Attempt, Node, NodeKind};
use std::{process::Stdio, time::Duration};
use tokio::process::Command;

type Result<T> = std::result::Result<T, &'static str>;

pub(in crate::workflow) async fn run(dir: &Path, args: &[&str]) -> Result<String> {
    run_with(dir, args, &[]).await
}

pub(super) async fn run_with(
    dir: &Path,
    args: &[&str],
    env: &[(&str, &std::ffi::OsStr)],
) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0");
    for var in ["PATH", "SystemRoot", "TMPDIR", "TEMP", "TMP"] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    cmd.envs(env.iter().copied())
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=DogCodes",
            "-c",
            "user.email=workflow@localhost",
            "-c",
            "gc.auto=0",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child =
        process_scope::OwnedChild::spawn_without_terminal(cmd).map_err(|_| "git_unavailable")?;
    let out = tokio::time::timeout(
        Duration::from_mins(2),
        child.quick_retirement().wait_with_output(2 * 1024 * 1024),
    )
    .await
    .map_err(|_| "git_timeout")?
    .map_err(|_| "git_output_limit")?;
    if !out.status.success() {
        return Err(
            if args.first() == Some(&"merge-tree") && out.status.code() == Some(1) {
                "merge_conflict"
            } else {
                "git_failed"
            },
        );
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(|_| "unsupported_filename")?
        .trim_end_matches(['\n', '\r'])
        .to_owned())
}

pub(super) async fn source_head(path: &Path) -> Result<String> {
    if !path.is_absolute()
        || !run(path, &["rev-parse", "--show-prefix"]).await?.is_empty()
        || run(path, &["rev-parse", "--is-inside-work-tree"]).await? != "true"
    {
        return Err("repository_root_required");
    }
    let head = run(path, &["rev-parse", "--verify", "HEAD^{commit}"]).await?;
    if !oid(&head) {
        return Err("git_failed");
    }
    let admin = run(path, &["rev-parse", "--absolute-git-dir"]).await?;
    if [
        "MERGE_HEAD",
        "REBASE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "index.lock",
        "sequencer",
    ]
    .iter()
    .any(|f| Path::new(&admin).join(f).exists())
        || path.join(".gitmodules").exists()
        || Path::new(&admin).join("info/sparse-checkout").is_file()
    {
        return Err("repository_busy");
    }
    Ok(head)
}

pub(super) async fn init_db(root: &Path, head: &str) -> Result<PathBuf> {
    let format = if head.len() == 64 {
        "--object-format=sha256"
    } else {
        "--object-format=sha1"
    };
    run(root, &["init", "--bare", format, "objects.git"]).await?;
    Ok(root.join("objects.git"))
}

pub(super) async fn init(root: &Path, project: &str, base: &str) -> Result<()> {
    let db = init_db(root, base).await?;
    tokio::fs::write(
        db.join("info/exclude"),
        b"/.dogcodes-mail-*.json\n/.dogcodes-ask-*.json\n",
    )
    .await
    .map_err(|_| "workspace_missing")?;
    run(
        &db,
        &[
            "fetch",
            "--no-tags",
            "--no-recurse-submodules",
            "--",
            project,
            base,
        ],
    )
    .await?;
    run(&db, &["update-ref", "refs/heads/baseline", base]).await?;
    Ok(())
}

pub(in crate::workflow) fn db(d: &Delivery) -> PathBuf {
    Path::new(&d.directory).join("objects.git")
}
pub(in crate::workflow) fn task(d: &Delivery, a: &Attempt) -> PathBuf {
    Path::new(&d.directory).join(a.task_id.as_str())
}
pub(in crate::workflow) fn candidate(d: &Delivery) -> PathBuf {
    Path::new(&d.directory).join(format!("integration-{}", d.head))
}

async fn verify_tree(d: &Delivery, path: &Path, base: &str) -> Result<()> {
    let canonical = |p: &Path| p.canonicalize().map_err(|_| "workspace_missing");
    let root = Path::new(&d.directory);
    if path.is_symlink()
        || canonical(root)? != root
        || canonical(&db(d))? != db(d)
        || canonical(path)?.parent() != Some(root)
        || canonical(Path::new(
            &run(
                path,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .await?,
        ))? != canonical(&db(d))?
        || run(path, &["rev-parse", "HEAD"]).await? != base
    {
        return Err("workspace_changed");
    }
    Ok(())
}

pub(in crate::workflow) async fn checkout(d: &Delivery, path: &Path, base: &str) -> Result<()> {
    if !path.exists() {
        let branch = path
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or("workspace_missing")?;
        run(
            &db(d),
            &[
                "worktree",
                "add",
                "-b",
                branch,
                "--",
                path.to_str().ok_or("workspace_missing")?,
                base,
            ],
        )
        .await?;
    }
    verify_tree(d, path, base).await?;
    if !run(path, &["status", "--porcelain", "-z"])
        .await?
        .is_empty()
    {
        return Err("workspace_changed");
    }
    Ok(())
}

fn protected(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let file = lower.rsplit('/').next().unwrap_or("");
    lower.split('/').any(|p| {
        matches!(
            p,
            ".github"
                | ".gitlab"
                | ".husky"
                | ".agents"
                | ".claude"
                | ".codex"
                | ".git"
                | ".vscode"
                | "node_modules"
        )
    }) || file.starts_with(".dogcodes-")
        || file.starts_with(".env")
        || matches!(
            Path::new(file).extension().and_then(|s| s.to_str()),
            Some("pem" | "key" | "sh")
        )
        || matches!(
            file,
            ".gitmodules"
                | ".gitattributes"
                | ".gitignore"
                | ".npmrc"
                | "agents.md"
                | "claude.md"
                | "package.json"
                | "cargo.toml"
                | "build.rs"
                | "makefile"
                | "pyproject.toml"
                | "setup.py"
                | "conftest.py"
                | "go.mod"
        )
        || file.starts_with("tsconfig")
        || matches!(
            file,
            "package-lock.json"
                | "pnpm-lock.yaml"
                | "yarn.lock"
                | "cargo.lock"
                | "bun.lock"
                | ".yarnrc.yml"
                | ".pnpmfile.cjs"
                | "pnpm-workspace.yaml"
        )
        || file.contains(".config.")
}

pub(super) async fn integrate(
    w: &Workflow,
    d: &Delivery,
    n: &Node,
    a: &Attempt,
) -> Result<Revision> {
    let path = task(d, a);
    let base = a.base.as_deref().ok_or("workspace_missing")?;
    verify_tree(d, &path, base).await?;
    // Only touch the index in this private task worktree. Materialize the
    // exact tree, including newly created files, without using agent commits.
    run(&path, &["add", "-A", "--", "."]).await?;
    let tree = run(&path, &["write-tree"]).await?;
    let files = run(
        &path,
        &["diff", "--no-renames", "--name-only", "-z", base, &tree],
    )
    .await?
    .split_terminator('\0')
    .map(str::to_owned)
    .collect::<Vec<_>>();
    if files.len() > 1024 || files.iter().any(|f| protected(f)) {
        return Err("sensitive_changes");
    }
    if n.kind != NodeKind::Test
        && w.plan
            .delivery
            .as_ref()
            .is_some_and(|p| p.ui_runtime.is_some())
        && files
            .iter()
            .any(|f| f.eq_ignore_ascii_case("tests/dogcodes-ui.json"))
    {
        return Err("test_scope_changed");
    }
    if n.kind == NodeKind::Test
        && files.iter().any(|path| {
            let file = path.rsplit('/').next().unwrap_or("");
            !(path
                .split('/')
                .any(|part| matches!(part, "tests" | "test" | "__tests__" | "fixtures" | "spec"))
                || file.contains(".test.")
                || file.contains(".spec.")
                || file.ends_with("_test.go")
                || file.starts_with("test_"))
        })
    {
        return Err("test_scope_changed");
    }
    let raw = run(&path, &["diff", "--raw", "--no-renames", "-z", base, &tree]).await?;
    if raw
        .split_terminator('\0')
        .step_by(2)
        .any(|header| matches!(header.split_whitespace().nth(1), Some("120000" | "160000")))
    {
        return Err("sensitive_changes");
    }
    if files.is_empty() && n.kind == NodeKind::Implement && d.round == 1 {
        return Err("missing_changes");
    }
    let before = &d.head;
    let source = if files.is_empty() {
        base.to_owned()
    } else {
        run(
            &path,
            &[
                "commit-tree",
                &tree,
                "-p",
                base,
                "-m",
                &format!("{} / {} #{}", w.id, n.id, a.number),
            ],
        )
        .await?
    };
    let repo = db(d);
    run(
        &repo,
        &[
            "update-ref",
            &format!("refs/dogcodes/tasks/{}", a.task_id),
            &source,
        ],
    )
    .await?;
    let result = if w.plan.delivery.as_ref().is_some_and(|p| p.candidates) || before == base {
        source.clone()
    } else if base == source {
        before.clone()
    } else {
        let merged = run(&repo, &["merge-tree", "--write-tree", before, &source]).await?;
        if !oid(&merged) {
            return Err("merge_unverified");
        }
        run(
            &repo,
            &[
                "commit-tree",
                &merged,
                "-p",
                before,
                "-p",
                &source,
                "-m",
                "Integrate workflow contribution",
            ],
        )
        .await?
    };
    run(&repo, &["merge-base", "--is-ancestor", &source, &result]).await?;
    if !w.plan.delivery.as_ref().is_some_and(|p| p.candidates) {
        run(&repo, &["merge-base", "--is-ancestor", before, &result]).await?;
    }
    run(
        &repo,
        &[
            "update-ref",
            &format!("refs/dogcodes/integrations/{}", a.task_id),
            &result,
        ],
    )
    .await?;
    Ok(Revision {
        node: n.id.clone(),
        attempt: a.number,
        base: base.to_owned(),
        source,
        before: before.clone(),
        result,
        files,
    })
}
