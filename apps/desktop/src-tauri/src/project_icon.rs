//! Finds a picture that stands for a local project: the app icon of a desktop
//! or mobile app, a browser extension's icon, a website's favicon or a logo.
//! The sidebar shows it in place of the generic folder.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use agent_domain::ProjectId;
use base64::Engine;

use crate::DesktopState;

/// Larger files are skipped: they are rarely icons and would bloat the page.
const MAX_ICON_BYTES: u64 = 1024 * 1024;
/// Subfolders looked at when the project folder itself has no icon (monorepos).
const MAX_NESTED_DIRECTORIES: usize = 48;
const IMAGE_EXTENSIONS: &[&str] = &["png", "svg", "webp", "jpg", "jpeg", "gif", "ico", "bmp"];
/// Template placeholders that say nothing about the project.
const PLACEHOLDER_NAMES: &[&str] = &["vite.svg", "tauri.svg", "next.svg", "vercel.svg"];
const SKIPPED_DIRECTORIES: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "vendor",
    "Pods",
    "DerivedData",
    "coverage",
    "tmp",
    "temp",
];

/// Declared desktop and mobile app icons, most specific first.
const APP_ICON_PATHS: &[&str] = &[
    // Tauri
    "src-tauri/icons/128x128@2x.png",
    "src-tauri/icons/icon.png",
    "src-tauri/icons/128x128.png",
    // Android (also React Native, Flutter, Capacitor)
    "app/src/main/ic_launcher-playstore.png",
    "android/app/src/main/ic_launcher-playstore.png",
    "app/src/main/res/mipmap-xxxhdpi/ic_launcher.png",
    "app/src/main/res/mipmap-xxxhdpi/ic_launcher.webp",
    "app/src/main/res/mipmap-xxxhdpi/ic_launcher_round.png",
    "app/src/main/res/mipmap-xxhdpi/ic_launcher.png",
    "android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.png",
    "android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.webp",
    "android/app/src/main/res/mipmap-xxxhdpi/ic_launcher_round.png",
    "android/app/src/main/res/mipmap-xxhdpi/ic_launcher.png",
    // Electron and other packaged desktop apps
    "build/icon.png",
    "build/icons/512x512.png",
    "build/icons/256x256.png",
    "build/icons/icon.png",
    "build/icons/icon.ico",
    "build/icon.ico",
    "buildResources/icon.png",
    "resources/icon.png",
    "assets/icon.png",
    "assets/images/icon.png",
    "assets/icon/icon.png",
    "icon.png",
    "icon.svg",
    // Browser extensions built with WXT or Plasmo
    "public/icon/128.png",
    "public/icons/icon128.png",
    "assets/icon128.png",
    "icons/icon128.png",
    "images/icon128.png",
];

/// Website icons, used when the project is no packaged app.
const WEB_ICON_PATHS: &[&str] = &[
    "public/favicon.svg",
    "public/icon.svg",
    "public/apple-touch-icon.png",
    "public/icon.png",
    "public/logo.svg",
    "public/logo512.png",
    "public/logo192.png",
    "public/favicon.png",
    "public/favicon.ico",
    "app/icon.svg",
    "app/icon.png",
    "app/apple-icon.png",
    "app/favicon.ico",
    "src/app/icon.svg",
    "src/app/icon.png",
    "src/app/apple-icon.png",
    "src/app/favicon.ico",
    "static/favicon.svg",
    "static/favicon.png",
    "static/favicon.ico",
    "src/favicon.svg",
    "src/favicon.ico",
    "web/icons/Icon-512.png",
    "web/favicon.png",
    "favicon.svg",
    "favicon.png",
    "favicon.ico",
];

/// Logos kept in the usual places, including mini program and uni-app projects.
const LOGO_PATHS: &[&str] = &[
    "logo.svg",
    "logo.png",
    "static/logo.svg",
    "static/logo.png",
    "src/static/logo.png",
    "images/logo.png",
    "image/logo.png",
    "assets/logo.svg",
    "assets/logo.png",
    "assets/images/logo.png",
    "src/assets/logo.svg",
    "src/assets/logo.png",
    "src/assets/icon.png",
    "src/images/logo.png",
    "docs/logo.svg",
    "docs/logo.png",
    ".github/logo.svg",
    ".github/logo.png",
];

#[tauri::command]
pub(crate) async fn core_project_icons(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    project_ids: Vec<ProjectId>,
) -> Result<HashMap<ProjectId, Option<String>>, String> {
    crate::require_main_artifact_window(window.label())?;
    let roots: Vec<(ProjectId, PathBuf)> = state
        .core
        .bootstrap()
        .await?
        .projects
        .into_iter()
        // Folders on another machine are not read from here.
        .filter(|project| project.target_id.is_none() && project_ids.contains(&project.project_id))
        .map(|project| (project.project_id, PathBuf::from(project.path)))
        .collect();
    let mut icons: HashMap<ProjectId, Option<String>> =
        project_ids.into_iter().map(|id| (id, None)).collect();
    let found = tokio::task::spawn_blocking(move || {
        roots
            .into_iter()
            .map(|(id, root)| {
                (
                    id,
                    detect_project_icon(&root).and_then(|path| data_url(&path)),
                )
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|_| "project icon worker failed")?;
    icons.extend(found);
    Ok(icons)
}

/// The picture that best stands for the project at `root`, if there is one.
pub(crate) fn detect_project_icon(root: &Path) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    icon_in(root).or_else(|| nested_directories(root).iter().find_map(|dir| icon_in(dir)))
}

fn icon_in(dir: &Path) -> Option<PathBuf> {
    declared_icon(dir)
        .or_else(|| godot_icon(dir))
        .or_else(|| godot_icon(&dir.join("project")))
        .or_else(|| first_existing(dir, APP_ICON_PATHS))
        .or_else(|| apple_app_icon(dir))
        .or_else(|| html_icon(dir))
        .or_else(|| first_existing(dir, WEB_ICON_PATHS))
        .or_else(|| first_existing(dir, LOGO_PATHS))
}

/// Icons named in a manifest: browser extensions, Expo, VS Code extensions
/// and Electron builder settings.
fn declared_icon(dir: &Path) -> Option<PathBuf> {
    for manifest in ["manifest.json", "public/manifest.json", "src/manifest.json"] {
        let path = dir.join(manifest);
        let Some(json) = read_json(&path) else {
            continue;
        };
        let base = path.parent().unwrap_or(dir);
        let sets = [
            json.get("icons"),
            json.pointer("/action/default_icon"),
            json.pointer("/browser_action/default_icon"),
        ];
        for set in sets.into_iter().flatten() {
            if let Some(found) = largest_sized_icon(base, set) {
                return Some(found);
            }
        }
    }
    if let Some(json) = read_json(&dir.join("app.json")) {
        let icon = json.pointer("/expo/icon").or_else(|| json.get("icon"));
        if let Some(found) = icon
            .and_then(|value| value.as_str())
            .and_then(|value| image_at(dir, value))
        {
            return Some(found);
        }
    }
    if let Some(json) = read_json(&dir.join("package.json")) {
        for key in [
            "/icon",
            "/build/icon",
            "/build/mac/icon",
            "/build/linux/icon",
            "/build/win/icon",
        ] {
            let Some(value) = json.pointer(key).and_then(|value| value.as_str()) else {
                continue;
            };
            // Webviews cannot render ICNS. Electron projects often ship the source PNG beside it.
            if let Some(stem) = value.strip_suffix(".icns") {
                if let Some(icon) = image_at(dir, &format!("{stem}.png")) {
                    return Some(icon);
                }
            } else if let Some(icon) = image_at(dir, value) {
                return Some(icon);
            } else if key == "/build/linux/icon" {
                for name in ["512x512.png", "256x256.png", "icon.png", "128x128.png"] {
                    if let Some(icon) = image_at(dir, &format!("{value}/{name}")) {
                        return Some(icon);
                    }
                }
            }
        }
    }
    None
}

// Read only the application icon, never arbitrary game assets or editor icons.
fn godot_icon(dir: &Path) -> Option<PathBuf> {
    let config = fs::read_to_string(dir.join("project.godot")).ok()?;
    let mut application = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            application = line == "[application]";
        } else if application {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim() == "config/icon" {
                let path = value.trim().trim_matches('"').strip_prefix("res://")?;
                return image_at(dir, path);
            }
        }
    }
    None
}

/// `{"16": "icon16.png", "128": "icon128.png"}` or a single path.
fn largest_sized_icon(base: &Path, set: &serde_json::Value) -> Option<PathBuf> {
    if let Some(path) = set.as_str() {
        return image_at(base, path);
    }
    let mut sized: Vec<(u32, &str)> = set
        .as_object()?
        .iter()
        .filter_map(|(size, path)| Some((size.parse().unwrap_or(0), path.as_str()?)))
        .collect();
    sized.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    sized.into_iter().find_map(|(_, path)| image_at(base, path))
}

/// The largest picture in an Xcode `AppIcon` set: iOS, macOS, Flutter, React Native.
fn apple_app_icon(dir: &Path) -> Option<PathBuf> {
    let mut parents = vec![dir.to_path_buf()];
    for platform in ["ios", "macos", "iosApp"] {
        let path = dir.join(platform);
        if path.is_dir() {
            parents.push(path);
        }
    }
    let mut groups = Vec::new();
    for parent in parents {
        groups.push(parent.clone());
        groups.extend(child_directories(&parent));
    }
    groups.iter().find_map(|group| {
        ["Assets.xcassets", "Images.xcassets"]
            .iter()
            .find_map(|catalog| {
                let set = group.join(catalog).join("AppIcon.appiconset");
                let entries = fs::read_dir(set).ok()?;
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| is_usable_image(path))
                    .max_by_key(|path| fs::metadata(path).map_or(0, |meta| meta.len()))
            })
    })
}

/// The `<link rel="icon">` of the site's entry page.
fn html_icon(dir: &Path) -> Option<PathBuf> {
    ["index.html", "public/index.html", "src/index.html"]
        .iter()
        .find_map(|page| {
            let path = dir.join(page);
            let html = fs::read_to_string(&path).ok()?;
            let base = path.parent().unwrap_or(dir);
            link_icon_hrefs(&html).into_iter().find_map(|href| {
                let href = href.replace("%PUBLIC_URL%", "");
                let href = href.split(['?', '#']).next().unwrap_or_default();
                if href.is_empty()
                    || href.contains("://")
                    || href.starts_with("data:")
                    || href.starts_with("//")
                {
                    return None;
                }
                match href.strip_prefix('/') {
                    Some(rooted) => ["public", "static", "."]
                        .iter()
                        .find_map(|folder| image_at(&dir.join(folder), rooted)),
                    None => image_at(base, href).or_else(|| image_at(&dir.join("public"), href)),
                }
            })
        })
}

fn link_icon_hrefs(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut hrefs = Vec::new();
    let mut rest = 0;
    while let Some(start) = lower[rest..].find("<link") {
        let start = rest + start;
        let end = lower[start..]
            .find('>')
            .map_or(lower.len(), |end| start + end);
        let tag = &lower[start..end];
        rest = end;
        let Some(rel) = attribute(tag, "rel") else {
            continue;
        };
        if !rel
            .split_whitespace()
            .any(|word| word == "icon" || word == "apple-touch-icon")
        {
            continue;
        }
        // Read the value from the original text: paths are case sensitive.
        if let Some(href) = attribute(&html[start..end], "href") {
            hrefs.push(href.to_string());
        }
    }
    // A touch icon is usually the largest picture on offer.
    hrefs.sort_by_key(|href| !href.to_ascii_lowercase().contains("apple-touch"));
    hrefs
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let before = lower[..at].chars().next_back();
        if !matches!(before, Some(c) if c.is_ascii_whitespace()) {
            continue;
        }
        let after = lower[from..].trim_start();
        let Some(value) = after.strip_prefix('=') else {
            continue;
        };
        let value_start = tag.len() - value.trim_start().len();
        let value = &tag[value_start..];
        let quote = value.chars().next()?;
        return if quote == '"' || quote == '\'' {
            value[1..].split(quote).next()
        } else {
            value.split(|c: char| c.is_ascii_whitespace()).next()
        };
    }
    None
}

fn nested_directories(root: &Path) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    for group in ["apps", "packages", "clients", "projects", "engine"] {
        directories.extend(child_directories(&root.join(group)));
    }
    directories.extend(child_directories(root));
    directories.truncate(MAX_NESTED_DIRECTORIES);
    directories
}

fn child_directories(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut children: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIPPED_DIRECTORIES.contains(&name.as_ref())
        })
        .map(|entry| entry.path())
        .collect();
    children.sort();
    children
}

fn first_existing(dir: &Path, candidates: &[&str]) -> Option<PathBuf> {
    candidates
        .iter()
        .map(|relative| dir.join(relative))
        .find(|path| is_usable_image(path))
}

fn image_at(base: &Path, relative: &str) -> Option<PathBuf> {
    // Manifests write "/icons/a.png" for a path from the project folder.
    let relative = relative.trim_start_matches("./").trim_start_matches('/');
    if relative.is_empty()
        || Path::new(relative).is_absolute()
        || relative.split(['/', '\\']).any(|part| part == "..")
    {
        return None;
    }
    let path = base.join(relative);
    is_usable_image(&path).then_some(path)
}

fn is_usable_image(path: &Path) -> bool {
    if image_extension(path).is_none() {
        return false;
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if PLACEHOLDER_NAMES.contains(&name.as_str()) {
        return false;
    }
    fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.len() > 0 && meta.len() <= MAX_ICON_BYTES)
}

fn image_extension(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
    IMAGE_EXTENSIONS
        .contains(&extension.as_str())
        .then_some(extension)
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn data_url(path: &Path) -> Option<String> {
    let mime = match image_extension(path)?.as_str() {
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        _ => return None,
    };
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_ICON_BYTES {
        return None;
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, relative: &str, contents: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn electron_uses_source_png_or_other_platform_icons() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        write(
            dir,
            "package.json",
            r#"{"build":{"mac":{"icon":"branding/app.icns"},"linux":{"icon":"branding"},"win":{"icon":"branding/windows.ico"}}}"#,
        );
        let win = write(dir, "branding/windows.ico", "ico");
        assert_eq!(detect_project_icon(dir), Some(win));
        let linux = write(dir, "branding/256x256.png", "png");
        assert_eq!(detect_project_icon(dir), Some(linux));
        let png = write(dir, "branding/app.png", "png");
        assert_eq!(detect_project_icon(dir), Some(png));
    }

    #[test]
    fn godot_uses_only_the_application_resource() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("engine/demo/project");
        let icon = write(&dir, "art/badge.svg", "<svg/>");
        write(
            &dir,
            "project.godot",
            "[editor]\nconfig/icon=\"res://art/badge.svg\"",
        );
        assert_eq!(detect_project_icon(root.path()), None);
        write(
            &dir,
            "project.godot",
            "[application]\nconfig/icon = \"res://art/badge.svg\"",
        );
        assert_eq!(detect_project_icon(root.path()), Some(icon));
    }

    #[test]
    fn finds_nothing_in_a_plain_folder() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "src/main.rs", "fn main() {}");
        assert_eq!(detect_project_icon(root.path()), None);
    }

    #[test]
    fn prefers_the_app_icon_over_the_favicon() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "public/favicon.ico", "ico");
        let icon = write(root.path(), "src-tauri/icons/128x128@2x.png", "png");
        assert_eq!(detect_project_icon(root.path()), Some(icon));
    }

    #[test]
    fn reads_the_largest_browser_extension_icon() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "manifest.json",
            r#"{"manifest_version":3,"icons":{"16":"img/16.png","128":"/img/128.png"}}"#,
        );
        write(root.path(), "img/16.png", "small");
        let large = write(root.path(), "img/128.png", "large");
        assert_eq!(detect_project_icon(root.path()), Some(large));
    }

    #[test]
    fn follows_the_entry_page_link_and_skips_template_placeholders() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "index.html",
            r#"<head><link rel="icon" type="image/svg+xml" href="/vite.svg" /></head>"#,
        );
        write(root.path(), "public/vite.svg", "<svg/>");
        assert_eq!(detect_project_icon(root.path()), None);
        write(
            root.path(),
            "index.html",
            r#"<head><LINK REL="shortcut icon" HREF="/Brand.png?v=2"></head>"#,
        );
        let brand = write(root.path(), "public/Brand.png", "png");
        assert_eq!(detect_project_icon(root.path()), Some(brand));
    }

    #[test]
    fn finds_an_xcode_app_icon_set() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "ios/Demo/Images.xcassets/AppIcon.appiconset/Contents.json",
            "{}",
        );
        write(
            root.path(),
            "ios/Demo/Images.xcassets/AppIcon.appiconset/small.png",
            "s",
        );
        let large = write(
            root.path(),
            "ios/Demo/Images.xcassets/AppIcon.appiconset/large.png",
            "larger",
        );
        assert_eq!(detect_project_icon(root.path()), Some(large));
    }

    #[test]
    #[ignore = "reads PROJECT_ICON_ROOTS from the environment"]
    fn prints_icons_for_real_projects() {
        for root in std::env::var("PROJECT_ICON_ROOTS")
            .unwrap_or_default()
            .split(':')
        {
            println!("{root} -> {:?}", detect_project_icon(Path::new(root)));
        }
    }

    #[test]
    fn looks_inside_monorepo_apps() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "node_modules/pkg/icon.png", "png");
        let icon = write(root.path(), "apps/desktop/src-tauri/icons/icon.png", "png");
        assert_eq!(detect_project_icon(root.path()), Some(icon));
    }

    #[test]
    fn ignores_paths_that_leave_the_project() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "app.json",
            r#"{"expo":{"icon":"../outside.png"}}"#,
        );
        assert_eq!(detect_project_icon(root.path()), None);
    }

    #[test]
    fn encodes_svg_as_a_data_url() {
        let root = tempfile::tempdir().unwrap();
        let icon = write(root.path(), "logo.svg", "<svg/>");
        assert_eq!(
            data_url(&icon).as_deref(),
            Some("data:image/svg+xml;base64,PHN2Zy8+")
        );
    }
}
