//! Manual reversible compaction of owned, adopted deliveries only. The event
//! log, task transcripts and reports live outside this directory.
use super::invalid;
use crate::{Core, CoreError};
use agent_domain::WorkflowId;
use agent_protocol::workflow::{Status, Workflow};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Inspect,
    Keep,
    Release,
    Archive,
    Restore,
}

fn protected(w: &Workflow, flows: &[Workflow]) -> bool {
    w.status != Status::Completed
        || w.occupied() != 0
        || w.delivery
            .as_ref()
            .is_none_or(|d| !d.ready || d.checking || d.adopted.as_ref() != Some(&d.head))
        || flows.iter().any(|other| {
            !other.finished()
                && (other
                    .plan
                    .supervision
                    .as_ref()
                    .is_some_and(|s| s.companions.iter().any(|c| c.id == w.id))
                    || other
                        .desk
                        .as_ref()
                        .is_some_and(|d| d.imports.iter().any(|i| i.id == w.id)))
        })
}

impl Core {
    pub(super) async fn workspace_storage(
        &self,
        id: &WorkflowId,
        version: u64,
        op: Operation,
    ) -> Result<Value, CoreError> {
        let _lock = self.workflow_adoption.lock().await;
        let w = self.workflow(id).await?;
        if w.version != version {
            return Err(invalid("workspace version changed"));
        }
        let d = w.delivery.as_ref().ok_or_else(|| invalid("no workspace"))?;
        let root = self
            .draft_root
            .as_ref()
            .and_then(|p| p.parent())
            .ok_or_else(|| invalid("private storage unavailable"))?
            .join("deliveries");
        let dir = PathBuf::from(&d.directory);
        let key = id.to_string();
        let blocked = protected(&w, &self.repository.workflows(true).await?);
        tokio::task::spawn_blocking(move || operate(&root, &dir, &key, op, blocked))
            .await
            .map_err(|_| invalid("workspace operation failed"))?
            .map_err(|_| invalid("workspace protected, changed or unavailable"))
    }
}

fn reject() -> io::Error {
    io::Error::other("not an owned archive")
}
fn size(path: &Path) -> io::Result<u64> {
    let mut stack = vec![path.to_owned()];
    let mut total = 0u64;
    while let Some(next) = stack.pop() {
        let md = fs::symlink_metadata(&next)?;
        if md.is_dir() {
            for entry in fs::read_dir(next)? {
                stack.push(entry?.path());
            }
        } else {
            total = total.saturating_add(md.len());
        }
    }
    Ok(total)
}
fn digest(file: &mut File) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    Ok(hash.finalize().into())
}

fn pack(dir: &Path, dest: &Path) -> io::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().ok_or_else(reject)?)?;
    let mut tape = tar::Builder::new(GzEncoder::new(tmp.as_file_mut(), Compression::fast()));
    tape.follow_symlinks(false);
    tape.append_dir_all("workspace", dir)?;
    tape.into_inner()?.finish()?;
    tmp.as_file_mut().sync_all()?;
    // Read the sealed bytes again. Store digest alongside data in one atomic file.
    let hash = digest(&mut tmp.reopen()?)?;
    tmp.write_all(&hash)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dest).map_err(|e| e.error)?;
    Ok(())
}
fn unpack(src: &Path, dir: &Path) -> io::Result<()> {
    use std::io::Seek;
    if !src.symlink_metadata()?.is_file() || dir.symlink_metadata().is_ok() {
        return Err(reject());
    }
    let mut file = File::open(src)?;
    let len = file.metadata()?.len().checked_sub(32).ok_or_else(reject)?;
    let mut sha = Sha256::new();
    io::copy(&mut Read::by_ref(&mut file).take(len), &mut sha)?;
    let mut saved = [0; 32];
    file.read_exact(&mut saved)?;
    if sha.finalize()[..] != saved {
        return Err(reject());
    }
    file.rewind()?;
    let temp = tempfile::tempdir_in(dir.parent().ok_or_else(reject)?)?;
    let mut tape = tar::Archive::new(GzDecoder::new(file.take(len)));
    tape.set_mask(0o6000);
    tape.unpack(temp.path())?;
    let result = temp.path().join("workspace");
    if !result.symlink_metadata()?.is_dir()
        || !result.join("objects.git").symlink_metadata()?.is_dir()
    {
        return Err(reject());
    }
    fs::rename(result, dir)?;
    fs::remove_file(src)
}

fn operate(root: &Path, dir: &Path, key: &str, op: Operation, blocked: bool) -> io::Result<Value> {
    if root.is_symlink()
        || dir.parent() != Some(root.canonicalize()?.as_path())
        || !dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("dogcodes-delivery-"))
        || dir.is_symlink()
    {
        return Err(reject());
    }
    let keep = root.join(format!(".{key}.keep"));
    let packed = root.join(format!(".{key}.archive"));
    if keep.is_symlink() || packed.is_symlink() {
        return Err(reject());
    }
    match op {
        Operation::Inspect => (),
        Operation::Keep => {
            if !keep.exists() {
                File::create_new(&keep)?;
            }
        }
        Operation::Release => {
            if keep.exists() {
                fs::remove_file(&keep)?;
            }
        }
        Operation::Archive => {
            if blocked || keep.exists() || !dir.join("objects.git").symlink_metadata()?.is_dir() {
                return Err(reject());
            }
            // Seal a complete backup before detaching the live name. Never
            // replace a pre-existing archive after an interrupted transition.
            let stage = tempfile::tempdir_in(root)?;
            // After a crash both the restored directory and the previous seal
            // can exist. Retain the seal without replacing any existing backup.
            if packed.try_exists()? {
                if !packed.symlink_metadata()?.is_file() {
                    return Err(reject());
                }
                let backup = root.join(format!(".{key}.{}.archive", uuid::Uuid::new_v4()));
                fs::hard_link(&packed, backup)?;
                fs::remove_file(&packed)?;
            }
            pack(dir, &packed)?;
            let moved = stage.path().join("workspace");
            if let Err(err) = fs::rename(dir, &moved) {
                fs::remove_file(&packed)?;
                return Err(err);
            }
            stage.close()?;
        }
        Operation::Restore => unpack(&packed, dir)?,
    }
    let archived = packed.is_file() && !dir.exists();
    let bytes = if archived { size(&packed)? } else { size(dir)? };
    Ok(json!({"bytes":bytes,"archived":archived,"kept":keep.exists(),"protected":blocked}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_is_reversible_bounded_and_tamper_evident() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let dir = root.join("dogcodes-delivery-test");
        fs::create_dir_all(dir.join("objects.git")).unwrap();
        fs::write(dir.join("file"), vec![3; 65_536]).unwrap();
        let call = |op, blocked| operate(&root, &dir, "example", op, blocked);
        assert!(call(Operation::Archive, true).is_err());
        assert_eq!(call(Operation::Keep, false).unwrap()["kept"], true);
        assert!(call(Operation::Archive, false).is_err());
        call(Operation::Release, false).unwrap();
        pack(&dir, &root.join(".example.archive")).unwrap();
        let report = call(Operation::Archive, false).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        assert!(report["bytes"].as_u64().unwrap() < 65536);
        assert_eq!(report["archived"], true);
        assert!(!dir.exists());
        assert_eq!(call(Operation::Restore, false).unwrap()["bytes"], 65536);
        assert_eq!(fs::read(dir.join("file")).unwrap(), vec![3; 65536]);
        call(Operation::Archive, false).unwrap();
        fs::write(root.join(".example.archive"), [0u8; 36]).unwrap();
        assert!(call(Operation::Restore, false).is_err());
        assert!(!dir.exists());
        assert!(operate(&root, &root, "example", Operation::Archive, false).is_err());
    }
}
