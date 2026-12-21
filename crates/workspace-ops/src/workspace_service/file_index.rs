//! Host-local filename index shared by the tree and composer. Never cache file
//! contents or accept roots from a search request. Cold directories are populated
//! lazily, so an ordinary @ lookup never walks dependencies or hidden trees.
use super::{is_noise_name, list_directory};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

const MAX_ROWS: usize = 200_000;
const MAX_ROOTS: usize = 6;
const RECHECK: Duration = Duration::from_secs(3);
pub(super) struct Row {
    pub path: String,
    pub lower: String,
    pub directory: bool,
    pub noise: bool,
}
struct Page {
    entries: Arc<[Row]>,
    checked: Instant,
    modified: Option<SystemTime>,
}
#[derive(Default)]
struct Index {
    pages: HashMap<String, Page>,
    size: usize,
}
type Root = Arc<Mutex<Index>>;
fn index(base: &Path) -> Root {
    static CACHE: LazyLock<Mutex<VecDeque<(PathBuf, Root)>>> = LazyLock::new(Default::default);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let item = cache
        .iter()
        .position(|(key, _)| key == base)
        .and_then(|pos| cache.remove(pos))
        .unwrap_or_else(|| (base.to_owned(), Root::default()));
    let root = item.1.clone();
    cache.push_front(item);
    cache.truncate(MAX_ROOTS);
    root
}
impl Index {
    fn directory(&mut self, base: &Path, path: &str) -> Option<Arc<[Row]>> {
        let checked = Instant::now();
        if let Some(page) = self.pages.get(path)
            && !path.is_empty()
            && page.checked.elapsed() < RECHECK
        {
            return Some(page.entries.clone());
        }
        let dir = super::resolve(base, path).ok()?;
        let modified = dir.metadata().ok()?.modified().ok();
        if let Some(page) = self.pages.get_mut(path)
            && modified.is_some()
            && modified == page.modified
        {
            page.checked = checked;
            return Some(page.entries.clone());
        }
        let entries: Arc<[Row]> = list_directory(base, path)
            .ok()?
            .into_iter()
            .map(|e| Row {
                noise: is_noise_name(&e.name),
                lower: e.path.to_lowercase(),
                path: e.path,
                directory: e.directory,
            })
            .collect();
        if self.size + entries.len() + 1 > MAX_ROWS {
            self.pages.clear();
            self.size = 0;
        }
        self.size += entries.len() + 1;
        if let Some(old) = self.pages.insert(
            path.into(),
            Page {
                entries: entries.clone(),
                checked,
                modified,
            },
        ) {
            self.size -= old.entries.len() + 1;
        }
        Some(entries)
    }
}

pub(super) fn search(
    roots: &[PathBuf],
    recursive: bool,
    include: impl Fn(&Row) -> bool,
    mut visit: impl FnMut(usize, &Row) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    let cache: Vec<_> = roots.iter().map(|p| index(p)).collect();
    let mut pending: VecDeque<_> = (0..roots.len()).map(|i| (i, String::new())).collect();
    let mut visited = 0;
    let mut partial = false;
    while let Some((root, path)) = pending.pop_front() {
        let page = cache[root]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .directory(&roots[root], &path);
        let Some(entries) = page else {
            partial = true;
            continue;
        };
        for row in entries.iter() {
            visited += 1;
            if visited > MAX_ROWS || Instant::now() >= deadline {
                return true;
            }
            if !include(row) {
                continue;
            }
            if recursive && row.directory {
                pending.push_back((root, row.path.clone()));
            }
            if !visit(root, row) {
                return true;
            }
        }
    }
    partial
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_and_mentions_share_pages_and_revalidate_directory_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/one.rs"), "").unwrap();
        let roots = vec![root.to_owned()];
        let cache = index(root);
        assert_eq!(
            super::super::find_files(&roots, "one", true)
                .unwrap()
                .files
                .len(),
            1
        );
        let first = cache.lock().unwrap().pages["src"].entries.clone();
        assert!(!search(&roots, true, |_| true, |_, _| true));
        assert!(Arc::ptr_eq(
            &first,
            &cache.lock().unwrap().pages["src"].entries
        ));
        std::fs::rename(root.join("src/one.rs"), root.join("src/two.rs")).unwrap();
        {
            let mut guard = cache.lock().unwrap();
            let page = guard.pages.get_mut("src").unwrap();
            page.checked -= RECHECK;
            page.modified = None;
        }
        assert_eq!(
            super::super::find_files(&roots, "two", true)
                .unwrap()
                .files
                .len(),
            1
        );
        assert!(
            super::super::find_files(&roots, "one", true)
                .unwrap()
                .files
                .is_empty()
        );
    }
}
