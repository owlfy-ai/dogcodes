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
const RUNTIMES: [Runtime; 6] = [
    Runtime {
        os: "macos",
        arch: "aarch64",
        vulkan: false,
        archive: Asset {
            name: "llama-b13171-bin-macos-arm64.tar.gz",
            bytes: 17_281_988,
            sha256: "2aabc6be47f7287c30c734c6af2118a765b8e1db17bde84af3a34c134561d84b",
        },
    },
    Runtime {
        os: "macos",
        arch: "x86_64",
        vulkan: false,
        archive: Asset {
            name: "llama-b13171-bin-macos-x64.tar.gz",
            bytes: 12_864_698,
            sha256: "bae9cd399cb4d676a85c736edbc7c0ef4e186a5be615efd0b8d17bdaaff04b86",
        },
    },
    Runtime {
        os: "windows",
        arch: "aarch64",
        vulkan: false,
        archive: Asset {
            name: "llama-b13171-bin-win-cpu-arm64.zip",
            bytes: 13_681_975,
            sha256: "ce9979d10ef19cda45ffcec16fe32ccb390ab25b3316ddf2ccf4246cbbd12c98",
        },
    },
    Runtime {
        os: "windows",
        arch: "x86_64",
        vulkan: true,
        archive: Asset {
            name: "llama-b13171-bin-win-vulkan-x64.zip",
            bytes: 39_010_051,
            sha256: "71436f810fce3195ce5f90603184cc14da31f5401c60d1624ef8c723ff74a0cd",
        },
    },
    Runtime {
        os: "linux",
        arch: "aarch64",
        vulkan: false,
        archive: Asset {
            name: "llama-b13171-bin-ubuntu-arm64.tar.gz",
            bytes: 19_460_825,
            sha256: "3e4742f96a224d3e28f5eddb9e35dbe69927e63f9abde50fd42231038c4e237d",
        },
    },
    Runtime {
        os: "linux",
        arch: "x86_64",
        vulkan: true,
        archive: Asset {
            name: "llama-b13171-bin-ubuntu-vulkan-x64.tar.gz",
            bytes: 36_947_787,
            sha256: "40233e459624654c2d05cc4e43df51c3072be4ac255e3d83e69380fe1a2708b0",
        },
    },
];

/// A llama.cpp release build for one platform.
#[derive(Clone, Copy)]
struct Runtime {
    os: &'static str,
    arch: &'static str,
    /// Whether the build carries the Vulkan backend as a library it loads at startup.
    vulkan: bool,
    archive: Asset,
}

impl Runtime {
    /// Builds go to different folders, so a CPU build left by an earlier
    /// release is not taken for the Vulkan one.
    fn dir(self) -> &'static str {
        if self.vulkan { VULKAN_DIR } else { RUNTIME_TAG }
    }
}

const VULKAN_DIR: &str = "b13171-vulkan";
/// Where a Vulkan build keeps its copy without the Vulkan backend.
const CPU_ONLY_DIR: &str = "cpu-only";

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

#[derive(Clone)]
pub(super) struct Assets {
    pub root: PathBuf,
    runtime: Runtime,
}

impl Assets {
    pub fn for_platform(root: PathBuf) -> Option<Self> {
        let runtime = RUNTIMES.into_iter().find(|runtime| {
            runtime.os == std::env::consts::OS && runtime.arch == std::env::consts::ARCH
        })?;
        Some(Self { root, runtime })
    }

    fn runtime_dir(&self) -> PathBuf {
        self.root.join(self.runtime.dir())
    }

    /// Whether the runtime can use the GPU through Vulkan.
    pub fn vulkan(&self) -> bool {
        self.runtime.vulkan
    }

    /// A llama-server that cannot load the Vulkan backend, made on first use
    /// from the installed runtime. A Vulkan build loads every backend it
    /// finds next to the executable before it reads `--device none`, so a
    /// driver that crashes on load would take the CPU fallback down too.
    pub fn cpu_only_server(&self) -> Result<PathBuf> {
        let server = self.server();
        if !self.runtime.vulkan {
            return Ok(server);
        }
        let name = server.file_name().context("llama-server file name")?;
        let dest = self.runtime_dir().join(CPU_ONLY_DIR);
        if dest.join(name).is_file() {
            return Ok(dest.join(name));
        }
        let staging = tempfile::tempdir_in(self.runtime_dir())?;
        copy_without_vulkan(
            server.parent().context("missing llama-server directory")?,
            staging.path(),
        )?;
        if dest.exists() {
            std::fs::remove_dir_all(&dest)?;
        }
        std::fs::rename(staging.keep(), &dest)?;
        Ok(dest.join(name))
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
            self.runtime.archive.bytes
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
            total: self.runtime.archive.bytes
                + MODEL_FILES.iter().map(|asset| asset.bytes).sum::<u64>(),
        };

        if self.server().is_file() {
            stats.received += self.runtime.archive.bytes;
        } else {
            let staging = tempfile::tempdir_in(&self.root)?;
            self.runtime
                .archive
                .download(
                    &client,
                    format!(
                        "https://github.com/ggml-org/llama.cpp/releases/download/{RUNTIME_TAG}/{}",
                        self.runtime.archive.name
                    ),
                    &staging.path().join(self.runtime.archive.name),
                    &progress,
                    stats,
                )
                .await?;
            let archive = staging.path().join(self.runtime.archive.name);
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
            stats.received += self.runtime.archive.bytes;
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
        for dir in [RUNTIME_TAG, VULKAN_DIR] {
            if dir != self.runtime.dir() {
                let _ = tokio::fs::remove_dir_all(self.root.join(dir)).await;
            }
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

/// Copies the runtime in `source` to `dest`, leaving out the Vulkan backend.
/// Files are hard-linked where the file system allows it.
fn copy_without_vulkan(source: &Path, dest: &Path) -> Result<()> {
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        let kind = entry.file_type()?;
        let to = dest.join(&name);
        if is_vulkan_backend(&name.to_string_lossy()) || kind.is_dir() {
            continue;
        }
        if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(entry.path())?, &to)?;
            #[cfg(not(unix))]
            std::fs::copy(entry.path(), &to)?;
        } else if std::fs::hard_link(entry.path(), &to).is_err() {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// ggml loads a backend from any `[lib]ggml-<name>-*` or `[lib]ggml-<name>` library.
fn is_vulkan_backend(file: &str) -> bool {
    let file = file.strip_prefix("lib").unwrap_or(file);
    file.strip_prefix("ggml-vulkan")
        .is_some_and(|rest| rest.starts_with(['.', '-']))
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

    #[test]
    fn x64_windows_and_linux_use_vulkan_builds_and_arm64_windows_stays_on_cpu() {
        let runtime = |os: &str, arch: &str| {
            RUNTIMES
                .into_iter()
                .find(|runtime| runtime.os == os && runtime.arch == arch)
                .unwrap()
        };
        assert!(runtime("windows", "x86_64").vulkan);
        assert!(runtime("linux", "x86_64").vulkan);
        let arm = runtime("windows", "aarch64");
        assert!(!arm.vulkan && arm.archive.name.contains("-cpu-"));
        assert!(!runtime("macos", "aarch64").vulkan);
        for runtime in RUNTIMES {
            assert!(runtime.archive.name.contains(RUNTIME_TAG));
            assert_eq!(runtime.archive.name.contains("vulkan"), runtime.vulkan);
            assert!(runtime.dir().starts_with(RUNTIME_TAG));
        }
    }

    #[test]
    fn vulkan_backend_libraries_are_recognized_by_ggml_names() {
        for name in [
            "ggml-vulkan.dll",
            "libggml-vulkan.so",
            "ggml-vulkan-x64.dll",
        ] {
            assert!(is_vulkan_backend(name), "{name}");
        }
        for name in [
            "ggml-cpu-haswell.dll",
            "libggml-base.so.1",
            "llama-server.exe",
            "vulkan-1.dll",
            "ggml-vulkanish.dll",
        ] {
            assert!(!is_vulkan_backend(name), "{name}");
        }
    }

    #[test]
    fn cpu_only_server_is_the_runtime_without_its_vulkan_backend() {
        let temp = tempfile::tempdir().unwrap();
        let vulkan = RUNTIMES.into_iter().find(|runtime| runtime.vulkan).unwrap();
        let assets = Assets {
            root: temp.path().to_owned(),
            runtime: vulkan,
        };
        let dir = assets.server().parent().unwrap().to_owned();
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "ggml-cpu-haswell.dll",
            "ggml-vulkan.dll",
            "libggml-vulkan.so",
        ] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        std::fs::write(assets.server(), b"server").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("ggml-cpu-haswell.dll", dir.join("libggml.so.1")).unwrap();

        let server = assets.cpu_only_server().unwrap();
        let cpu = server.parent().unwrap();
        assert_eq!(cpu, assets.runtime_dir().join(CPU_ONLY_DIR));
        assert_eq!(std::fs::read(&server).unwrap(), b"server");
        assert!(cpu.join("ggml-cpu-haswell.dll").is_file());
        assert!(!cpu.join("ggml-vulkan.dll").exists());
        assert!(!cpu.join("libggml-vulkan.so").exists());
        #[cfg(unix)]
        assert_eq!(
            std::fs::read(cpu.join("libggml.so.1")).unwrap(),
            b"ggml-cpu-haswell.dll"
        );
        // Made once, then reused.
        assert_eq!(assets.cpu_only_server().unwrap(), server);

        let plain = Assets {
            root: temp.path().to_owned(),
            runtime: RUNTIMES
                .into_iter()
                .find(|runtime| !runtime.vulkan)
                .unwrap(),
        };
        assert_eq!(plain.cpu_only_server().unwrap(), plain.server());
    }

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
