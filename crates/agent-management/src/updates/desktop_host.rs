//! CLIs bundled with a desktop app (`Codex`, `Claude`, `DeepSeek Harness`) update with that app.
//! Resolve the owning app so update checks read the desktop version and the update button
//! opens the app, instead of offering a separate npm CLI beside it.
use std::path::{Path, PathBuf};

const CLAUDE_BUNDLE_ID: &str = "com.anthropic.claudefordesktop";

/// The desktop app owning a bundled CLI, or `None` when it cannot be located (the caller
/// then keeps the standalone-CLI behaviour).
pub fn app(provider: &str, executable: &Path) -> Option<PathBuf> {
    match provider {
        "codex" => codex(executable),
        "claude-code" => claude(executable),
        "deepseek-harness" => deepseek(executable),
        _ => None,
    }
}

fn codex(executable: &Path) -> Option<PathBuf> {
    // Windows: the Store app copies its CLI to %LOCALAPPDATA%\OpenAI\Codex\bin\<hash>\.
    let bin = executable.parent()?.parent()?;
    if !bin.ends_with("OpenAI/Codex/bin") {
        return None;
    }
    msix::app("OpenAI.Codex", None)
}

fn claude(executable: &Path) -> Option<PathBuf> {
    // Windows MSIX: %LOCALAPPDATA%\Claude-Data\claude_<publisher>\claude-code\<version>\...
    if let Some(data) = executable
        .ancestors()
        .find(|p| p.parent().is_some_and(|d| d.ends_with("Claude-Data")))
    {
        let publisher = data
            .file_name()?
            .to_str()?
            .strip_prefix("claude_")
            .filter(|p| !p.is_empty())?;
        return msix::app("Claude", Some(publisher));
    }
    // macOS: ~/Library/Application Support/Claude/claude-code/... belongs to Claude.app.
    if !executable
        .ancestors()
        .any(|p| p.ends_with("Application Support/Claude/claude-code"))
    {
        return None;
    }
    let home = agent_registry::DiscoveryContext::from_current_process().home_dir;
    [
        Some(PathBuf::from("/Applications")),
        home.map(|h| h.join("Applications")),
    ]
    .into_iter()
    .flatten()
    .map(|dir| dir.join("Claude.app"))
    .find(|app| bundle_id(app).as_deref() == Some(CLAUDE_BUNDLE_ID))
}

fn deepseek(executable: &Path) -> Option<PathBuf> {
    // Windows: <root>\resources\runtime\cli\bin\dsh.cmd; macOS: <X.app>/Contents/Resources/...
    let windows = executable
        .ancestors()
        .nth(5)
        .filter(|root| root.join("DeepSeek Harness.exe").is_file());
    let macos = executable
        .ancestors()
        .nth(6)
        .filter(|app| app.join("Contents/MacOS/DeepSeek Harness").is_file());
    windows.or(macos).map(Path::to_path_buf)
}

fn bundle_id(app: &Path) -> Option<String> {
    plist::Value::from_file(app.join("Contents/Info.plist"))
        .ok()?
        .as_dictionary()?
        .get("CFBundleIdentifier")?
        .as_string()
        .map(str::to_owned)
}

/// Claude desktop's own update service: `{"version": ...}` for this platform's package.
pub async fn inspect_claude(
    app: &Path,
    mut out: super::AgentUpdate,
) -> Result<super::AgentUpdate, String> {
    let current = out
        .desktop_version
        .clone()
        .ok_or("backendText.appVersionUnknown")?;
    let latest = claude_latest(&super::get(&claude_feed(app)).await?)?;
    out.source = "Claude {agentUi.desktopApp} · {agentUi.officialSource}".into();
    // A newer release is shown as "Desktop update available"; finish it in Claude.
    out.message = if super::newer(&current, &latest)? {
        None
    } else {
        Some("agentUi.latest".into())
    };
    out.current_version = Some(current);
    out.latest_version = Some(latest);
    out.can_upgrade = false;
    Ok(out)
}
fn claude_feed(app: &Path) -> String {
    let variant = if app.extension().is_some_and(|e| e == "app") {
        // The service serves only universal macOS builds.
        "darwin/universal/zip"
    } else if cfg!(target_arch = "aarch64") {
        "win32/arm64/msix"
    } else {
        "win32/x64/msix"
    };
    format!("https://api.anthropic.com/api/desktop/{variant}/latest")
}
fn claude_latest(body: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "backendText.updateSourceInvalid")?;
    value["version"]
        .as_str()
        .and_then(super::version)
        .map(|v| v.to_string())
        .ok_or_else(|| "backendText.updateSourceInvalid".into())
}

/// How to bring the desktop app up so the user can update it.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    /// A packaged (MSIX) app, started through its application user model ID.
    Package { aumid: String },
    /// A plain executable inside the app directory.
    Executable(PathBuf),
}

pub fn launch(provider: &str, app: &Path) -> Option<Launch> {
    if let Some(family) = msix::family(app) {
        let entry = match provider {
            "codex" => "App",
            "claude-code" => "Claude",
            _ => return None,
        };
        // The AUMID is later handed to the shell; allow only package-name characters.
        if !family
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            return None;
        }
        return Some(Launch::Package {
            aumid: format!("{family}!{entry}"),
        });
    }
    match provider {
        "deepseek-harness" => Some(Launch::Executable(app.join("DeepSeek Harness.exe"))),
        _ => None,
    }
}

pub mod msix {
    use std::path::{Path, PathBuf};

    /// `<root>\app` of the newest registered package `name`, optionally from `publisher`.
    pub fn app(name: &str, publisher: Option<&str>) -> Option<PathBuf> {
        let root = newest(registered(), name, publisher)?;
        let app = root.join("app");
        app.join("resources/app.asar").is_file().then_some(app)
    }

    /// Package family name (`Name_PublisherId`) of an `...\WindowsApps\<full name>\app` path.
    pub fn family(app: &Path) -> Option<String> {
        if !app.ends_with("app") {
            return None;
        }
        let root = app.parent()?;
        if !root
            .parent()?
            .file_name()?
            .to_str()?
            .eq_ignore_ascii_case("WindowsApps")
        {
            return None;
        }
        let parsed = parse(root.file_name()?.to_str()?)?;
        Some(format!("{}_{}", parsed.name, parsed.publisher))
    }

    struct FullName<'a> {
        name: &'a str,
        version: Vec<u64>,
        publisher: &'a str,
    }
    /// `Name_Version_Arch_ResourceId_PublisherId`; the resource ID is usually empty.
    fn parse(full: &str) -> Option<FullName<'_>> {
        let parts: Vec<_> = full.split('_').collect();
        let [name, version, _arch, _resource, publisher] = parts.as_slice() else {
            return None;
        };
        let version = version
            .split('.')
            .map(|p| p.parse().ok())
            .collect::<Option<Vec<u64>>>()?;
        (!name.is_empty() && !publisher.is_empty()).then_some(FullName {
            name,
            version,
            publisher,
        })
    }

    fn newest(
        packages: Vec<(String, PathBuf)>,
        name: &str,
        publisher: Option<&str>,
    ) -> Option<PathBuf> {
        packages
            .iter()
            .filter_map(|(full, root)| {
                let parsed = parse(full)?;
                (parsed.name.eq_ignore_ascii_case(name)
                    && publisher.is_none_or(|p| parsed.publisher.eq_ignore_ascii_case(p)))
                .then_some((parsed.version, root))
            })
            .max_by(|a, b| a.0.cmp(&b.0))
            .map(|(_, root)| root.clone())
    }

    #[cfg(windows)]
    fn registered() -> Vec<(String, PathBuf)> {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        // WindowsApps itself is not listable; the per-user repository records each root.
        const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
        let Ok(packages) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(PACKAGES) else {
            return Vec::new();
        };
        packages
            .enum_keys()
            .filter_map(Result::ok)
            .filter_map(|full| {
                let root: String = packages
                    .open_subkey(&full)
                    .ok()?
                    .get_value("PackageRootFolder")
                    .ok()?;
                Some((full, PathBuf::from(root)))
            })
            .collect()
    }
    #[cfg(not(windows))]
    fn registered() -> Vec<(String, PathBuf)> {
        Vec::new()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[cfg(windows)]
        #[test]
        fn picks_the_newest_matching_package_and_derives_its_family() {
            let packages = vec![
                (
                    "OpenAI.Codex_26.1117.3838.0_x64__2p2nqsd0c76g0".into(),
                    PathBuf::from(
                        r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1117.3838.0_x64__2p2nqsd0c76g0",
                    ),
                ),
                (
                    "OpenAI.Codex_26.911.100.0_x64__2p2nqsd0c76g0".into(),
                    PathBuf::from(r"C:\old"),
                ),
                (
                    "OpenAI.CodexPrimaryRuntime.v26-1111-570-0_26.1111.570.0_x64__3k8sg7r9htsxt"
                        .into(),
                    PathBuf::from(r"C:\runtime"),
                ),
                (
                    "Claude_6.28899.6.0_x64__pzs8sxrjxfjjc".into(),
                    PathBuf::from(r"C:\claude"),
                ),
                (
                    "Claude_9.0.0.0_x64__otherpublisher".into(),
                    PathBuf::from(r"C:\fake"),
                ),
            ];
            let codex = newest(packages.clone(), "OpenAI.Codex", None).unwrap();
            assert!(codex.ends_with("OpenAI.Codex_26.1117.3838.0_x64__2p2nqsd0c76g0"));
            assert_eq!(
                newest(packages, "Claude", Some("pzs8sxrjxfjjc")),
                Some(PathBuf::from(r"C:\claude"))
            );
            assert_eq!(
                family(&codex.join("app")).as_deref(),
                Some("OpenAI.Codex_2p2nqsd0c76g0")
            );
            assert_eq!(family(Path::new(r"C:\Programs\Claude\app")), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_feed_reads_the_platform_package_version() {
        assert_eq!(
            claude_latest(r#"{"version":"6.28899.6","url":"https://downloads.claude.ai/x.msix"}"#)
                .unwrap(),
            "6.28899.6"
        );
        assert!(claude_latest(r#"{"error":{"message":"bad"}}"#).is_err());
        assert!(claude_latest("<html>").is_err());
        assert!(
            claude_feed(Path::new("/Applications/Claude.app"))
                .ends_with("/darwin/universal/zip/latest")
        );
    }

    #[test]
    fn only_bundled_desktop_layouts_resolve_to_a_host() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("DeepSeek Harness");
        let dsh = root.join("resources/runtime/cli/bin/dsh.cmd");
        std::fs::create_dir_all(dsh.parent().unwrap()).unwrap();
        std::fs::write(&dsh, "").unwrap();
        assert_eq!(app("deepseek-harness", &dsh), None);
        std::fs::write(root.join("DeepSeek Harness.exe"), "").unwrap();
        assert_eq!(app("deepseek-harness", &dsh), Some(root.clone()));
        assert_eq!(
            launch("deepseek-harness", &root),
            Some(Launch::Executable(root.join("DeepSeek Harness.exe")))
        );
        // A standalone npm/managed CLI is not a desktop-bundled one.
        assert_eq!(app("codex", &dir.path().join("npm/codex.cmd")), None);
        assert_eq!(
            app("claude-code", &dir.path().join(".local/bin/claude")),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn packaged_apps_launch_through_their_installed_app_ids() {
        let codex = Path::new(
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1117.3838.0_x64__2p2nqsd0c76g0\app",
        );
        assert_eq!(
            launch("codex", codex),
            Some(Launch::Package {
                aumid: "OpenAI.Codex_2p2nqsd0c76g0!App".into()
            })
        );
        let claude =
            Path::new(r"C:\Program Files\WindowsApps\Claude_6.28899.6.0_x64__pzs8sxrjxfjjc\app");
        assert_eq!(
            launch("claude-code", claude),
            Some(Launch::Package {
                aumid: "Claude_pzs8sxrjxfjjc!Claude".into()
            })
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "read-only check of installed Codex/Claude desktop apps and the Codex feed"]
    async fn live_windows_desktop_hosts() {
        let local = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap());
        let find = |root: std::path::PathBuf, name: &str| -> Option<std::path::PathBuf> {
            let mut stack = vec![root];
            while let Some(dir) = stack.pop() {
                for entry in std::fs::read_dir(&dir).ok()?.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if path.file_name().is_some_and(|n| n == name) {
                        return Some(path);
                    }
                }
            }
            None
        };
        let mut checked = 0;
        for (provider, root, name) in [
            ("codex", local.join("OpenAI/Codex/bin"), "codex.exe"),
            ("claude-code", local.join("Claude-Data"), "claude.exe"),
        ] {
            let Some(executable) = find(root, name) else {
                continue;
            };
            let i = super::super::tests::installation_for(provider, &executable, "1.0.0");
            let plan = super::super::plan(&i);
            assert!(
                matches!(plan, super::super::Plan::Host(_)),
                "{provider}: {plan:?}"
            );
            let result = super::super::inspect(&i, &plan).await.unwrap();
            println!("{provider}: {}", serde_json::to_string(&result).unwrap());
            assert_eq!(result.status, "managed");
            assert!(!result.can_upgrade);
            assert!(result.desktop_version.is_some());
            checked += 1;
        }
        assert!(checked > 0, "no desktop-bundled CLI found");
    }
}
