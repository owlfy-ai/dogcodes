//! Resolve composer references on the execution host, including unsent drafts.
//! All paths are relative to roots obtained from the authorized project.
use super::{file_index, list_directory, resolve};
use crate::ReviewFacts;
use redaction::{DeterministicRedactor, SecretRedactor};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    pub project: String,
    pub version: u64,
    pub task: Option<String>,
    pub action: Action,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Analysts,
    Commands {
        executor: agent_domain::ExecutorRef,
    },
    Files {
        query: String,
    },
    Inspect {
        root: usize,
        path: String,
        directory: bool,
    },
    Skills,
    Skill {
        root: usize,
        path: String,
    },
}
const INVALID: &str = "backendText.projectMissing";
const MAX: usize = 128;
pub async fn dispatch(
    core: &dyn ReviewFacts,
    query: Query,
    personal: bool,
) -> Result<Value, String> {
    let snapshot = core.bootstrap().await?;
    let project = snapshot
        .projects
        .iter()
        .find(|p| p.project_id.as_str() == query.project && p.stream_version == query.version)
        .ok_or(INVALID)?;
    if project.target_id.is_some() && core.on_hub() {
        return Err(INVALID.into());
    }
    let roots: Vec<PathBuf> = if let Some(task) = query.task {
        let row = snapshot
            .tasks
            .iter()
            .find(|t| t.task_id.as_str() == task && t.project_id == project.project_id)
            .ok_or(INVALID)?;
        row.directories(project)
            .into_iter()
            .map(PathBuf::from)
            .collect()
    } else {
        std::iter::once(&project.path)
            .chain(&project.additional_directories)
            .map(PathBuf::from)
            .collect()
    };
    tokio::task::spawn_blocking(move || read(&roots, query.action, personal))
        .await
        .map_err(|_| INVALID.to_string())?
}

fn read(roots: &[PathBuf], action: Action, personal: bool) -> Result<Value, String> {
    match action {
        Action::Commands { .. } | Action::Analysts => Err(INVALID.into()),
        Action::Files { query } => files(roots, &query),
        Action::Inspect {
            root,
            path,
            directory,
        } => {
            let base = roots.get(root).ok_or(INVALID)?;
            let target = resolve(base, &path)?;
            if directory {
                if !target.is_dir() {
                    return Err(INVALID.into());
                }
                let entries = list_directory(base, &path)?;
                Ok(
                    json!({"directory":true,"count":entries.len(),"text":entries.iter().take(32).map(|e|e.name.as_str()).collect::<Vec<_>>().join("\n")}),
                )
            } else {
                snippet(&target, false)
            }
        }
        Action::Skills => Ok(json!(skills(roots, personal))),
        Action::Skill { root, path } => {
            let sources = skill_roots(roots, personal);
            let (base, _) = sources.get(root).ok_or(INVALID)?;
            let (name, leaf) = path.split_once('/').ok_or(INVALID)?;
            if leaf != "SKILL.md" || !valid_name(name) {
                return Err(INVALID.into());
            }
            snippet(&resolve(base, &path)?, true)
        }
    }
}

fn snippet(target: &Path, skill: bool) -> Result<Value, String> {
    if !target.is_file() {
        return Err(INVALID.into());
    }
    let limit = if skill { 64 * 1024 } else { 32 * 1024 };
    let mut raw = vec![];
    std::fs::File::open(target)
        .map_err(|_| INVALID)?
        .take(limit + 1)
        .read_to_end(&mut raw)
        .map_err(|_| INVALID)?;
    let truncated = raw.len() as u64 > limit;
    if truncated {
        raw.pop();
    }
    let version = hex::encode(Sha256::digest(&raw));
    let text = (!raw.contains(&0)).then(|| {
        DeterministicRedactor
            .redact(&String::from_utf8_lossy(&raw))
            .text
    });
    Ok(json!({"text":text,"version":version,"truncated":truncated}))
}

fn files(roots: &[PathBuf], query: &str) -> Result<Value, String> {
    if query.len() > 512 {
        return Err(INVALID.into());
    }
    let query = query.trim().replace('\\', "/").to_lowercase();
    let mut entries = vec![];
    let mut truncated = false;
    let mut partial = file_index::search(
        roots,
        !query.is_empty(),
        |e| {
            let name = e.lower.rsplit('/').next().unwrap_or_default();
            name != ".git"
                && (!e.noise
                    || query.contains(name)
                    || (name.starts_with('.') && query.starts_with('.')))
        },
        |root, e| {
            let path = &e.lower;
            let name = path.rsplit('/').next().unwrap_or_default();
            let rank = if name == query {
                0
            } else if name.starts_with(&query) {
                1
            } else if path.contains(&query) {
                2
            } else {
                let mut chars = path.chars();
                if !query.chars().all(|c| chars.any(|x| x == c)) {
                    return true;
                }
                3
            };
            entries.push((rank, root, e.path.clone(), e.directory));
            if entries.len() == MAX * 4 {
                entries.sort();
                entries.truncate(MAX);
                truncated = true;
                // Keep scanning. An exact match may be in the final directory.
            }
            true
        },
    );
    entries.sort();
    partial |= truncated || entries.len() > MAX;
    let files: Vec<_> = entries
        .into_iter()
        .take(MAX)
        .map(|(_, root, path, directory)| json!({"root":root,"path":path,"directory":directory}))
        .collect();
    Ok(json!({"files":files,"partial":partial}))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
}
fn skill_roots(roots: &[PathBuf], personal: bool) -> Vec<(PathBuf, String)> {
    let mut sources = vec![];
    let mut add = |base: &Path, label: &str| {
        for rel in [".agents/skills", ".claude/skills", ".codex/skills"] {
            if let Ok(path) = resolve(base, rel) {
                sources.push((path, format!("{label}/{rel}")));
            }
        }
    };
    for (index, root) in roots.iter().enumerate() {
        add(root, &format!("#{}", index + 1));
    }
    if personal && let Some(home) = std::env::home_dir() {
        add(&home, "~");
    }
    sources
}
fn skills(roots: &[PathBuf], personal: bool) -> Vec<Value> {
    let mut out = vec![];
    for (root, (base, source)) in skill_roots(roots, personal).iter().enumerate() {
        let Ok(children) = list_directory(base, "") else {
            continue;
        };
        for e in children
            .into_iter()
            .take(512)
            .filter(|e| e.directory && valid_name(&e.name))
        {
            let path = format!("{}/SKILL.md", e.name);
            let Ok(target) = resolve(base, &path) else {
                continue;
            };
            let Ok(body) = snippet(&target, true) else {
                continue;
            };
            let Some(text) = body["text"].as_str() else {
                continue;
            };
            let description = text
                .lines()
                .take(25)
                .find_map(|l| l.strip_prefix("description:"))
                .unwrap_or("")
                .trim()
                .chars()
                .take(200)
                .collect::<String>();
            out.push(json!({"root":root,"source":source,"path":path,"name":e.name,"description":description,"version":body["version"]}));
            if out.len() == MAX {
                return out;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_deep_match_wins_over_broad_root_hits_and_dependency_noise() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for i in 0..550 {
            std::fs::write(root.join(format!("file{i}")), "").unwrap();
        }
        for name in ["src", "node_modules"] {
            std::fs::create_dir(root.join(name)).unwrap();
            std::fs::write(root.join(name).join("file"), "").unwrap();
        }
        let roots = [root.to_owned()];
        let page = files(&roots, "file").unwrap();
        assert_eq!(page["files"][0]["path"], "src/file");
        assert_eq!(page["partial"], true);
        assert_eq!(
            files(&roots, "node_modules/file").unwrap()["files"][0]["path"],
            "node_modules/file"
        );
    }
    #[test]
    fn drafts_keep_root_identity_and_never_walk_outside() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let roots = [a.path().to_owned(), b.path().to_owned()];
        for root in &roots {
            std::fs::create_dir_all(root.join("src")).unwrap();
            std::fs::write(root.join("src/登录.ts"), "hello").unwrap();
        }
        let found = files(&roots, "登录").unwrap();
        assert_eq!(found["files"][1]["root"], 1);
        assert!(files(&roots, "src").unwrap()["files"][0]["directory"] == true);
        let inspect = |path: &str| {
            read(
                &roots,
                Action::Inspect {
                    root: 1,
                    path: path.into(),
                    directory: false,
                },
                false,
            )
        };
        assert_eq!(inspect("src/登录.ts").unwrap()["text"], "hello");
        assert!(inspect("../outside").is_err());
        let skill = b.path().join(".agents/skills/check");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\ndescription: tests\n---\nVerify",
        )
        .unwrap();
        let list = skills(&roots, false);
        assert_eq!(list[0]["description"], "tests");
        assert!(
            read(
                &roots,
                Action::Skill {
                    root: 0,
                    path: "../SKILL.md".into()
                },
                false
            )
            .is_err()
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(a.path(), b.path().join("escape")).unwrap();
            assert!(inspect("escape/src/登录.ts").is_err());
        }
    }
}
