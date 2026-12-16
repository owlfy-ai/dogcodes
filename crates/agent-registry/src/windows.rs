//! Native CLIs downloaded by Windows desktop apps, including MSIX installs.
use super::{DiscoveryContext, Platform, home_directory};
use semver::Version;
use std::path::{Path, PathBuf};

/// Resource-relative entry points of the CLI runtimes bundled with Qoder CN
/// and Qoder, matching `bundled_script` in their manifests.
const QODER_CN_SCRIPT: &str = "app.asar.unpacked/node_modules/@qoder-ai/qoder-cn-agent-sdk/dist/_worker/qoder-worker-runtime.obf.mjs";
const QODER_SCRIPT: &str = "app.asar.unpacked/node_modules/@qoder-ai/qoder-agent-sdk/dist/_worker/qoder-worker-runtime.obf.mjs";

/// Candidates are only embedded CLI files, never the desktop GUI executable.
/// The caller must still run the provider's version and readiness probes.
#[must_use]
pub fn windows_desktop_executables(provider: &str, context: &DiscoveryContext) -> Vec<PathBuf> {
    if context.platform != Platform::Windows {
        return vec![];
    }
    let Some(home) = context.home_dir.as_deref() else {
        return vec![];
    };
    // Fixture/custom contexts must not discover the actual user's apps.
    let current_user = home_directory().as_deref() == Some(home);
    let data_dir = |name: &str, fallback: &str| {
        if current_user
            && let Some(path) = std::env::var_os(name).map(PathBuf::from)
            && path.is_absolute()
        {
            return path;
        }
        home.join(fallback)
    };
    let local = data_dir("LOCALAPPDATA", "AppData/Local");
    // The per-user default first, then wherever the installer registered the app
    // when the user picked another folder (`D:\Program Files\ZCode`).
    let app_directories = |folder: &str, display_name: &str| {
        let mut directories = vec![local.join("Programs").join(folder)];
        if current_user {
            for directory in windows_registered_install_directories(display_name) {
                if !directories
                    .iter()
                    .any(|known| same_directory(known, &directory))
                {
                    directories.push(directory);
                }
            }
        }
        directories
    };
    match provider {
        "zcode" => app_directories("ZCode", "ZCode")
            .into_iter()
            .filter(|app| app.join("resources/glm/zcode.cjs").is_file())
            .map(|app| app.join("ZCode.exe"))
            .filter(|binary| binary.is_file())
            .collect(),
        "qoder-cn" | "qoder" => {
            // Each desktop app bundles its full CLI runtime as a Node script,
            // run through the app's own Electron binary in node mode.
            let (name, script) = if provider == "qoder-cn" {
                ("Qoder CN", QODER_CN_SCRIPT)
            } else {
                ("Qoder", QODER_SCRIPT)
            };
            app_directories(name, name)
                .into_iter()
                .filter(|app| app.join("resources").join(script).is_file())
                .map(|app| app.join(format!("{name}.exe")))
                .filter(|binary| binary.is_file())
                .collect()
        }
        "deepseek-harness" => {
            // The desktop app ships a CLI launcher that runs its bundled dsh
            // through the app's own Electron runtime (ELECTRON_RUN_AS_NODE).
            app_directories("DeepSeek Harness", "DeepSeek Harness")
                .into_iter()
                .filter(|app| app.join("DeepSeek Harness.exe").is_file())
                .map(|app| app.join("resources/runtime/cli/bin/dsh.cmd"))
                .filter(|launcher| launcher.is_file())
                .collect()
        }
        "opencode" => {
            // The desktop app keeps its bundled CLI at a stable path across updates.
            app_directories("ai.opencode.desktop", "OpenCode")
                .into_iter()
                .filter(|app| app.join("OpenCode.exe").is_file())
                .map(|app| app.join("resources/opencode-cli.exe"))
                .filter(|cli| cli.is_file())
                .collect()
        }
        "claude-code" => {
            let roaming = data_dir("APPDATA", "AppData/Roaming");
            let mut roots = vec![roaming.join("Claude/claude-code")];
            for package in directories(&local.join("Packages"), 256) {
                let Some(name) = package
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| name.starts_with("Claude_"))
                else {
                    continue;
                };
                // Newer MSIX builds keep their data under `Claude-Data/<family, lowercased>`,
                // which outlives an uninstall, so it only counts while the package is present.
                roots.push(
                    local
                        .join("Claude-Data")
                        .join(name.to_lowercase())
                        .join("claude-code"),
                );
                roots.push(package.join("LocalCache/Roaming/Claude/claude-code"));
            }
            claude_code_payloads(&roots, "claude.exe")
        }
        "codex" => {
            let mut candidates = directories(&local.join("OpenAI/Codex/bin"), 64);
            candidates.sort_by_cached_key(|path| {
                std::cmp::Reverse(path.metadata().and_then(|m| m.modified()).ok())
            });
            candidates
                .into_iter()
                .map(|path| path.join("codex.exe"))
                .filter(|path| path.is_file())
                .collect()
        }
        _ => vec![],
    }
}

/// Claude desktop downloads Claude Code as `<root>/<semver>/<payload>/<binary>`
/// on both Windows and macOS; newest version first.
pub(super) fn claude_code_payloads(roots: &[PathBuf], binary: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for root in roots {
        for version in directories(root, 64) {
            let Some(number) = version
                .file_name()
                .and_then(|v| v.to_str())
                .and_then(|v| Version::parse(v).ok())
            else {
                continue;
            };
            for payload in directories(&version, 16) {
                let executable = payload.join(binary);
                if executable.is_file() {
                    candidates.push((number.clone(), executable));
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.into_iter().map(|(_, path)| path).collect()
}

/// Install folders that Windows' "Apps & features" list records for an app,
/// per user and per machine (both registry views). Callers still require the
/// app's own files there, so a stale entry left by an uninstall finds nothing.
#[cfg(windows)]
#[must_use]
pub fn windows_registered_install_directories(display_name: &str) -> Vec<PathBuf> {
    use winreg::{
        RegKey,
        enums::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        },
    };
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut found: Vec<PathBuf> = Vec::new();
    for (hive, view) in [
        (HKEY_CURRENT_USER, 0),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
    ] {
        let Ok(apps) = RegKey::predef(hive).open_subkey_with_flags(UNINSTALL, KEY_READ | view)
        else {
            continue;
        };
        for name in apps.enum_keys().filter_map(Result::ok).take(4096) {
            let Ok(app) = apps.open_subkey_with_flags(&name, KEY_READ | view) else {
                continue;
            };
            let value = |field: &str| app.get_value::<String, _>(field).ok();
            if value("DisplayName").is_some_and(|name| registered_name_matches(&name, display_name))
                && let Some(directory) = registered_install_directory(
                    value("InstallLocation").as_deref(),
                    value("DisplayIcon").as_deref(),
                )
                && !found.iter().any(|known| same_directory(known, &directory))
            {
                found.push(directory);
            }
        }
    }
    found
}

#[cfg(not(windows))]
#[must_use]
pub fn windows_registered_install_directories(_display_name: &str) -> Vec<PathBuf> {
    vec![]
}

/// Installers register either the bare product name or `<name> <version>`
/// (electron-builder's default); `Qoder CN` must not pass for `Qoder`.
#[cfg_attr(not(windows), allow(dead_code))]
fn registered_name_matches(registered: &str, name: &str) -> bool {
    let registered = registered.trim();
    if registered.eq_ignore_ascii_case(name) {
        return true;
    }
    registered
        .get(..name.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
        && registered[name.len()..]
            .strip_prefix(' ')
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// `InstallLocation`, else the folder of the `DisplayIcon` executable
/// (`"D:\Apps\ZCode\ZCode.exe",0`). Only absolute Windows paths count.
#[cfg_attr(not(windows), allow(dead_code))]
fn registered_install_directory(
    install_location: Option<&str>,
    display_icon: Option<&str>,
) -> Option<PathBuf> {
    let unquote = |value: &str| value.trim().trim_matches('"').trim().to_owned();
    let location = install_location
        .map(unquote)
        .map(|value| value.trim_end_matches(['\\', '/']).to_owned())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let icon = display_icon?.trim();
            // Drop a trailing icon index such as `,0` outside the quotes.
            let icon = icon
                .rsplit_once(',')
                .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
                .map_or(icon, |(path, _)| path);
            let icon = unquote(icon);
            let (directory, file) = icon.rsplit_once(['\\', '/'])?;
            file.to_ascii_lowercase()
                .ends_with(".exe")
                .then(|| directory.to_owned())
        })?;
    super::Platform::Windows
        .absolute_path(Path::new(&location))
        .then(|| PathBuf::from(location))
}

fn same_directory(a: &Path, b: &Path) -> bool {
    let key = |path: &Path| {
        path.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    key(a) == key(b)
}

fn directories(root: &Path, limit: usize) -> Vec<PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .take(limit)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grok_keeps_its_own_installation_when_agent_is_shadowed() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("中文 用户");
        let grok = file(&home, ".grok/bin/grok.exe");
        file(&home, ".grok/bin/agent.exe");
        let context = DiscoveryContext {
            platform: Platform::Windows,
            path_entries: vec![home.join(".grok/bin")],
            home_dir: Some(home),
        };
        let manifest = crate::ProviderManifest::parse_toml(include_str!(
            "../../../drivers/manifests/grok.toml"
        ))
        .unwrap();
        assert!(
            !manifest
                .discovery
                .candidate_executables
                .iter()
                .any(|name| name == "agent")
        );
        assert_eq!(
            crate::discover_executables(&manifest, &context).unwrap(),
            vec![std::fs::canonicalize(grok).unwrap()]
        );
    }

    #[test]
    #[cfg(windows)]
    fn discovers_unicode_home_and_redirected_application_data() {
        // Run with child-only environment overrides; never mutate the test
        // runner's global environment or require a real alternate user account.
        if let Some(root) = std::env::var_os("DOGCODES_TEST_DISCOVERY_ROOT") {
            let root = PathBuf::from(root);
            // Keep this filesystem fixture independent of real registered PATH
            // entries; refreshing the OS PATH is tested in agent-runtime.
            let context = DiscoveryContext {
                platform: Platform::Windows,
                path_entries: vec![],
                home_dir: home_directory(),
            };
            assert_eq!(context.home_dir, Some(root.join("迁移主目录/中文 用户")));
            for (source, relative) in [
                (
                    include_str!("../../../drivers/manifests/codex.toml"),
                    "重定向Local/OpenAI/Codex/bin/hash/codex.exe",
                ),
                (
                    include_str!("../../../drivers/manifests/zcode.toml"),
                    "重定向Local/Programs/ZCode/ZCode.exe",
                ),
                (
                    include_str!("../../../drivers/manifests/claude-code.toml"),
                    "重定向Roaming/Claude/claude-code/2.1.309/hash/claude.exe",
                ),
                (
                    include_str!("../../../drivers/manifests/grok.toml"),
                    "迁移主目录/中文 用户/.grok/bin/grok.exe",
                ),
                (
                    include_str!("../../../drivers/manifests/kimi.toml"),
                    "迁移主目录/中文 用户/.kimi-code/bin/kimi.exe",
                ),
            ] {
                let manifest = crate::ProviderManifest::parse_toml(source).unwrap();
                assert_eq!(
                    crate::discover_executables(&manifest, &context).unwrap(),
                    vec![std::fs::canonicalize(root.join(relative)).unwrap()],
                    "{}",
                    manifest.id
                );
            }
            return;
        }
        let root = tempfile::tempdir().unwrap();
        for relative in [
            "迁移主目录/中文 用户/.grok/bin/grok.exe",
            "迁移主目录/中文 用户/.kimi-code/bin/kimi.exe",
            "重定向Local/OpenAI/Codex/bin/hash/codex.exe",
            "重定向Local/Programs/ZCode/ZCode.exe",
            "重定向Local/Programs/ZCode/resources/glm/zcode.cjs",
            "重定向Roaming/Claude/claude-code/2.1.309/hash/claude.exe",
        ] {
            file(root.path(), relative);
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::tests::discovers_unicode_home_and_redirected_application_data",
                "--nocapture",
            ])
            .env("DOGCODES_TEST_DISCOVERY_ROOT", root.path())
            .env("USERPROFILE", root.path().join("迁移主目录/中文 用户"))
            .env("LOCALAPPDATA", root.path().join("重定向Local"))
            .env("APPDATA", root.path().join("重定向Roaming"))
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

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
    fn finds_msix_and_unpacked_claude_clis_by_semver_without_selecting_the_gui() {
        let home = tempfile::tempdir().unwrap();
        let gui = file(home.path(), "AppData/Local/Programs/Claude/Claude.exe");
        let old = file(
            home.path(),
            "AppData/Roaming/Claude/claude-code/2.9.0/hash/claude.exe",
        );
        let new = file(
            home.path(),
            "AppData/Local/Packages/Claude_publisher/LocalCache/Roaming/Claude/claude-code/2.10.0/hash/claude.exe",
        );
        let context = DiscoveryContext {
            platform: Platform::Windows,
            path_entries: vec![],
            home_dir: Some(home.path().into()),
        };
        let paths = windows_desktop_executables("claude-code", &context);
        assert_eq!(paths, vec![new.clone(), old.clone()]);
        assert!(!paths.contains(&gui));
        let data = file(
            home.path(),
            "AppData/Local/Claude-Data/claude_publisher/claude-code/2.11.0/hash/claude.exe",
        );
        assert_eq!(
            windows_desktop_executables("claude-code", &context),
            vec![data.clone(), new, old]
        );
        // Left behind after an uninstall, it no longer counts as the desktop app.
        std::fs::remove_dir_all(home.path().join("AppData/Local/Packages")).unwrap();
        assert!(!windows_desktop_executables("claude-code", &context).contains(&data));
        assert!(windows_desktop_executables("grok", &context).is_empty());
        assert!(
            windows_desktop_executables(
                "claude-code",
                &DiscoveryContext {
                    platform: Platform::Macos,
                    ..context
                }
            )
            .is_empty()
        );
    }

    #[test]
    fn zcode_requires_the_embedded_cli_and_grok_uses_its_windows_home_path() {
        let home = tempfile::tempdir().unwrap();
        let binary = file(home.path(), "AppData/Local/Programs/ZCode/ZCode.exe");
        let context = DiscoveryContext {
            platform: Platform::Windows,
            path_entries: vec![],
            home_dir: Some(home.path().into()),
        };
        assert!(windows_desktop_executables("zcode", &context).is_empty());
        file(
            home.path(),
            "AppData/Local/Programs/ZCode/resources/glm/zcode.cjs",
        );
        assert_eq!(windows_desktop_executables("zcode", &context), vec![binary]);
        for (provider, app, script, manifest) in [
            (
                "qoder-cn",
                "Qoder CN",
                QODER_CN_SCRIPT,
                include_str!("../../../drivers/manifests/qoder-cn.toml"),
            ),
            (
                "qoder",
                "Qoder",
                QODER_SCRIPT,
                include_str!("../../../drivers/manifests/qoder.toml"),
            ),
        ] {
            let binary = file(
                home.path(),
                &format!("AppData/Local/Programs/{app}/{app}.exe"),
            );
            assert!(windows_desktop_executables(provider, &context).is_empty());
            file(
                home.path(),
                &format!("AppData/Local/Programs/{app}/resources/{script}"),
            );
            assert_eq!(
                windows_desktop_executables(provider, &context),
                vec![binary]
            );
            let manifest = crate::ProviderManifest::parse_toml(manifest).unwrap();
            assert_eq!(
                manifest.discovery.bundled_script.as_deref(),
                Some(Path::new(script))
            );
        }
        // Each edition finds only its own app, never the other one's.
        assert_eq!(windows_desktop_executables("qoder", &context).len(), 1);
        assert_eq!(windows_desktop_executables("qoder-cn", &context).len(), 1);
        let grok = file(home.path(), ".grok/bin/grok.exe");
        let manifest = crate::ProviderManifest::parse_toml(include_str!(
            "../../../drivers/manifests/grok.toml"
        ))
        .unwrap();
        assert_eq!(
            crate::discover_executables(&manifest, &context).unwrap(),
            vec![std::fs::canonicalize(grok).unwrap()]
        );
    }

    #[test]
    fn registered_entries_locate_apps_installed_in_a_custom_folder() {
        for (registered, expected) in [
            ("ZCode", true),
            ("zcode 3.16.3", true),
            ("  ZCode  ", true),
            ("ZCode Helper", false),
            ("ZCodeX", false),
            ("Z", false),
        ] {
            assert_eq!(
                registered_name_matches(registered, "ZCode"),
                expected,
                "{registered}"
            );
        }
        assert!(registered_name_matches("Qoder CN 1.2.0", "Qoder CN"));
        assert!(!registered_name_matches("Qoder CN 1.2.0", "Qoder"));
        assert!(!registered_name_matches("中文应用", "ZCode"));

        for (location, icon, expected) in [
            (
                Some(r"D:\Program Files\ZCode"),
                None,
                Some(r"D:\Program Files\ZCode"),
            ),
            (
                Some(r#""D:\Program Files\ZCode\""#),
                None,
                Some(r"D:\Program Files\ZCode"),
            ),
            (
                Some(""),
                Some(r#""D:\软件\Z Code\ZCode.exe",0"#),
                Some(r"D:\软件\Z Code"),
            ),
            (
                None,
                Some(r"E:\Apps\ZCode\ZCode.exe"),
                Some(r"E:\Apps\ZCode"),
            ),
            (
                None,
                Some(r"\\server\share\ZCode\ZCode.exe,-1"),
                Some(r"\\server\share\ZCode"),
            ),
            (None, Some(r"D:\Apps\ZCode\icon.ico"), None),
            (Some(r"ZCode"), None, None),
            (Some(r"%LOCALAPPDATA%\Programs\ZCode"), None, None),
            (None, None, None),
        ] {
            assert_eq!(
                registered_install_directory(location, icon),
                expected.map(PathBuf::from),
                "{location:?} {icon:?}"
            );
        }
        assert!(same_directory(
            Path::new(r"D:\Program Files\ZCode\"),
            Path::new("d:/program files/zcode")
        ));
    }

    #[test]
    fn deepseek_harness_uses_the_desktop_bundled_cli_launcher() {
        let home = tempfile::tempdir().unwrap();
        let context = DiscoveryContext {
            platform: Platform::Windows,
            path_entries: vec![],
            home_dir: Some(home.path().into()),
        };
        let launcher = file(
            home.path(),
            "AppData/Local/Programs/DeepSeek Harness/resources/runtime/cli/bin/dsh.cmd",
        );
        assert!(windows_desktop_executables("deepseek-harness", &context).is_empty());
        file(
            home.path(),
            "AppData/Local/Programs/DeepSeek Harness/DeepSeek Harness.exe",
        );
        assert_eq!(
            windows_desktop_executables("deepseek-harness", &context),
            vec![launcher]
        );
    }

    #[test]
    fn opencode_uses_the_desktop_bundled_cli() {
        let home = tempfile::tempdir().unwrap();
        let context = DiscoveryContext {
            platform: Platform::Windows,
            path_entries: vec![],
            home_dir: Some(home.path().into()),
        };
        let cli = file(
            home.path(),
            "AppData/Local/Programs/ai.opencode.desktop/resources/opencode-cli.exe",
        );
        assert!(windows_desktop_executables("opencode", &context).is_empty());
        file(
            home.path(),
            "AppData/Local/Programs/ai.opencode.desktop/OpenCode.exe",
        );
        assert_eq!(windows_desktop_executables("opencode", &context), vec![cli]);
    }

    #[test]
    fn codex_fallback_finds_the_embedded_cli_when_the_gui_path_omits_it() {
        let home = tempfile::tempdir().unwrap();
        let cli = file(home.path(), "AppData/Local/OpenAI/Codex/bin/hash/codex.exe");
        let context = DiscoveryContext {
            platform: Platform::Windows,
            path_entries: vec![],
            home_dir: Some(home.path().into()),
        };
        assert_eq!(windows_desktop_executables("codex", &context), vec![cli]);
    }
}
