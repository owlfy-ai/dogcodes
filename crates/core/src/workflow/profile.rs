//! Bounded planning context. Resolve only blobs from one pinned Git tree.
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
    ) -> Result<Value, &'static str> {
        if paths.len() > 4 || paths.iter().any(|p| !source(p)) {
            return Err("unsupported_path");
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
}
