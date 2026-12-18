//! Agent runtimes bundled with or downloaded by macOS desktop apps.
use super::{DiscoveryContext, Platform, home_directory, windows::claude_code_payloads};
use std::path::{Path, PathBuf};

/// Candidates are agent runtimes; Electron apps require their bundled script in Node mode.
/// The caller must still run the provider's version and readiness probes.
#[must_use]
pub fn macos_desktop_executables(provider: &str, context: &DiscoveryContext) -> Vec<PathBuf> {
    if context.platform != Platform::Macos {
        return vec![];
    }
    let Some(home) = context.home_dir.as_deref() else {
        return vec![];
    };
    if provider == "claude-code" {
        return claude_code_payloads(
            &[home.join("Library/Application Support/Claude/claude-code")],
            "claude.app/Contents/MacOS/claude",
        );
    }
    let relative: &[&str] = match provider {
        "codex" => &[
            "ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
            "ChatGPT.app/Contents/Resources/codex",
            "Codex.app/Contents/Resources/codex-cli/bin/codex",
            "Codex.app/Contents/Resources/codex",
        ],
        "zcode" => &["ZCode.app/Contents/MacOS/ZCode"],
        "qoder-cn" => &["Qoder CN.app/Contents/MacOS/Qoder CN"],
        "qoder" => &["Qoder.app/Contents/MacOS/Qoder"],
        "deepseek-harness" => &["DeepSeek Harness.app/Contents/Resources/runtime/cli/bin/dsh"],
        "opencode" => &["OpenCode.app/Contents/Resources/opencode-cli"],
        _ => &[],
    };
    let mut found = Vec::new();
    for path in relative {
        let Some((bundle, inside)) = path.split_once('/') else {
            continue;
        };
        for app in macos_app_bundles(bundle, context) {
            let candidate = app.join(inside);
            if candidate.is_file() && !found.contains(&candidate) {
                found.push(candidate);
            }
        }
    }
    found
}

/// App bundles named `name` (`ZCode.app`): `~/Applications`, then `/Applications`.
/// Only when neither holds one does Spotlight look for it elsewhere (a subfolder,
/// another disk), so the usual case never waits on the index.
#[must_use]
pub fn macos_app_bundles(name: &str, context: &DiscoveryContext) -> Vec<PathBuf> {
    if context.platform != Platform::Macos {
        return vec![];
    }
    let Some(home) = context.home_dir.as_deref() else {
        return vec![];
    };
    let mut roots = vec![home.join("Applications")];
    // A private discovery context must never pick up the machine's real apps.
    let current_user = home_directory().as_deref() == Some(home);
    if current_user {
        roots.push("/Applications".into());
    }
    let standard: Vec<PathBuf> = roots
        .into_iter()
        .map(|root| root.join(name))
        .filter(|app| app.is_dir())
        .collect();
    if standard.is_empty() && current_user {
        return spotlight_app_bundles(name);
    }
    standard
}

#[cfg(target_os = "macos")]
fn spotlight_app_bundles(name: &str) -> Vec<PathBuf> {
    use std::{
        io::Read,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    if !valid_bundle_name(name) {
        return vec![];
    }
    let query = format!(
        "kMDItemContentType == 'com.apple.application-bundle' && kMDItemFSName == '{name}'"
    );
    let Ok(mut child) = Command::new("/usr/bin/mdfind")
        .arg(query)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return vec![];
    };
    // Drain stdout on its own thread so a full pipe cannot stall the wait below.
    let reader = child.stdout.take().map(|stdout| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stdout.take(256 * 1024).read_to_string(&mut text);
            text
        })
    });
    // An index that is rebuilding must not hold up agent detection.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return vec![];
            }
        }
    }
    reader
        .and_then(|reader| reader.join().ok())
        .map(|text| spotlight_results(&text, name))
        .unwrap_or_default()
}

#[cfg(not(target_os = "macos"))]
fn spotlight_app_bundles(_name: &str) -> Vec<PathBuf> {
    vec![]
}

/// Bundle names come from code, but the query quotes them, so refuse anything
/// that could change it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn valid_bundle_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
        && !name.contains(['\'', '"', '\\', '*', '/', '\n'])
}

/// Spotlight also indexes the Trash, Time Machine backups and apps nested in
/// other apps' bundles; none of those is an installation.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn spotlight_results(output: &str, name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for line in output.lines().map(str::trim).take(64) {
        let path = Path::new(line);
        let excluded = line.contains("/.Trash/")
            || line.contains("/.Trashes/")
            || line.contains("/Backups.backupdb/")
            || line.contains(".timemachine/");
        let nested = path.parent().is_some_and(|parent| {
            parent
                .ancestors()
                .any(|dir| dir.extension().is_some_and(|ext| ext == "app"))
        });
        if path.is_absolute()
            && path.file_name().is_some_and(|file| file == name)
            && !excluded
            && !nested
        {
            let path = path.to_path_buf();
            if !found.contains(&path) {
                found.push(path);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn file(root: &Path, relative: &str) -> PathBuf {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, []).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    #[test]
    fn spotlight_results_keep_only_installed_top_level_bundles() {
        let output = "/Volumes/外接盘/应用/ZCode.app\n\
            /Users/me/Apps/ZCode.app\n\
            /Users/me/Apps/ZCode.app\n\
            /Users/me/.Trash/ZCode.app\n\
            /Volumes/Backup/Backups.backupdb/Mac/2026-01-01/ZCode.app\n\
            /Applications/Other.app/Contents/Resources/ZCode.app\n\
            /Users/me/Apps/ZCode Helper.app\n\
            relative/ZCode.app\n";
        assert_eq!(
            spotlight_results(output, "ZCode.app"),
            vec![
                PathBuf::from("/Volumes/外接盘/应用/ZCode.app"),
                PathBuf::from("/Users/me/Apps/ZCode.app"),
            ]
        );
        assert!(valid_bundle_name("Qoder CN.app"));
        for name in ["ZCode", "Z'Code.app", "a/ZCode.app", "Z*.app"] {
            assert!(!valid_bundle_name(name), "{name}");
        }
    }

    #[test]
    fn app_bundles_prefer_standard_folders_and_stay_private_in_fixtures() {
        let home = tempfile::tempdir().unwrap();
        let context = DiscoveryContext {
            platform: Platform::Macos,
            path_entries: vec![],
            home_dir: Some(home.path().into()),
        };
        // A fixture home never reaches Spotlight or /Applications.
        assert!(macos_app_bundles("ZCode.app", &context).is_empty());
        let binary = file(home.path(), "Applications/ZCode.app/Contents/MacOS/ZCode");
        assert_eq!(
            macos_app_bundles("ZCode.app", &context),
            vec![home.path().join("Applications/ZCode.app")]
        );
        assert_eq!(macos_desktop_executables("zcode", &context), vec![binary]);
    }

    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "queries this Mac's Spotlight index"]
    fn spotlight_finds_an_indexed_app_bundle() {
        let found = spotlight_app_bundles("Finder.app");
        assert!(
            found.iter().any(|path| path.ends_with("Finder.app")),
            "{found:?}"
        );
    }

    #[test]
    fn claude_desktop_cli_is_found_by_semver_without_overriding_the_terminal_install() {
        let home = tempfile::tempdir().unwrap();
        let root = "Library/Application Support/Claude/claude-code";
        let old = file(
            home.path(),
            &format!("{root}/2.1.304/aaa/claude.app/Contents/MacOS/claude"),
        );
        let new = file(
            home.path(),
            &format!("{root}/2.1.309/5af865b9901c/claude.app/Contents/MacOS/claude"),
        );
        file(
            home.path(),
            &format!("{root}/not-a-version/x/claude.app/Contents/MacOS/claude"),
        );
        file(home.path(), "Applications/Claude.app/Contents/MacOS/Claude");
        let context = DiscoveryContext {
            platform: Platform::Macos,
            path_entries: vec![],
            home_dir: Some(home.path().into()),
        };
        assert_eq!(
            macos_desktop_executables("claude-code", &context),
            vec![new.clone(), old]
        );
        assert!(macos_desktop_executables("codex", &context).is_empty());
        assert!(
            macos_desktop_executables(
                "claude-code",
                &DiscoveryContext {
                    platform: Platform::Windows,
                    ..context.clone()
                }
            )
            .is_empty()
        );

        // Both installations are reported; terminal precedence is the caller's choice.
        let terminal = file(home.path(), ".local/bin/claude");
        let mut manifest = crate::ProviderManifest::parse_toml(include_str!(
            "../../../drivers/manifests/claude-code.toml"
        ))
        .unwrap();
        manifest.discovery.platform_paths.clear();
        let found = crate::discover_executables(&manifest, &context).unwrap();
        assert!(found.contains(&std::fs::canonicalize(terminal).unwrap()));
        assert!(found.contains(&std::fs::canonicalize(new).unwrap()));
    }
}
