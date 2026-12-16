//! A model can select a local folder by handle. It cannot mint handles from
//! tool output, conversation history, a paired device or an inferred memory.
use super::project::BotProject;
use agent_domain::ProjectId;
use agent_protocol::{
    ActorRef, ProjectSummary,
    workflow::{MemoryEntry, MemorySource},
};
use std::path::{Component, Path, PathBuf};

const LINK: &str = "📁 ";

pub(super) fn binding(note: &MemoryEntry) -> Option<(&str, &str)> {
    if note.author != ActorRef::LocalUser
        || note.project_id.is_some()
        || note.meta.as_ref()?.source != MemorySource::Manual
    {
        return None;
    }
    note.text.strip_prefix(LINK)?.split_once(" → ")
}

pub(super) fn link(name: &str, root: &Path) -> Option<String> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > 128
        || name.contains(['/', '\\', '→'])
        || name.chars().any(char::is_control)
    {
        return None;
    }
    Some(format!("{LINK}{name} → {}", root.to_str()?))
}

// Parse path syntax only. The agent decides the meaning of the message.
// Quoting also permits spaces and punctuation in file names.
pub(super) fn literals(text: &str) -> Vec<&str> {
    let mut found = vec![];
    let mut end = 0;
    for (i, c) in text.char_indices() {
        if i < end || !matches!(c, '~' | '/') {
            continue;
        }
        let rest = &text[i..];
        if rest.starts_with("//") || (c == '~' && !rest.starts_with("~/")) {
            continue;
        }
        let prev = text[..i].chars().next_back();
        let quote = match prev {
            Some(q @ ('"' | '\'' | '\u{60}')) => Some(q),
            Some('“') => Some('”'),
            Some('「') => Some('」'),
            Some(c) if c.is_ascii() && !c.is_whitespace() && !"([=,".contains(c) => continue,
            _ => None,
        };
        let path = if let Some(q) = quote {
            let Some((p, _)) = rest.split_once(q) else {
                continue;
            };
            p
        } else {
            rest.split(|v: char| {
                v.is_whitespace() || "，。？！：、；,;!?()（）[]<>\"'\u{60}".contains(v)
            })
            .next()
            .unwrap_or_default()
        };
        end = i + path.len();
        let path = if quote.is_none() && !path.ends_with("..") && !path.ends_with("/.") {
            path.strip_suffix('.').unwrap_or(path)
        } else {
            path
        };
        if path.trim_end_matches('/').len() > 1 && !found.contains(&path) {
            found.push(path);
            if found.len() == 4 {
                break;
            }
        }
    }
    found
}

pub(super) fn resolve(raw: &str) -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let path = if let Some(p) = raw.strip_prefix("~/") {
        if p.starts_with('/') {
            return None;
        }
        home.join(p)
    } else {
        PathBuf::from(raw)
    };
    let safe = |p: &Path| {
        p.is_absolute()
            && !p.components().any(|part| match part {
                Component::ParentDir => true,
                Component::Normal(n) => {
                    let name = n.to_string_lossy();
                    name.starts_with('.') && !name.starts_with(".tmp")
                }
                _ => false,
            })
    };
    if !safe(&path) || path.is_symlink() || raw.chars().any(char::is_control) {
        return None;
    }
    // Reject indirection below a system alias such as macOS /var or /tmp.
    // In particular, a stored association cannot silently follow a new link.
    if path.ancestors().any(|p| {
        p.is_symlink()
            && !(cfg!(target_os = "macos") && matches!(p.to_str(), Some("/tmp" | "/var")))
    }) {
        return None;
    }
    let root = path.canonicalize().ok()?;
    if !safe(&root)
        || !root.is_dir()
        || root.parent()?.parent().is_none()
        || root == Path::new("/private/tmp")
        || root == Path::new("/private/var")
        || home.starts_with(&root)
        || root == std::env::temp_dir().canonicalize().ok()?
        || ["/etc", "/private/etc", "/dev", "/proc", "/sys", "/System"]
            .iter()
            .any(|v| root.starts_with(v))
    {
        return None;
    }
    Some(root)
}

impl BotProject {
    pub(super) fn preview(&self) -> Option<ProjectSummary> {
        if !self.temporary {
            return None;
        }
        Some(ProjectSummary {
            project_id: self.id.clone(),
            stream_version: self.version,
            display_name: self.root.file_name()?.to_str()?.to_owned(),
            path: self.root.to_str()?.to_owned(),
            additional_directories: vec![],
            target_id: None,
            updated_at: None,
            task_count: 0,
        })
    }
}

pub(super) fn add(projects: &mut Vec<BotProject>, raw: &str, alias: Option<&str>) -> bool {
    let Some(root) = resolve(raw) else {
        return false;
    };
    let Some(name) = root.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let entry = if let Some(i) = projects.iter().position(|p| {
        !p.remote && (p.root == root || p.root.canonicalize().ok().as_ref() == Some(&root))
    }) {
        &mut projects[i]
    } else {
        let index = projects.iter().filter(|p| p.temporary).count() + 1;
        projects.push(BotProject {
            id: ProjectId::new(),
            version: 1,
            target: None,
            key: format!("d{index}"),
            names: [name.to_owned()].into(),
            root,
            temporary: true,
            supplied: None,
            remote: false,
            selected: false,
        });
        projects.last_mut().unwrap()
    };
    if let Some(label) = alias {
        entry.names.insert(label.to_owned());
    } else {
        entry.supplied = Some(raw.to_owned());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_literal_paths() {
        assert_eq!(
            literals("后端代码在~/Workspace/gjjk/core/go-server，请核对。"),
            ["~/Workspace/gjjk/core/go-server"]
        );
        assert_eq!(
            literals("读“/tmp/test folder” 和 '/tmp/中文 项目'"),
            ["/tmp/test folder", "/tmp/中文 项目"]
        );
        assert!(literals("https://example.com/tmp/repo UI/UX ../dir ~/").is_empty());
        assert_eq!(literals("查看 /tmp/path/.."), ["/tmp/path/.."]);
        for raw in [
            "/",
            "~/",
            "~//etc",
            "../",
            "/tmp/..",
            "~/.ssh",
            "~/.aws",
            "~/.config",
            "/etc",
        ] {
            assert!(resolve(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn same_directory_reuses_project_without_exporting_resolved_path() {
        let dir = tempfile::tempdir().unwrap();
        let raw = dir.path().to_str().unwrap();
        let mut entries = vec![];
        assert!(add(&mut entries, raw, Some("后端")));
        assert!(!serde_json::to_string(&entries).unwrap().contains(raw));
        entries[0].temporary = false;
        assert!(add(&mut entries, raw, None));
        assert_eq!(entries.len(), 1);
        assert!(entries[0].preview().is_none());
    }
}
