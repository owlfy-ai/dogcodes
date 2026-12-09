//! Codex's official standalone installer layout:
//! `$CODEX_HOME/packages/standalone/{current -> releases/<version>-<target>}`.
use agent_runtime::ProcessSpec;
use std::path::{Path, PathBuf};

pub struct Install {
    codex_home: PathBuf,
    /// Reaches the executable through `current`, so it survives a version change.
    pub launcher: PathBuf,
}

/// Only the selected release qualifies: `codex update` moves `current`, so upgrading
/// any other release could never take effect for that installation.
/// Windows uses a different installer and is not recognized here.
pub fn install(executable: &Path) -> Option<Install> {
    if cfg!(windows) {
        return None;
    }
    let real = executable.canonicalize().ok()?;
    let releases = real
        .ancestors()
        .find(|p| p.ends_with("packages/standalone/releases"))?;
    let root = releases.parent()?;
    let current = root.join("current");
    let release = current.canonicalize().ok()?;
    if release.parent() != Some(releases) {
        return None;
    }
    let relative = real.strip_prefix(&release).ok()?;
    Some(Install {
        codex_home: root.parent()?.parent()?.to_path_buf(),
        launcher: current.join(relative),
    })
}

/// Keep the updater on this installation's home, and never let it wait for input.
pub fn configure(install: &Install, mut spec: ProcessSpec) -> Result<ProcessSpec, String> {
    spec.env_overrides
        .insert("CODEX_HOME".into(), install.codex_home.clone().into());
    spec.env_overrides
        .insert("CODEX_NON_INTERACTIVE".into(), "1".into());
    // The installer edits the shell profile when its bin directory is not on PATH,
    // which is normally the case for an app launched from the desktop.
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths(
            std::env::split_paths(&inherited).chain([home.join(".local/bin")]),
        )
        .map_err(|_| "backendText.updatePathChanged")?;
        spec.env_overrides.insert("PATH".into(), path);
    }
    Ok(spec)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::updates::{
        Plan, base, complete_check, install_spec, plan, stable_launcher, tests::installation_for,
    };
    use std::os::unix::fs::symlink;

    fn release(root: &Path, version: &str) -> PathBuf {
        let path = root.join(format!("releases/{version}-aarch64-apple-darwin/bin/codex"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        path
    }

    #[test]
    fn selected_release_upgrades_in_place_and_its_launcher_follows_the_new_version() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap().join("codex home");
        let root = home.join("packages/standalone");
        let old = release(&root, "0.172.0");
        let current = root.join("current");
        symlink(root.join("releases/0.172.0-aarch64-apple-darwin"), &current).unwrap();
        let visible = tmp.path().join("codex");
        symlink(current.join("bin/codex"), &visible).unwrap();

        for path in [&old, &visible] {
            let i = installation_for("codex", path, "0.172.0");
            let p = plan(&i);
            assert!(matches!(p, Plan::Native(_)));
            let checked = complete_check(base(&i), "0.173.0".into(), true).unwrap();
            assert!(checked.can_upgrade);
            let s = install_spec(&i, &p, "0.173.0").unwrap();
            assert_eq!(s.args, ["update"]);
            assert_eq!(s.env_overrides["CODEX_HOME"], home.as_os_str());
            assert_eq!(s.env_overrides["CODEX_NON_INTERACTIVE"], "1");
        }

        let launcher = stable_launcher(&installation_for("codex", &old, "0.172.0"));
        let new = release(&root, "0.173.0");
        std::fs::remove_file(&current).unwrap();
        symlink(root.join("releases/0.173.0-aarch64-apple-darwin"), &current).unwrap();
        assert_eq!(launcher.canonicalize().unwrap(), new);
        // The old release is no longer selected, so it must not be offered an upgrade.
        assert!(matches!(
            plan(&installation_for("codex", &old, "0.172.0")),
            Plan::Unsupported
        ));
    }

    #[test]
    fn other_locations_stay_unsupported() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bin/codex");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        let i = installation_for("codex", &path, "0.172.0");
        assert!(matches!(plan(&i), Plan::Unsupported));
        assert!(install_spec(&i, &Plan::Native("test"), "0.173.0").is_err());
    }
}
