//! Stage reviewed source outside the checkout, never launch a project binary here.
use std::path::Path;

pub(super) fn stage(root: &Path, task: &str) -> std::io::Result<std::path::PathBuf> {
    if root.canonicalize()? != root {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let files = [
        (
            "README.md",
            include_str!("../../../../scripts/native-acceptance/README.md"),
        ),
        (
            "run.py",
            include_str!("../../../../scripts/native-acceptance/run.py"),
        ),
        (
            "window.m",
            include_str!("../../../../scripts/native-acceptance/window.m"),
        ),
        (
            "build.sh",
            include_str!("../../../../scripts/native-acceptance/build.sh"),
        ),
    ];
    // Both prompt fingerprinting and submission must resolve the same path,
    // including after a restart. Never trust a pre-existing copy blindly.
    use sha2::{Digest, Sha256};
    let target = root.join(format!("native-test-{:x}", Sha256::digest(task.as_bytes())));
    if !target.try_exists()? {
        let dir = tempfile::Builder::new()
            .prefix(".native-")
            .tempdir_in(root)?;
        for (name, contents) in files {
            std::fs::write(dir.path().join(name), contents)?;
        }
        if let Err(err) = std::fs::rename(dir.path(), &target) {
            if !target.try_exists()? {
                return Err(err);
            }
        }
    }
    if !target.symlink_metadata()?.is_dir() || target.read_dir()?.count() != files.len() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    for (name, contents) in files {
        let path = target.join(name);
        let meta = path.symlink_metadata()?;
        if !meta.is_file()
            || meta.len() != contents.len() as u64
            || std::fs::read(path)? != contents.as_bytes()
        {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
    }
    Ok(target)
}

#[test]
fn fixture_tools_are_private_and_outside_the_checkout() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().canonicalize().unwrap();
    let kit = stage(&path, "one").unwrap();
    assert!(kit.join("run.py").is_file());
    assert_eq!(kit, stage(&path, "one").unwrap());
    assert_ne!(kit, stage(&path, "two").unwrap());
    std::fs::write(kit.join("run.py"), "changed").unwrap();
    assert!(stage(&path, "one").is_err());
}
