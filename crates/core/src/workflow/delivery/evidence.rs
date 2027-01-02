//! Screenshots are private per delivery. Only content hashes enter projections.
//! Normalizing the pixels strips metadata and bounds the review attachment size.
use super::{Delivery, Workflow, invalid};
use crate::CoreError;
use agent_domain::{AttachmentIntegrity, PromptAttachment};
use agent_protocol::workflow::{Check, NodeKind, Requirement, Verification};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(super) type Shots = BTreeMap<String, String>;

pub(super) struct Staging(PathBuf);
impl Staging {
    pub fn create(root: &Path) -> Result<Self, String> {
        let dir = root.join(".dogcodes-evidence");
        std::fs::create_dir(&dir).map_err(|_| "unavailable: evidence staging directory")?;
        Ok(Self(dir))
    }

    pub async fn collect(
        &self,
        d: &Delivery,
        tags: &[String],
        shots: &mut Shots,
    ) -> Result<(), String> {
        let mut problem = None;
        for tag in tags {
            let file = self.0.join(format!("{tag}.png"));
            if !file.exists() {
                continue;
            }
            let parent = PathBuf::from(&d.directory);
            let (hash, blank, width, height) =
                tokio::task::spawn_blocking(move || store(&parent, &file))
                    .await
                    .map_err(|_| "unavailable: screenshot processing")??;
            shots.insert(tag.clone(), hash);
            if blank {
                problem = Some(format!(
                    "{tag} blank screenshot ({width}x{height}). Check rendering and loading state."
                ));
            }
        }
        problem.map_or(Ok(()), Err)
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        // This directory was created exclusively above. Never delete project files on collision.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn file_for(directory: &Path, hash: &str) -> PathBuf {
    directory.join(format!("screen-{hash}.jpg"))
}

fn store(parent: &Path, file: &Path) -> Result<(String, bool, u32, u32), String> {
    use image::{ImageReader, codecs::jpeg::JpegEncoder};
    use std::io::Read;
    let invalid = "unavailable: invalid screenshot";
    if file.canonicalize().ok().as_deref() != Some(file) || !file.is_file() {
        return Err(invalid.into());
    }
    let mut bytes = vec![];
    std::fs::File::open(file)
        .map_err(|_| invalid)?
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(invalid.into());
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| invalid)?;
    let mut limits = image::Limits::default();
    limits.max_image_height = Some(8192);
    limits.max_image_width = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| invalid)?;
    let (width, height) = (image.width(), image.height());
    let rgb = if width.max(height) > 1600 {
        image.thumbnail(1600, 1600)
    } else {
        image
    }
    .to_rgb8();
    let first = rgb.get_pixel(0, 0);
    let blank = width.min(height) < 32
        || !rgb
            .pixels()
            .any(|p| p.0.iter().zip(first.0).any(|(a, b)| a.abs_diff(b) > 12));
    let mut jpg = vec![];
    JpegEncoder::new_with_quality(&mut jpg, 88)
        .encode_image(&rgb)
        .map_err(|_| invalid)?;
    let hash = hex::encode(Sha256::digest(&jpg));
    let dest = file_for(parent, &hash);
    if !dest.exists() {
        use std::io::Write;
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|_| invalid)?;
        tmp.write_all(&jpg).map_err(|_| invalid)?;
        tmp.persist_noclobber(&dest).map_err(|_| invalid)?;
    }
    Ok((hash, blank, width, height))
}

pub(super) fn valid(p: &super::Plan, v: &Verification) -> bool {
    if v.check != Check::Acceptance || p.delivery.as_ref().is_none_or(|d| d.ui_runtime.is_none()) {
        return v.screenshots.is_empty();
    }
    let Some(s) = p.supervision.as_ref() else {
        return false;
    };
    let mut required = 0;
    for (i, c) in s.criteria.iter().enumerate() {
        if matches!(c.kind, Requirement::Ui | Requirement::Explore) {
            required += 1;
            if v.exit == Some(0) && !v.screenshots.contains_key(&format!("DC{:02}", i + 1)) {
                return false;
            }
        }
    }
    v.screenshots.len() <= required
        && v.screenshots.iter().all(|(id, hash)| {
            hash.len() == 64
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
                && s.criteria.iter().enumerate().any(|(i, c)| {
                    matches!(c.kind, Requirement::Ui | Requirement::Explore)
                        && *id == format!("DC{:02}", i + 1)
                })
        })
}

pub(in crate::workflow) fn current(d: &Delivery) -> Option<&Shots> {
    d.checks
        .iter()
        .find(|v| {
            v.check == Check::Acceptance
                && v.round == d.round
                && v.head == d.head
                && v.exit == Some(0)
        })
        .map(|v| &v.screenshots)
}

async fn attachment(d: &Delivery, id: &str, hash: &str) -> Result<PromptAttachment, CoreError> {
    let path = file_for(Path::new(&d.directory), hash);
    let error = || invalid("invalid screenshot evidence");
    if hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || tokio::fs::canonicalize(&path).await.ok().as_ref() != Some(&path)
    {
        return Err(error());
    }
    let metadata = tokio::fs::metadata(&path).await.map_err(|_| error())?;
    if !metadata.is_file() || metadata.len() > 5 * 1024 * 1024 {
        return Err(error());
    }
    Ok(PromptAttachment {
        name: format!("{id}.jpg"),
        path: path.to_string_lossy().into_owned(),
        mime_type: "image/jpeg".into(),
        integrity: Some(AttachmentIntegrity {
            sha256: hash.to_owned(),
            byte_length: metadata.len(),
        }),
        delivered_path: None,
    })
}

pub(in crate::workflow) async fn review(
    w: &Workflow,
    kind: NodeKind,
) -> Result<Vec<PromptAttachment>, CoreError> {
    let mut attachments = vec![];
    if kind == NodeKind::Review
        && let Some(d) = &w.delivery
        && let Some(shots) = current(d)
    {
        for (id, hash) in shots {
            attachments.push(attachment(d, id, hash).await?);
        }
    }
    Ok(attachments)
}

pub(in crate::workflow) async fn read(
    w: &Workflow,
    head: &str,
    round: u16,
    tag: &str,
) -> Result<String, CoreError> {
    let d = w
        .delivery
        .as_ref()
        .ok_or_else(|| invalid("missing delivery"))?;
    let hash = d
        .checks
        .iter()
        .find(|v| v.head == head && v.round == round && v.check == Check::Acceptance)
        .and_then(|v| v.screenshots.get(tag))
        .ok_or_else(|| invalid("missing screenshot"))?;
    let file = attachment(d, tag, hash).await?;
    driver_api::attachments::image_data(&file)
        .await
        .map_err(|_| invalid("screenshot integrity mismatch"))
}

pub(super) fn covered(shots: &Shots, visual: &BTreeMap<String, String>) -> bool {
    shots.len() == visual.len()
        && shots.keys().all(|id| {
            visual
                .get(id)
                .is_some_and(|note| (4..=1000).contains(&note.trim().chars().count()))
        })
}

pub(in crate::workflow) async fn verify_current(w: &Workflow) -> Result<(), CoreError> {
    let items = review(w, NodeKind::Review).await?;
    driver_api::attachments::validate(&items)
        .await
        .map_err(|_| invalid("screenshot integrity mismatch"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_needs_one_observation_per_case() {
        let shots = Shots::from([("DC01".into(), "a".repeat(64))]);
        assert!(!covered(&shots, &Shots::new()));
        assert!(!covered(
            &shots,
            &Shots::from([("DC01".into(), "ok".into())])
        ));
        assert!(!covered(
            &shots,
            &Shots::from([("DC02".into(), "账户入口可见".into())])
        ));
        assert!(covered(
            &shots,
            &Shots::from([("DC01".into(), "账户入口可见".into())])
        ));
    }
    #[tokio::test]
    async fn normalization_blank_detection_and_tampering() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().canonicalize().unwrap();
        let stage = Staging::create(&parent).unwrap();
        assert!(Staging::create(&parent).is_err());
        let path = stage.0.join("DC01.png");
        let mut image = image::RgbImage::new(1800, 100);
        image.save(&path).unwrap();
        assert!(store(&parent, &path).unwrap().1);
        for p in image.pixels_mut().take(90000) {
            p.0 = [240, 240, 240];
        }
        image.save(&path).unwrap();
        let (hash, blank, _, _) = store(&parent, &path).unwrap();
        assert!(!blank);
        let file = file_for(&parent, &hash);
        assert_eq!(image::image_dimensions(&file).unwrap().0, 1600);
        let d = Delivery {
            test_profile: None,
            directory: parent.to_string_lossy().into_owned(),
            adopted: None,
            head: "a".repeat(40),
            revisions: vec![],
            round: 1,
            pending: std::collections::BTreeSet::new(),
            checks: vec![],
            checking: false,
            rework_owners: std::collections::BTreeSet::new(),
            feedback: vec![],
            issue: None,
            ready: false,
        };
        let item = attachment(&d, "DC01", &hash).await.unwrap();
        assert!(
            driver_api::attachments::image_data(&item)
                .await
                .unwrap()
                .starts_with("/9j/")
        );
        std::fs::write(&file, b"modified").unwrap();
        assert!(driver_api::attachments::validate(&[item]).await.is_err());
        drop(stage);
        assert!(!path.exists());
    }
}
