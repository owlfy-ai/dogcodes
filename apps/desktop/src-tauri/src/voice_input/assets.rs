use anyhow::{Context, Result, ensure};
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tauri::ipc::Channel;
use tokio::io::AsyncWriteExt;

const RUNTIME_TAG: &str = "b13171";
const MODEL_REPO: &str = "mradermacher/Qwen3-ASR-1.7B-GGUF";
const MODEL_REVISION: &str = "664b960e358348943aefcdc26b3cf09eff1fb0ac";
pub(super) const MODEL_ID: &str = "qwen3-asr-1.7b";
// Q4_K_M matched Q5_K_M on real dictation and decodes faster; Q3_K_M lost
// about 14 points of character accuracy on the same recording.
pub(super) const MODEL_FILES: [Asset; 2] = [
    Asset {
        name: "Qwen3-ASR-1.7B.Q4_K_M.gguf",
        bytes: 1_282_435_552,
        sha256: "3893b8926065bbff3da7586d21d8711a9b4fa4fa8f12cd0cefad58e31b2660b6",
    },
    Asset {
        name: "Qwen3-ASR-1.7B.mmproj-Q8_0.gguf",
        bytes: 355_709_472,
        sha256: "780b5b48dfbc23c219cc9d3da9fdaccc7da567fa661b3724d19bda50fbcfc8c3",
    },
];
/// Model files of earlier releases, removed once the current model is in place.
const RETIRED_MODEL_FILES: [&str; 2] = [
    "Qwen3-ASR-0.6B-Q8_0.gguf",
    "mmproj-Qwen3-ASR-0.6B-Q8_0.gguf",
];

// Upstream release assets are pinned by both URL and digest. Only these archives are executed.
const RUNTIMES: [(&str, &str, Asset); 6] = [
    (
        "macos",
        "aarch64",
        Asset {
            name: "llama-b13171-bin-macos-arm64.tar.gz",
            bytes: 17_281_988,
            sha256: "2aabc6be47f7287c30c734c6af2118a765b8e1db17bde84af3a34c134561d84b",
        },
    ),
    (
        "macos",
        "x86_64",
        Asset {
            name: "llama-b13171-bin-macos-x64.tar.gz",
            bytes: 12_864_698,
            sha256: "bae9cd399cb4d676a85c736edbc7c0ef4e186a5be615efd0b8d17bdaaff04b86",
        },
    ),
    (
        "windows",
        "aarch64",
        Asset {
            name: "llama-b13171-bin-win-cpu-arm64.zip",
            bytes: 13_681_975,
            sha256: "ce9979d10ef19cda45ffcec16fe32ccb390ab25b3316ddf2ccf4246cbbd12c98",
        },
    ),
    (
        "windows",
        "x86_64",
        Asset {
            name: "llama-b13171-bin-win-cpu-x64.zip",
            bytes: 25_741_203,
            sha256: "5d91f747a77f5418ba825ec7f6b7a51c31fdbada720a51ad6ba3c3982525fbef",
        },
    ),
    (
        "linux",
        "aarch64",
        Asset {
            name: "llama-b13171-bin-ubuntu-arm64.tar.gz",
            bytes: 19_460_825,
            sha256: "3e4742f96a224d3e28f5eddb9e35dbe69927e63f9abde50fd42231038c4e237d",
        },
    ),
    (
        "linux",
        "x86_64",
        Asset {
            name: "llama-b13171-bin-ubuntu-x64.tar.gz",
            bytes: 23_947_989,
            sha256: "9dfd06783e12d2d03db426fa77497f380acea847b8b3ce1c24b9d6b11b401e9b",
        },
    ),
];

#[derive(Clone, Copy)]
pub(super) struct Asset {
    pub name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    received: u64,
    total: u64,
}

pub(super) struct Assets {
    pub root: PathBuf,
    runtime: Asset,
}

impl Assets {
    pub fn for_platform(root: PathBuf) -> Option<Self> {
        let (_, _, runtime) = RUNTIMES
            .into_iter()
            .find(|(os, arch, _)| *os == std::env::consts::OS && *arch == std::env::consts::ARCH)?;
        Some(Self { root, runtime })
    }

    fn runtime_dir(&self) -> PathBuf {
        self.root.join(RUNTIME_TAG)
    }

    pub fn server(&self) -> PathBuf {
        self.runtime_dir().join(server_relative_path())
    }

    pub fn ready(&self) -> bool {
        self.server().is_file() && MODEL_FILES.iter().all(|asset| asset.present_in(&self.root))
    }

    /// Bytes `install` still has to fetch, skipping whatever is already in place.
    pub fn missing_bytes(&self) -> u64 {
        let runtime = if self.server().is_file() {
            0
        } else {
            self.runtime.bytes
        };
        runtime
            + MODEL_FILES
                .iter()
                .filter(|asset| !asset.present_in(&self.root))
                .map(|asset| asset.bytes)
                .sum::<u64>()
    }

    pub async fn install(&self, progress: Channel<Progress>) -> Result<()> {
        tokio::fs::create_dir_all(&self.root).await?;
        let client = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(20))
            .read_timeout(std::time::Duration::from_secs(45))
            .build()?;
        let mut stats = Progress {
            received: 0,
            total: self.runtime.bytes + MODEL_FILES.iter().map(|asset| asset.bytes).sum::<u64>(),
        };

        if self.server().is_file() {
            stats.received += self.runtime.bytes;
        } else {
            let staging = tempfile::tempdir_in(&self.root)?;
            self.runtime
                .download(
                    &client,
                    format!(
                        "https://github.com/ggml-org/llama.cpp/releases/download/{RUNTIME_TAG}/{}",
                        self.runtime.name
                    ),
                    &staging.path().join(self.runtime.name),
                    &progress,
                    stats,
                )
                .await?;
            let archive = staging.path().join(self.runtime.name);
            let dest = self.runtime_dir();
            tokio::task::spawn_blocking(move || {
                let extracted = staging.path().join("extracted");
                unpack_archive(&archive, &extracted)?;
                ensure!(
                    extracted.join(server_relative_path()).is_file(),
                    "llama-server missing in release"
                );
                if dest.exists() {
                    std::fs::remove_dir_all(&dest)?;
                }
                std::fs::rename(extracted, dest)?;
                Ok::<_, anyhow::Error>(())
            })
            .await??;
            stats.received += self.runtime.bytes;
        }

        for asset in MODEL_FILES {
            if !asset.present_in(&self.root) {
                let staging = tempfile::tempdir_in(&self.root)?;
                let temp = staging.path().join(asset.name);
                asset
                    .download(
                        &client,
                        format!(
                            "https://huggingface.co/{MODEL_REPO}/resolve/{MODEL_REVISION}/{}",
                            asset.name
                        ),
                        &temp,
                        &progress,
                        stats,
                    )
                    .await?;
                let dest = self.root.join(asset.name);
                if dest.exists() {
                    tokio::fs::remove_file(&dest).await?;
                }
                tokio::fs::rename(temp, dest).await?;
            }
            stats.received += asset.bytes;
            let _ = progress.send(stats);
        }
        for name in RETIRED_MODEL_FILES {
            let _ = tokio::fs::remove_file(self.root.join(name)).await;
        }
        Ok(())
    }
}

impl Asset {
    fn present_in(self, dir: &Path) -> bool {
        dir.join(self.name)
            .metadata()
            .is_ok_and(|entry| entry.is_file() && entry.len() == self.bytes)
    }

    async fn download(
        self,
        client: &Client,
        url: String,
        destination: &Path,
        progress: &Channel<Progress>,
        stats: Progress,
    ) -> Result<()> {
        let mut response = client.get(url).send().await?.error_for_status()?;
        let mut file = tokio::fs::File::create(destination).await?;
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut next_update = 0;
        while let Some(chunk) = response.chunk().await? {
            size += chunk.len() as u64;
            ensure!(size <= self.bytes, "unexpected size for {}", self.name);
            file.write_all(&chunk).await?;
            hash.update(&chunk);
            if size >= next_update {
                let _ = progress.send(Progress {
                    received: stats.received + size,
                    ..stats
                });
                next_update = size + 1024 * 1024;
            }
        }
        file.flush().await?;
        ensure!(
            size == self.bytes && hex::encode(hash.finalize()) == self.sha256,
            "download verification failed for {}",
            self.name
        );
        Ok(())
    }
}

fn server_relative_path() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from("llama-server.exe")
    } else {
        Path::new(&format!("llama-{RUNTIME_TAG}")).join("llama-server")
    }
}

#[cfg(not(windows))]
fn unpack_archive(archive: &Path, destination: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    tar::Archive::new(flate2::read::GzDecoder::new(file))
        .unpack(destination)
        .context("unpack llama.cpp runtime")
}

#[cfg(windows)]
fn unpack_archive(archive: &Path, destination: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    zip::ZipArchive::new(file)?
        .extract(destination)
        .context("unpack llama.cpp runtime")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloads the pinned model into `DOGCODES_TEST_ASR_DIR` and checks that
    /// files of the retired model there are removed.
    #[tokio::test]
    #[ignore = "downloads the speech model"]
    async fn install_fetches_the_pinned_model_and_retires_old_files() {
        let assets =
            Assets::for_platform(std::env::var_os("DOGCODES_TEST_ASR_DIR").unwrap().into())
                .unwrap();
        std::fs::create_dir_all(&assets.root).unwrap();
        for name in RETIRED_MODEL_FILES {
            std::fs::write(assets.root.join(name), b"old").unwrap();
        }
        assets.install(Channel::new(|_| Ok(()))).await.unwrap();
        assert!(assets.ready());
        assert_eq!(assets.missing_bytes(), 0);
        for name in RETIRED_MODEL_FILES {
            assert!(!assets.root.join(name).exists(), "{name} kept");
        }
    }
}
