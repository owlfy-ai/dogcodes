//! Select a fixed runtime from the approved repository, never from model-supplied commands.
use agent_protocol::workflow::{Criterion, Requirement, UiRuntime};
use serde_json::Value;
use std::path::Path;

pub(super) fn detect(root: &Path, criteria: &[Criterion]) -> Option<UiRuntime> {
    if !criteria
        .iter()
        .any(|c| matches!(c.kind, Requirement::Ui | Requirement::Explore))
    {
        return None;
    }
    if let Some(platform) = crate::phone_use::acceptance::platform(root) {
        return Some(match platform {
            crate::phone_use::Platform::Android => UiRuntime::Android,
            crate::phone_use::Platform::Ios => UiRuntime::Ios,
        });
    }
    let manifest = std::fs::read(root.join("package.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .unwrap_or_default();
    let uses = |dep: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|key| manifest[*key][dep].is_string())
    };
    let script = |name: &str| {
        manifest["scripts"][name]
            .as_str()
            .unwrap_or_default()
            .trim()
    };
    // A desktop shell dependency alone doesn't require taking over the desktop.
    // Prefer a standalone renderer. Never retry a failed preview in a native window.
    let has_build = !script("build").is_empty();
    let vite = uses("vite") || uses("electron-vite");
    Some(if uses("next") {
        UiRuntime::Next
    } else if script("start").starts_with("node ") && !(uses("electron") && vite) {
        UiRuntime::NodeStart
    } else if vite && !has_build {
        UiRuntime::Vite
    } else if uses("electron") && !has_build && crate::browser_use::acceptance::site(root).is_none()
    {
        UiRuntime::Electron
    } else {
        UiRuntime::Static
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detect_only_for_ui_and_prefer_browser_over_desktop() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let ui = [Criterion {
            label: "Open preferences".into(),
            kind: Requirement::Ui,
        }];
        assert_eq!(detect(root, &[]), None);
        assert_eq!(detect(root, &ui), Some(UiRuntime::Static));
        for (json, want) in [
            (
                r#"{"scripts":{"start":"node index.js"}}"#,
                UiRuntime::NodeStart,
            ),
            (r#"{"devDependencies":{"vite":"1"}}"#, UiRuntime::Vite),
            (
                r#"{"scripts":{"start":"node server.js"},"devDependencies":{"vite":"1"}}"#,
                UiRuntime::NodeStart,
            ),
            (r#"{"dependencies":{"next":"1"}}"#, UiRuntime::Next),
            (
                r#"{"devDependencies":{"vite":"1","electron":"1"}}"#,
                UiRuntime::Vite,
            ),
            (
                r#"{"devDependencies":{"electron":"1","electron-vite":"1"},"scripts":{"build":"electron-vite build"}}"#,
                UiRuntime::Static,
            ),
            (
                r#"{"devDependencies":{"@tauri-apps/cli":"2","vite":"1"}}"#,
                UiRuntime::Vite,
            ),
            (
                r#"{"devDependencies":{"electron":"1"}}"#,
                UiRuntime::Electron,
            ),
        ] {
            std::fs::write(root.join("package.json"), json).unwrap();
            assert_eq!(detect(root, &ui), Some(want));
        }
        std::fs::create_dir_all(root.join("out/renderer")).unwrap();
        std::fs::write(root.join("out/renderer/index.html"), "").unwrap();
        assert_eq!(detect(root, &ui), Some(UiRuntime::Static));
        std::fs::write(root.join("pubspec.yaml"), "name: app").unwrap();
        std::fs::create_dir_all(root.join("ios/Runner.xcodeproj")).unwrap();
        std::fs::write(root.join("ios/Runner.xcodeproj/project.pbxproj"), "").unwrap();
        assert_eq!(detect(root, &ui), Some(UiRuntime::Ios));
        std::fs::create_dir_all(root.join("android/app/src/main")).unwrap();
        std::fs::write(root.join("android/app/src/main/AndroidManifest.xml"), "").unwrap();
        assert_eq!(detect(root, &ui), Some(UiRuntime::Android));
    }
}
