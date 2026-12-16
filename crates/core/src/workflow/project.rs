//! Build a per-turn project directory for the Bot. The model selects a key.
//! The separate legacy lookup API still distinguishes exact matches from suggestions.

use std::collections::{BTreeMap, BTreeSet};

use agent_domain::ProjectId;
use agent_protocol::ProjectSummary;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectResolution {
    /// Exactly one project matched.
    Unique(ProjectId),
    /// Several projects matched exactly (e.g. the same name on different hosts).
    Ambiguous(Vec<ProjectId>),
    /// No exact match, but these projects are close. Never selected automatically.
    Suggestions(Vec<ProjectId>),
    /// Nothing matched.
    Missing,
}

/// Only registered, local roots are inspected. Each read is bounded and
/// optional. A prompt can supply a name, never a file to open.
fn local_names(root: &std::path::Path) -> BTreeSet<String> {
    use std::io::Read;
    let read = |file: &str, limit: u64| -> Option<Vec<u8>> {
        let path = root.join(file);
        if !path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(limit)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    };
    let mut names = BTreeSet::new();
    let mut add = |name: &str| {
        let value = name.trim();
        if !value.is_empty()
            && value.len() <= 128
            && !value.contains(is_separator)
            && !value.chars().any(char::is_control)
        {
            names.insert(value.to_owned());
        }
    };
    for (file, fields) in [
        (
            "package.json",
            &["/build/productName", "/productName", "/name"][..],
        ),
        ("src-tauri/tauri.conf.json", &["/productName"][..]),
        ("app.json", &["/expo/name", "/displayName"][..]),
    ] {
        if file.contains('/')
            && !root
                .join("src-tauri")
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir())
        {
            continue;
        }
        if let Some(value) = read(file, 262_144)
            .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        {
            for field in fields {
                if let Some(name) = value.pointer(field).and_then(serde_json::Value::as_str) {
                    add(name);
                }
            }
        }
    }
    if let Some(bytes) = read("README.md", 4096) {
        let header = String::from_utf8_lossy(&bytes);
        if let Some(title) = header
            .trim_start_matches('\u{feff}')
            .trim_start()
            .lines()
            .next()
            .and_then(|s| s.strip_prefix("# "))
        {
            add(title);
        }
    }
    names
}

/// A reference is valid only in the directory used to produce this reply.
/// Internal IDs and resolved paths stay local. Only a path typed this turn is echoed.
#[derive(serde::Serialize)]
pub(super) struct BotProject {
    #[serde(skip)]
    pub id: ProjectId,
    #[serde(skip)]
    pub version: u64,
    #[serde(skip)]
    pub target: Option<agent_domain::TargetId>,
    #[serde(skip)]
    pub root: std::path::PathBuf,
    #[serde(skip)]
    pub temporary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplied: Option<String>,
    pub key: String,
    pub names: BTreeSet<String>,
    pub remote: bool,
    pub selected: bool,
}

fn product_names(project: &ProjectSummary) -> BTreeSet<String> {
    let root = std::path::Path::new(&project.path);
    if project.target_id.is_none()
        && root.is_absolute()
        && root.symlink_metadata().is_ok_and(|m| m.is_dir())
    {
        return local_names(root);
    }
    BTreeSet::new()
}

impl crate::Core {
    pub(super) async fn bot_projects(
        &self,
        scope: Option<&ProjectId>,
        owner: Option<&str>,
    ) -> Result<Vec<BotProject>, crate::CoreError> {
        let mut projects = self.repository.bootstrap().await?.projects;
        projects.retain(|p| p.display_name != agent_domain::SCRATCH_PROJECT_NAME);
        projects.sort_by(|a, b| a.project_id.cmp(&b.project_id));
        let mut aliases = self.repository.workflow_aliases(owner).await?;
        let mut directory = tokio::task::spawn_blocking(move || {
            projects
                .into_iter()
                .enumerate()
                .map(|(index, p)| {
                    let mut names = product_names(&p);
                    names.extend(aliases.remove(&p.project_id).unwrap_or_default());
                    if let Some(name) = basename(&p.path) {
                        names.insert(name.to_owned());
                    }
                    names.insert(p.display_name);
                    BotProject {
                        root: p.path.into(),
                        temporary: false,
                        supplied: None,
                        id: p.project_id,
                        version: p.stream_version,
                        key: format!("p{}", index + 1),
                        names,
                        remote: p.target_id.is_some(),
                        target: p.target_id,
                        selected: false,
                    }
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|_| super::invalid("project directory unavailable"))?;
        for entry in &mut directory {
            entry.selected = Some(&entry.id) == scope;
            entry.names.retain(|name| {
                !name.trim().is_empty()
                    && !name.contains(is_separator)
                    && !name.chars().any(char::is_control)
                    && self.redactor.redact(name).finding_count() == 0
            });
        }
        directory.retain(|p| !p.names.is_empty() || p.selected);
        Ok(directory)
    }
}

pub(super) fn resolve_local_product(
    mention: &str,
    projects: &[ProjectSummary],
    aliases: &mut BTreeMap<ProjectId, Vec<String>>,
) -> ProjectResolution {
    let primary = resolve_project(mention, projects, aliases);
    if matches!(
        primary,
        ProjectResolution::Unique(_) | ProjectResolution::Ambiguous(_)
    ) || mention.contains(is_separator)
        || mention.trim().is_empty()
    {
        return primary;
    }
    for project in projects {
        aliases
            .entry(project.project_id.clone())
            .or_default()
            .extend(product_names(project));
    }
    resolve_project(mention, projects, aliases)
}

/// Resolves a single extracted project mention.
///
/// Matching order: explicit project ID, then a path (when the mention contains
/// a separator), then display name, path last segment, and aliases. Exact
/// matches take precedence; approximate matches are only offered as suggestions.
#[must_use]
pub fn resolve_project(
    mention: &str,
    projects: &[ProjectSummary],
    aliases: &BTreeMap<ProjectId, Vec<String>>,
) -> ProjectResolution {
    let raw = mention.trim();
    if raw.is_empty() {
        return ProjectResolution::Missing;
    }

    let by_id: BTreeSet<ProjectId> = projects
        .iter()
        .filter(|project| project.project_id.as_str() == raw)
        .map(|project| project.project_id.clone())
        .collect();
    if !by_id.is_empty() {
        return from_matches(by_id);
    }

    if raw.contains(is_separator) {
        let wanted = fold_path(raw);
        let by_path: BTreeSet<ProjectId> = projects
            .iter()
            .filter(|project| fold_path(&project.path) == wanted)
            .map(|project| project.project_id.clone())
            .collect();
        return from_matches(by_path);
    }

    let key = fold_name(raw);
    if key.is_empty() {
        return ProjectResolution::Missing;
    }
    let tolerance = tolerance(key.chars().count());

    let mut exact = BTreeSet::new();
    let mut near: BTreeMap<ProjectId, usize> = BTreeMap::new();
    for project in projects {
        let names = std::iter::once(project.display_name.as_str())
            .chain(basename(&project.path))
            .chain(
                aliases
                    .get(&project.project_id)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            );
        for name in names {
            let candidate = fold_name(name);
            if candidate.is_empty() {
                continue;
            }
            if candidate == key {
                exact.insert(project.project_id.clone());
                continue;
            }
            // Don't do quadratic work on a pasted prompt or long path.
            if tolerance == 0 || key.len() > 256 || candidate.len() > 256 {
                continue;
            }
            let distance = edit_distance(&key, &candidate);
            if distance <= tolerance {
                let best = near.entry(project.project_id.clone()).or_insert(distance);
                *best = (*best).min(distance);
            }
        }
    }

    if !exact.is_empty() {
        return from_matches(exact);
    }
    if near.is_empty() {
        return ProjectResolution::Missing;
    }
    let mut ranked: Vec<(usize, ProjectId)> = near
        .into_iter()
        .map(|(id, distance)| (distance, id))
        .collect();
    ranked.sort();
    ProjectResolution::Suggestions(ranked.into_iter().map(|(_, id)| id).collect())
}

fn from_matches(ids: BTreeSet<ProjectId>) -> ProjectResolution {
    let mut iter = ids.into_iter();
    match (iter.next(), iter.next()) {
        (None, _) => ProjectResolution::Missing,
        (Some(id), None) => ProjectResolution::Unique(id),
        (Some(first), Some(second)) => {
            let mut all = vec![first, second];
            all.extend(iter);
            ProjectResolution::Ambiguous(all)
        }
    }
}

fn is_separator(c: char) -> bool {
    matches!(c, '/' | '\\')
}

/// Maps full-width ASCII forms (U+FF01..=U+FF5E) to their ASCII equivalents.
fn fold_char(c: char) -> char {
    match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

/// Names ignore case, full-width vs. half-width, whitespace, `-`, and `_`.
fn fold_name(value: &str) -> String {
    value
        .chars()
        .map(fold_char)
        .flat_map(char::to_lowercase)
        .filter(|&c| !c.is_whitespace() && !matches!(c, '-' | '_'))
        .collect()
}

// Remote hosts may distinguish case and Unicode forms. Never normalize
// a full path into a different project's path.
fn fold_path(value: &str) -> &str {
    let trimmed = value.trim_end_matches(is_separator);
    if trimmed.is_empty() { value } else { trimmed }
}

fn basename(path: &str) -> Option<&str> {
    path.trim_end_matches(is_separator)
        .rsplit(is_separator)
        .next()
        .filter(|segment| !segment.is_empty())
}

/// Allowed edit distance for approximate matches, by folded name length.
/// Very short names get no approximate matching at all.
fn tolerance(len: usize) -> usize {
    match len {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut curr = Vec::with_capacity(b.len() + 1);
        curr.push(i + 1);
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            // A repeated syllable can be transcribed as the same wrong
            // character twice (拨拨虾 / 钵钵虾). Only discount substitutions
            // in the same position, and only when ranking suggestions.
            let cost = if i == j && i > 0 && ca == &a[i - 1] && cb == &b[j - 1] {
                0
            } else {
                cost
            };
            let value = (prev[j] + cost).min(prev[j + 1] + 1).min(curr[j] + 1);
            curr.push(value);
        }
        prev = curr;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use agent_domain::TargetId;

    use super::*;

    fn summary(
        project_id: &ProjectId,
        display_name: &str,
        path: &str,
        target_id: Option<&TargetId>,
    ) -> ProjectSummary {
        ProjectSummary {
            target_id: target_id.cloned(),
            updated_at: None,
            stream_version: 0,
            additional_directories: Vec::new(),
            project_id: project_id.clone(),
            display_name: display_name.to_owned(),
            path: path.to_owned(),
            task_count: 0,
        }
    }

    fn no_aliases() -> BTreeMap<ProjectId, Vec<String>> {
        BTreeMap::new()
    }

    /// `Ambiguous` lists IDs in sorted order, so expectations must be sorted too.
    fn sorted(mut ids: Vec<ProjectId>) -> Vec<ProjectId> {
        ids.sort();
        ids
    }

    #[test]
    fn local_product_names_match_without_guessing_a_host_or_overriding_an_alias() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_str().unwrap();
        std::fs::write(
            root.path().join("package.json"),
            r#"{"build":{"productName":"钵钵虾"}}"#,
        )
        .unwrap();
        std::fs::write(root.path().join("README.md"), "# Shop Desk\n").unwrap();
        let first = ProjectId::new();
        let second = ProjectId::new();
        let mut projects = vec![
            summary(&first, "client", path, None),
            summary(&second, "other", path, Some(&TargetId::new())),
        ];
        for name in ["钵钵虾", "shop desk"] {
            assert_eq!(
                resolve_local_product(name, &projects, &mut no_aliases()),
                ProjectResolution::Unique(first.clone())
            );
        }
        projects[1].target_id = None;
        assert!(matches!(
            resolve_local_product("钵钵虾", &projects, &mut no_aliases()),
            ProjectResolution::Ambiguous(_)
        ));
        let mut aliases = BTreeMap::from([(second.clone(), vec!["钵钵虾".into()])]);
        assert_eq!(
            resolve_local_product("钵钵虾", &projects, &mut aliases),
            ProjectResolution::Unique(second)
        );
        assert!(!matches!(
            resolve_local_product("拨拨虾", &projects, &mut no_aliases()),
            ProjectResolution::Unique(_)
        ));
    }

    #[test]
    fn chinese_display_name_resolves_uniquely() {
        let id = ProjectId::new();
        let projects = [summary(&id, "钵钵虾", "/work/bobo", None)];

        assert_eq!(
            resolve_project("钵钵虾", &projects, &no_aliases()),
            ProjectResolution::Unique(id)
        );
    }

    #[test]
    fn case_spaces_and_full_width_forms_fold() {
        let id = ProjectId::new();
        let projects = [summary(&id, "DogCodes", "/work/other", None)];

        for mention in ["dogcodes", "DOG CODES", "ＤｏｇＣｏｄｅｓ", " dog-codes "] {
            assert_eq!(
                resolve_project(mention, &projects, &no_aliases()),
                ProjectResolution::Unique(id.clone()),
                "mention {mention:?}"
            );
        }
    }

    #[test]
    fn explicit_project_id_resolves_uniquely() {
        let id = ProjectId::new();
        let other = ProjectId::new();
        let target = TargetId::new();
        let projects = [
            summary(&id, "alpha", "/work/alpha", Some(&target)),
            summary(&other, "beta", "/work/beta", None),
        ];

        assert_eq!(
            resolve_project(id.as_str(), &projects, &no_aliases()),
            ProjectResolution::Unique(id)
        );
    }

    #[test]
    fn same_name_on_different_hosts_stays_ambiguous() {
        let local = ProjectId::new();
        let remote = ProjectId::new();
        let host_a = TargetId::new();
        let host_b = TargetId::new();
        let projects = [
            summary(&local, "api", "/srv/api", Some(&host_a)),
            summary(&remote, "api", "/srv/api", Some(&host_b)),
        ];

        assert_eq!(
            resolve_project("api", &projects, &no_aliases()),
            ProjectResolution::Ambiguous(sorted(vec![local, remote]))
        );
    }

    #[test]
    fn alias_colliding_with_another_display_name_is_ambiguous() {
        let first = ProjectId::new();
        let second = ProjectId::new();
        let projects = [
            summary(&first, "小助手", "/work/first", None),
            summary(&second, "helper", "/work/second", None),
        ];
        let aliases = BTreeMap::from([(second.clone(), vec!["小助手".to_owned()])]);

        assert_eq!(
            resolve_project("小助手", &projects, &aliases),
            ProjectResolution::Ambiguous(sorted(vec![first, second]))
        );
    }

    #[test]
    fn alias_shared_by_two_projects_is_ambiguous() {
        let first = ProjectId::new();
        let second = ProjectId::new();
        let projects = [
            summary(&first, "one", "/work/one", None),
            summary(&second, "two", "/work/two", None),
        ];
        let aliases = BTreeMap::from([
            (first.clone(), vec!["shared".to_owned()]),
            (second.clone(), vec!["Shared".to_owned()]),
        ]);

        assert_eq!(
            resolve_project("SHARED", &projects, &aliases),
            ProjectResolution::Ambiguous(sorted(vec![first, second]))
        );
    }

    #[test]
    fn explicit_alias_resolves_uniquely() {
        let id = ProjectId::new();
        let projects = [summary(&id, "long-internal-name", "/work/x", None)];
        let aliases = BTreeMap::from([(id.clone(), vec!["短名".to_owned()])]);

        assert_eq!(
            resolve_project("短名", &projects, &aliases),
            ProjectResolution::Unique(id)
        );
    }

    #[test]
    fn homophone_typo_only_suggests() {
        let id = ProjectId::new();
        let projects = [summary(&id, "钵钵虾", "/work/bobo", None)];

        assert_eq!(
            resolve_project("拨拨虾", &projects, &no_aliases()),
            ProjectResolution::Suggestions(vec![id])
        );
    }

    #[test]
    fn exact_match_beats_near_matches() {
        let exact = ProjectId::new();
        let near = ProjectId::new();
        let projects = [
            summary(&exact, "abc", "/work/abc", None),
            summary(&near, "abd", "/work/abd", None),
        ];

        assert_eq!(
            resolve_project("abc", &projects, &no_aliases()),
            ProjectResolution::Unique(exact)
        );
    }

    #[test]
    fn empty_input_is_missing() {
        let id = ProjectId::new();
        let projects = [summary(&id, "dogcodes", "/work/dogcodes", None)];

        assert_eq!(
            resolve_project("", &projects, &no_aliases()),
            ProjectResolution::Missing
        );
        assert_eq!(
            resolve_project("  \u{3000} ", &projects, &no_aliases()),
            ProjectResolution::Missing
        );
    }

    #[test]
    fn directory_last_segment_resolves_uniquely() {
        let id = ProjectId::new();
        let projects = [summary(&id, "Desktop App", "/Users/me/src/dogcodes/", None)];

        assert_eq!(
            resolve_project("dogcodes", &projects, &no_aliases()),
            ProjectResolution::Unique(id)
        );
    }

    #[test]
    fn arbitrary_paths_never_create_or_select_projects() {
        let id = ProjectId::new();
        let projects = [summary(&id, "dogcodes", "/Users/me/src/dogcodes", None)];
        assert_eq!(
            resolve_project("/Users/me/src/DogCodes", &projects, &no_aliases()),
            ProjectResolution::Missing
        );

        assert_eq!(
            resolve_project("/tmp/elsewhere/dogcodes", &projects, &no_aliases()),
            ProjectResolution::Missing
        );
        assert_eq!(
            resolve_project("/Users/me/src/dogcodes/", &projects, &no_aliases()),
            ProjectResolution::Unique(id)
        );
    }

    #[test]
    fn aliases_for_unknown_projects_are_ignored() {
        let known = ProjectId::new();
        let ghost = ProjectId::new();
        let projects = [summary(&known, "real", "/work/real", None)];
        let aliases = BTreeMap::from([(ghost, vec!["ghost".to_owned()])]);

        assert_eq!(
            resolve_project("ghost", &projects, &aliases),
            ProjectResolution::Missing
        );
    }
}
