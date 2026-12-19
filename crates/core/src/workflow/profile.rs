//! Bounded planning context. Pin a Git tree or the digest of a temporary folder.
//! Only allowlisted source paths and redacted snippets leave this module.
use super::{bot::clip, delivery::snapshot::Snapshot, project::BotProject};
use serde_json::{Value, json};
use std::path::Path;

fn source(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    path.len() <= 220
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && !lower.split('/').any(|part| {
            part.is_empty()
                || part.starts_with('.')
                || matches!(
                    part,
                    "vendor" | "node_modules" | "dist" | "build" | "target" | "private"
                )
        })
        && ![
            "secret",
            "credential",
            "password",
            "token",
            "private_key",
            "keychain",
            "config.local",
        ]
        .iter()
        .any(|key| lower.contains(key))
        && (matches!(
            lower.as_str(),
            "package.json" | "pubspec.yaml" | "cargo.toml" | "go.mod" | "pyproject.toml"
        ) || matches!(
            lower.rsplit_once('.').map(|(_, e)| e),
            Some(
                "md" | "rs"
                    | "ts"
                    | "tsx"
                    | "js"
                    | "mjs"
                    | "cjs"
                    | "jsx"
                    | "vue"
                    | "dart"
                    | "go"
                    | "swift"
                    | "kt"
                    | "py"
                    | "java"
                    | "sql"
                    | "html"
                    | "css"
            )
        ))
}

impl crate::Core {
    pub(super) async fn inspect_project(
        &self,
        project: &BotProject,
        paths: &[String],
        pinned: Option<&str>,
        query: Option<&str>,
    ) -> Result<Value, &'static str> {
        if paths.len() > 4 || paths.iter().any(|p| !source(p)) {
            return Err("unsupported_path");
        }
        if query.is_some_and(|q| {
            !paths.is_empty()
                || q.trim().is_empty()
                || q.len() > 128
                || q.chars().any(char::is_control)
        }) {
            return Err("unsupported_query");
        }
        if project.temporary {
            let root = project.root.clone();
            let paths = paths.to_vec();
            let query = query.map(str::to_owned);
            let mut data = tokio::task::spawn_blocking(move || {
                inspect_folder(&root, &paths, query.as_deref())
            })
            .await
            .map_err(|_| "unavailable")??;
            if pinned.is_some_and(|h| data["head"] != h) {
                return Err("project_changed");
            }
            if let Some(files) = data["snippets"].as_object_mut() {
                files.retain(|_, v| {
                    self.redactor
                        .redact(v.as_str().unwrap_or_default())
                        .finding_count()
                        == 0
                });
            }
            return Ok(data);
        }
        let info = self
            .repository
            .bootstrap()
            .await
            .map_err(|_| "unavailable")?
            .projects
            .into_iter()
            .find(|p| {
                p.project_id == project.id
                    && p.stream_version == project.version
                    && p.target_id.is_none()
                    && p.additional_directories.is_empty()
            })
            .ok_or("scope_conflict")?;
        let root = Path::new(&info.path);
        let snapshot = Snapshot::capture(root, None).await?;
        let head = &snapshot.base;
        if pinned.is_some_and(|h| h != head) {
            return Err("project_changed");
        }
        let tree = snapshot.read(&["ls-tree", "-r", "-z", head]).await?;
        let files = tree
            .split_terminator('\0')
            .filter_map(|line| {
                let (desc, path) = line.split_once('\t')?;
                (desc.starts_with("100") && source(path))
                    .then_some((path, desc.split_whitespace().nth(2)?))
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut snippets = json!({});
        for path in paths {
            let blob = files.get(path.as_str()).ok_or("unsupported_path")?;
            let raw = snapshot.read(&["cat-file", "blob", blob]).await?;
            let excerpt = clip(&raw, 5000);
            let redacted = self.redactor.redact(&excerpt);
            if redacted.finding_count() == 0 {
                snippets[path] = json!(excerpt);
            }
        }
        if let Some(q) = query {
            let hits = match snapshot
                .read(&[
                    "grep",
                    "--no-textconv",
                    "-I",
                    "-i",
                    "-l",
                    "-z",
                    "-F",
                    "-e",
                    q,
                    head,
                    "--",
                ])
                .await
            {
                Ok(v) => v,
                Err("git_failed") => String::new(),
                Err(e) => return Err(e),
            };
            for (file, blob) in hits
                .split_terminator('\0')
                .filter_map(|s| s.split_once(':').and_then(|(_, f)| files.get_key_value(f)))
                .take(10)
            {
                let raw = snapshot.read(&["cat-file", "blob", blob]).await?;
                let excerpt = matches_in(&raw, q);
                if !excerpt.is_empty() && self.redactor.redact(&excerpt).finding_count() == 0 {
                    snippets[*file] = json!(excerpt);
                }
            }
        }
        let roots = files
            .keys()
            .filter_map(|p| p.split('/').next())
            .collect::<std::collections::BTreeSet<_>>();
        let dirty = snapshot.source_head.is_some();
        Ok(
            json!({"head":head,"dirty":dirty,"shadow":snapshot.shadow,"trackedSourceCount":files.len(),
            "roots":roots.iter().take(100).collect::<Vec<_>>(),"files":files.keys().take(400).collect::<Vec<_>>(),
            "snippets":snippets,"projectChecks":super::delivery::profile_checks(root, snapshot.shadow.is_some())}),
        )
    }
}

fn matches_in(raw: &str, query: &str) -> String {
    let needle = query.to_lowercase();
    raw.lines()
        .enumerate()
        .filter(|(_, line)| line.to_lowercase().contains(&needle))
        .take(6)
        .map(|(i, line)| format!("{}: {}", i + 1, clip(line, 240)))
        .collect::<Vec<_>>()
        .join("\n")
}

// Read only regular allowlisted source under the exact directory. No checkout,
// project registration or external command (including Git filters) is needed.
// This also works for a package inside a larger checkout.
fn inspect_folder(
    root: &Path,
    paths: &[String],
    query: Option<&str>,
) -> Result<Value, &'static str> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    if super::folders::resolve(root.to_str().ok_or("unsupported_path")?).as_deref() != Some(root) {
        return Err("project_changed");
    }
    let mut files = vec![];
    let mut snippets = json!({});
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut partial = false;
    let mut hits = 0;
    let walker = ignore::WalkBuilder::new(root)
        .require_git(false)
        .git_global(false)
        .follow_links(false)
        .max_depth(Some(32))
        .sort_by_file_path(std::cmp::Ord::cmp)
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_some_and(|kind| kind.is_dir())
                || !matches!(
                    e.file_name().to_str(),
                    Some("vendor" | "node_modules" | "dist" | "build" | "target" | "private")
                )
        })
        .build();
    for (i, entry) in walker.enumerate() {
        if i >= 40000 || bytes >= 64 * 1024 * 1024 {
            partial = true;
            break;
        }
        let Ok(entry) = entry else {
            partial = true;
            continue;
        };
        if !entry.file_type().is_some_and(|f| f.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(file) = path
            .strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .filter(|s| source(s))
        else {
            continue;
        };
        if path.canonicalize().ok().as_deref() != Some(path) {
            continue;
        }
        let Ok(f) = std::fs::File::open(path) else {
            partial = true;
            continue;
        };
        let mut buf = vec![];
        if f.take(1024 * 1024 + 1).read_to_end(&mut buf).is_err() {
            partial = true;
            continue;
        }
        bytes += buf.len();
        if buf.len() > 1024 * 1024 {
            partial = true;
            continue;
        }
        let Ok(raw) = std::str::from_utf8(&buf) else {
            continue;
        };
        hash.update(file.as_bytes());
        hash.update([0]);
        hash.update(Sha256::digest(&buf));
        files.push(file.to_owned());
        if paths.iter().any(|p| p == file) {
            snippets[file] = json!(clip(raw, 5000));
        } else if let Some(q) = query
            && hits < 10
        {
            let lines = matches_in(raw, q);
            if !lines.is_empty() {
                snippets[file] = json!(lines);
                hits += 1;
            }
        }
    }
    if paths.iter().any(|p| snippets.get(p).is_none()) {
        return Err("unsupported_path");
    }
    let count = files.len();
    files.truncate(400);
    Ok(
        json!({"head":hex::encode(hash.finalize()),"files":files,"trackedSourceCount":count,"snippets":snippets,"partial":partial}),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_project_source() {
        for path in [
            "/tmp/x.js",
            "../x.py",
            "abc/.env.ts",
            "src/secrets.ts",
            "app/keychain.js",
            ".git/config",
            "a:b.ts",
            "a\\b.rs",
            "var/credentials.json",
        ] {
            assert!(!super::source(path));
        }
        assert!(super::source("src/订单.tsx"));
    }

    #[test]
    fn temporary_scan_is_scoped_filtered_and_pinned() {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("server");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(".gitignore"), "ignored.go\n").unwrap();
        for path in ["ignored.go", "secrets.go", ".env.ts", "../outside.go"] {
            fs::write(root.join(path), "do not include").unwrap();
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("../outside.go"), root.join("link.go")).unwrap();
            std::os::unix::fs::symlink(&root, root.join("linked")).unwrap();
            assert!(
                super::super::folders::resolve(root.join("linked").to_str().unwrap()).is_none()
            );
        }
        fs::write(root.join("main.go"), "package server\nfunc Charge() {}").unwrap();
        let first = super::inspect_folder(&root, &[], Some("charge")).unwrap();
        assert_eq!(first["files"], serde_json::json!(["main.go"]));
        assert_eq!(first["snippets"]["main.go"], "2: func Charge() {}");
        assert!(super::inspect_folder(&root, &["../outside.go".into()], None).is_err());
        fs::write(root.join("main.go"), "package updated").unwrap();
        let after = super::inspect_folder(&root, &[], None).unwrap();
        assert_ne!(first["head"], after["head"]);
    }
}
