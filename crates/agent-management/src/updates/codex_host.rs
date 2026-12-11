//! The bundled CLI and its desktop host have independent version numbers.
use super::{AgentUpdate, get, newer};
use agent_domain::user_text;
use serde::Deserialize;
use std::path::{Path, PathBuf};

// Verified against codexSparkleFeedUrl in the production desktop's package metadata.
// It lists every published release, including ones still in staged rollout.
const FEED: &str = "https://persistent.oaistatic.com/codex-app-prod/appcast.xml";
// The desktop's own Sparkle feed once `backendAppcastEnabled` is set: the server redirects
// each installation to the appcast of the release it is currently rolled out to.
const BACKEND_FEED: &str = "https://updates.oaistatic.com/codex/app/appcast";
const BUNDLE_ID: &str = "com.openai.codex";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppcastBootstrap {
    #[serde(default)]
    backend_appcast_enabled: bool,
    installation_id: Option<String>,
}

fn bootstrap_path() -> Option<PathBuf> {
    agent_registry::DiscoveryContext::from_current_process()
        .home_dir
        .map(|home| {
            home.join("Library/Application Support")
                .join(BUNDLE_ID)
                .join("production-appcast-bootstrap.json")
        })
}

/// The installation ID the desktop sends to the backend appcast, only when it uses that feed.
fn backend_installation_id(json: &str) -> Option<String> {
    let state: AppcastBootstrap = serde_json::from_str(json).ok()?;
    let id = state.installation_id?.trim().to_owned();
    (state.backend_appcast_enabled
        && !id.is_empty()
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
    .then_some(id)
}

/// Mirrors the desktop's query: Node's `process.arch`, `app.getVersion()` and
/// `process.getSystemVersion()`; the plan type is unknown to us, as it is to the
/// desktop before it reads the account.
fn backend_feed_url(installation_id: &str, app_version: &str, os: &str) -> String {
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let mut os_parts: Vec<&str> = os.trim().split('.').collect();
    os_parts.resize(os_parts.len().max(3), "0");
    let mut url = url::Url::parse(BACKEND_FEED).expect("valid backend appcast URL");
    url.query_pairs_mut()
        .append_pair("installation_id", installation_id)
        .append_pair("arch", arch)
        .append_pair("app_version", app_version)
        .append_pair("beta", "false")
        .append_pair("os-version", &os_parts.join("."))
        .append_pair("plan_type", "unknown");
    url.into()
}

#[derive(Deserialize)]
struct Appcast {
    channel: Channel,
}
#[derive(Deserialize)]
struct Channel {
    #[serde(rename = "item", default)]
    items: Vec<Release>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    short_version_string: Option<String>,
    hardware_requirements: Option<String>,
    minimum_system_version: Option<String>,
    channel: Option<String>,
    enclosure: Option<Enclosure>,
}
#[derive(Deserialize)]
struct Enclosure {
    #[serde(rename = "@url")]
    url: String,
}

fn plist_string(info: &plist::Value, key: &str) -> Option<String> {
    info.as_dictionary()?
        .get(key)?
        .as_string()
        .map(str::to_owned)
}

pub fn desktop_app(executable: &Path) -> Option<&Path> {
    // New desktop layouts nest CodexCLI.app inside the owning desktop bundle.
    // Identify the desktop by its bundle ID, not the nearest .app or its name.
    executable.ancestors().find(|app| {
        app.extension().is_some_and(|v| v == "app")
            && plist::Value::from_file(app.join("Contents/Info.plist"))
                .ok()
                .and_then(|info| plist_string(&info, "CFBundleIdentifier"))
                .as_deref()
                == Some(BUNDLE_ID)
    })
}

fn system_version(value: &str) -> Option<Vec<u64>> {
    value.trim().split('.').map(|p| p.parse().ok()).collect()
}

/// `arch`/`os` are the macOS hardware and system filters; `None` (Windows) skips them,
/// since the feed's builds are Mac-only but share the desktop release versions.
fn latest_release(xml: &str, arch: Option<&str>, os: Option<&str>) -> Result<String, String> {
    let feed: Appcast =
        quick_xml::de::from_str(xml).map_err(|_| "backendText.codexSourceInvalid")?;
    let os = os
        .map(|os| system_version(os).ok_or("backendText.macosVersionUnrecognized"))
        .transpose()?;
    feed.channel
        .items
        .into_iter()
        .filter(|release| {
            release
                .channel
                .as_deref()
                .is_none_or(|c| c.is_empty() || c == "stable")
                && arch.is_none_or(|arch| {
                    release
                        .hardware_requirements
                        .as_deref()
                        .is_none_or(|a| a.trim() == arch)
                })
                && os.as_ref().is_none_or(|os| {
                    release
                        .minimum_system_version
                        .as_deref()
                        .is_none_or(|minimum| {
                            system_version(minimum).is_some_and(|mut minimum| {
                                let mut current = os.clone();
                                let length = current.len().max(minimum.len());
                                current.resize(length, 0);
                                minimum.resize(length, 0);
                                current >= minimum
                            })
                        })
                })
                && release.enclosure.as_ref().is_some_and(|e| {
                    e.url
                        .starts_with("https://persistent.oaistatic.com/codex-app-prod/")
                })
        })
        .filter_map(|release| {
            release
                .short_version_string
                .and_then(|v| semver::Version::parse(v.trim()).ok())
        })
        .max()
        .map(|v| v.to_string())
        .ok_or("backendText.codexNoReleaseForMac".into())
}

pub async fn inspect(app: &Path, out: AgentUpdate) -> Result<AgentUpdate, String> {
    if app.extension().is_none_or(|e| e != "app") {
        // Windows Store package: its app.asar version follows the same release numbers.
        let current = out
            .desktop_version
            .clone()
            .ok_or("backendText.codexAppUnknown")?;
        let latest = latest_release(&get(FEED).await?, None, None)?;
        return finish(out, current, latest);
    }
    let info = plist::Value::from_file(app.join("Contents/Info.plist"))
        .map_err(|_| "backendText.codexAppUnreadable")?;
    if plist_string(&info, "CFBundleIdentifier").as_deref() != Some(BUNDLE_ID) {
        return Err("backendText.codexOtherHost".into());
    }
    let current =
        plist_string(&info, "CFBundleShortVersionString").ok_or("backendText.codexAppUnknown")?;
    let system = plist::Value::from_file("/System/Library/CoreServices/SystemVersion.plist")
        .map_err(|_| "backendText.macosVersionUnreadable")?;
    let os = plist_string(&system, "ProductVersion").ok_or("backendText.macosVersionUnknown")?;
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let installation_id = bootstrap_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|json| backend_installation_id(&json));
    let feed = match installation_id {
        Some(id) => backend_feed_url(&id, &current, &os),
        None => FEED.to_owned(),
    };
    let latest = latest_release(&get(&feed).await?, Some(arch), Some(&os))?;
    finish(out, current, latest)
}

fn finish(mut out: AgentUpdate, current: String, latest: String) -> Result<AgentUpdate, String> {
    out.message = Some(if newer(&current, &latest)? {
        user_text("backendText.codexAppUpgrade", &[&current, &latest])
    } else {
        user_text("backendText.codexAppLatest", &[&current])
    });
    out.source = "Codex {agentUi.desktopApp} · {agentUi.officialSource}".into();
    out.current_version = Some(current);
    out.latest_version = Some(latest);
    // Sparkle owns installation/signature validation. Never overwrite a bundled CLI.
    out.can_upgrade = false;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(v: &str, extra: &str) -> String {
        format!(
            r#"<item><sparkle:shortVersionString>{v}</sparkle:shortVersionString>{extra}<enclosure url="https://persistent.oaistatic.com/codex-app-prod/app.zip"/></item>"#
        )
    }
    fn feed(items: &str) -> String {
        format!(
            r#"<rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle"><channel>{items}</channel></rss>"#
        )
    }

    #[test]
    fn selects_latest_compatible_stable_desktop_version_not_cli_or_feed_order() {
        let xml = feed(&[
            item("26.911.61220", ""),
            item("99.1.0", "<sparkle:channel>beta</sparkle:channel>"),
            item("98.1.0", "<sparkle:hardwareRequirements>x86_64</sparkle:hardwareRequirements>"),
            item("97.1.0", "<sparkle:minimumSystemVersion>99.0</sparkle:minimumSystemVersion>"),
            item("26.915.31945", "<sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements><sparkle:minimumSystemVersion>13.0</sparkle:minimumSystemVersion>"),
            item("26.915.31029", ""),
        ].concat());
        assert_eq!(
            latest_release(&xml, Some("arm64"), Some("13")).unwrap(),
            "26.915.31945"
        );
        assert!(
            newer(
                "26.911.61220",
                &latest_release(&xml, Some("arm64"), Some("26.0")).unwrap()
            )
            .unwrap()
        );
    }

    #[test]
    fn windows_check_ignores_mac_only_hardware_and_system_filters() {
        let xml = feed(&[
            item("26.1120.50957", "<sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements><sparkle:minimumSystemVersion>14.0</sparkle:minimumSystemVersion>"),
            item("99.1.0", "<sparkle:channel>beta</sparkle:channel>"),
            item("26.1117.31558", "<sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>"),
        ].concat());
        assert_eq!(latest_release(&xml, None, None).unwrap(), "26.1120.50957");
        assert!(newer("26.1117.31558", &latest_release(&xml, None, None).unwrap()).unwrap());
    }

    #[test]
    fn uses_backend_feed_only_when_the_desktop_does() {
        let id = "0f8e2c4a-1b3d-4e5f-8a9b-0c1d2e3f4a5b";
        assert_eq!(
            backend_installation_id(&format!(
                r#"{{"backendAppcastEnabled":true,"installationId":"{id}"}}"#
            ))
            .as_deref(),
            Some(id)
        );
        for json in [
            format!(r#"{{"backendAppcastEnabled":false,"installationId":"{id}"}}"#),
            format!(r#"{{"installationId":"{id}"}}"#),
            r#"{"backendAppcastEnabled":true}"#.into(),
            r#"{"backendAppcastEnabled":true,"installationId":"a&b=c"}"#.into(),
            "not json".into(),
        ] {
            assert_eq!(backend_installation_id(&json), None, "{json}");
        }
    }

    #[test]
    fn backend_feed_url_matches_desktop_query() {
        let url = url::Url::parse(&backend_feed_url("abc-123", "26.1204.51411", "27.0")).unwrap();
        assert_eq!(
            url.origin().ascii_serialization(),
            "https://updates.oaistatic.com"
        );
        assert_eq!(url.path(), "/codex/app/appcast");
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["installation_id"], "abc-123");
        assert_eq!(query["app_version"], "26.1204.51411");
        assert_eq!(query["beta"], "false");
        assert_eq!(query["os-version"], "27.0.0");
        assert_eq!(query["plan_type"], "unknown");
        assert!(["arm64", "x64"].contains(&query["arch"].as_str()));
    }

    #[test]
    fn fails_explicitly_for_invalid_or_incompatible_feeds() {
        for xml in [
            "not xml".into(),
            feed(""),
            feed(&item("unknown", "")),
            feed(&item(
                "26.1.0",
                "<sparkle:hardwareRequirements>x86_64</sparkle:hardwareRequirements>",
            )),
        ] {
            assert!(latest_release(&xml, Some("arm64"), Some("26.0")).is_err());
        }
    }

    #[tokio::test]
    #[ignore = "read-only check of installed Codex desktop and official feed"]
    async fn live_codex_desktop_check() {
        let mut checked = 0;
        for app in ["/Applications/ChatGPT.app", "/Applications/Codex.app"] {
            for relative in [
                "Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
                "Contents/Resources/codex-cli/bin/codex",
                "Contents/Resources/codex",
            ] {
                let executable = Path::new(app).join(relative);
                if !executable.is_file() {
                    continue;
                }
                let actual = super::super::command(super::super::spec(
                    &executable,
                    vec!["--version".into()],
                    false,
                ))
                .await
                .unwrap();
                let version = super::super::version(&actual).unwrap().to_string();
                let i = super::super::tests::installation_for("codex", &executable, &version);
                let result = super::super::inspect(&i, &super::super::plan(&i))
                    .await
                    .unwrap();
                println!("{relative}: {}", serde_json::to_string(&result).unwrap());
                assert_eq!(result.status, "managed");
                assert!(!result.can_upgrade);
                assert_ne!(result.current_version, i.version);
                assert_eq!(result.desktop_version, result.current_version);
                assert!(result.latest_version.is_some());
                checked += 1;
            }
        }
        assert!(checked > 0, "no installed Codex desktop CLI found");
    }
}
