use super::assets::{Assets, MODEL_FILES, MODEL_ID};
use anyhow::{Context, Result, bail};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::collections::HashSet;
use std::net::{Ipv4Addr, TcpListener};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::process::{Child, Command};

#[derive(Deserialize)]
struct Transcript {
    text: String,
}

pub(super) fn hotword_prompt(words: &[String], automatic: &[String]) -> Result<Option<String>> {
    let mut seen = HashSet::new();
    let mut words = words
        .iter()
        .map(|word| word.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|word| !word.is_empty() && seen.insert(word.to_lowercase()))
        .collect::<Vec<_>>();
    if words.len() > 100
        || words.iter().any(|word| word.chars().count() > 64)
        || words.iter().map(|word| word.chars().count()).sum::<usize>() > 2000
    {
        bail!("hotword list exceeds the limit");
    }
    // Manual entries always win. A large or malformed provider catalogue
    // should never make an otherwise valid recording fail.
    // Count separators as well. Automatic vocabulary uses the remaining
    // prompt space even when all 100 manual slots have been filled.
    let mut remaining =
        2200usize.saturating_sub(words.iter().map(|w| w.chars().count() + 2).sum::<usize>());
    for raw in automatic {
        if remaining < 3 {
            break;
        }
        if raw.chars().any(char::is_control) {
            continue;
        }
        let word = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let length = word.chars().count();
        if (1..=64).contains(&length) && length + 2 <= remaining && seen.insert(word.to_lowercase())
        {
            words.push(word);
            remaining -= length + 2;
        }
    }
    Ok((!words.is_empty()).then(|| format!("Vocabulary: {}.", words.join(", "))))
}

/// Set once a Vulkan GPU has failed, so the rest of this app run uses the CPU
/// and a bad driver is not tried again for every recording.
static GPU_FAILED: AtomicBool = AtomicBool::new(false);
/// Set once the GPU has given a usable transcript, or the CPU agreed with its
/// empty one, so an empty result is no longer a reason to doubt it.
static GPU_TRUSTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    /// What the runtime picks itself: Metal on Apple Silicon.
    Native,
    Vulkan,
    Cpu,
}

/// A llama-server kept alive across recordings, so each one does not pay the
/// model load. On a Vulkan runtime it starts on the GPU and moves itself to
/// the CPU when the GPU fails.
pub(super) struct Server {
    assets: Assets,
    process: std::sync::Mutex<Arc<Process>>,
    /// Held while the GPU process is being replaced.
    switching: tokio::sync::Mutex<()>,
}

impl Server {
    pub async fn start(assets: &Assets) -> Result<Self> {
        let backend = if !assets.vulkan() {
            Backend::Native
        } else if GPU_FAILED.load(Ordering::SeqCst) {
            Backend::Cpu
        } else {
            Backend::Vulkan
        };
        let process = match Process::start(assets, backend).await {
            Ok(process) => process,
            Err(error) if backend == Backend::Vulkan => {
                gpu_failed(&error);
                Process::start(assets, Backend::Cpu).await?
            }
            Err(error) => return Err(error),
        };
        Ok(Self {
            assets: assets.clone(),
            process: std::sync::Mutex::new(Arc::new(process)),
            switching: tokio::sync::Mutex::new(()),
        })
    }

    fn current(&self) -> Arc<Process> {
        let process = self
            .process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(&process)
    }

    pub fn alive(&self) -> bool {
        self.current().alive()
    }

    pub async fn transcribe(&self, wav: Vec<u8>, prompt: Option<&str>) -> Result<String> {
        let mut process = self.current();
        if process.backend == Backend::Vulkan && GPU_FAILED.load(Ordering::SeqCst) {
            // A switch that was cut short, by a cancelled recording say.
            process = self.cpu(&process, None).await?;
        }
        if process.backend != Backend::Vulkan {
            return process.transcribe(wav, prompt).await;
        }
        let seconds = wav_seconds(&wav);
        let result = process.transcribe(wav.clone(), prompt).await;
        match judge(
            &Attempt::of(&result),
            seconds,
            GPU_TRUSTED.load(Ordering::SeqCst),
        ) {
            Verdict::Accept => {
                if result.as_ref().is_ok_and(|text| !text.is_empty()) {
                    GPU_TRUSTED.store(true, Ordering::SeqCst);
                }
                result
            }
            Verdict::FallBack => {
                gpu_failed(&match &result {
                    Ok(text) => anyhow::anyhow!("unusable transcript {text:?}"),
                    Err(error) => anyhow::anyhow!("{error:#}"),
                });
                self.cpu(&process, None)
                    .await?
                    .transcribe(wav, prompt)
                    .await
            }
            Verdict::CrossCheck => {
                // The check runs once per app run: whatever the CPU says, it
                // settles the question.
                GPU_TRUSTED.store(true, Ordering::SeqCst);
                let check = async {
                    let cpu = Arc::new(Process::start(&self.assets, Backend::Cpu).await?);
                    let text = cpu.transcribe(wav, prompt).await?;
                    anyhow::Ok((cpu, text))
                };
                let (cpu, text) = match check.await {
                    Ok((cpu, text)) if !text.is_empty() && !garbled(&text) => (cpu, text),
                    Ok(_) => return result,
                    Err(error) => {
                        eprintln!("voice input CPU check failed, keeping the GPU: {error:#}");
                        return result;
                    }
                };
                gpu_failed(&anyhow::anyhow!("empty transcript, CPU heard {text:?}"));
                self.cpu(&process, Some(cpu)).await?;
                Ok(text)
            }
        }
    }

    /// Replaces the failed GPU process with a CPU one, unless that already happened.
    async fn cpu(&self, failed: &Arc<Process>, cpu: Option<Arc<Process>>) -> Result<Arc<Process>> {
        let _switching = self.switching.lock().await;
        let current = self.current();
        if !Arc::ptr_eq(&current, failed) {
            return Ok(current);
        }
        let cpu = match cpu {
            Some(cpu) => cpu,
            None => Arc::new(Process::start(&self.assets, Backend::Cpu).await?),
        };
        *self
            .process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::clone(&cpu);
        Ok(cpu)
    }
}

fn gpu_failed(error: &anyhow::Error) {
    eprintln!("voice input GPU failed, using the CPU for this run: {error:#}");
    GPU_FAILED.store(true, Ordering::SeqCst);
}

/// What one recognition on the GPU came back with.
#[derive(Debug)]
enum Attempt<'a> {
    Text(&'a str),
    /// The server refused the request itself, which the GPU has no part in.
    Rejected,
    /// The request failed or the server went away.
    Failed,
}

impl<'a> Attempt<'a> {
    fn of(result: &'a Result<String>) -> Self {
        match result {
            Ok(text) => Self::Text(text),
            Err(error)
                if error
                    .downcast_ref::<reqwest::Error>()
                    .and_then(reqwest::Error::status)
                    .is_some_and(|status| status.is_client_error()) =>
            {
                Self::Rejected
            }
            Err(_) => Self::Failed,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Accept,
    /// Use the CPU from now on and recognize this audio again there.
    FallBack,
    /// Recognize this audio on the CPU as well, and believe the GPU only if the CPU hears nothing either.
    CrossCheck,
}

/// Audio this long holds speech often enough that silence from a GPU nobody
/// has seen working yet is worth a second opinion.
const CROSS_CHECK_SECONDS: f32 = 3.0;

fn judge(attempt: &Attempt, seconds: f32, trusted: bool) -> Verdict {
    match attempt {
        Attempt::Failed => Verdict::FallBack,
        Attempt::Text(text) if garbled(text) => Verdict::FallBack,
        Attempt::Text("") if !trusted && seconds >= CROSS_CHECK_SECONDS => Verdict::CrossCheck,
        Attempt::Rejected | Attempt::Text(_) => Verdict::Accept,
    }
}

/// What a GPU computing wrong numbers tends to produce: invalid UTF-8 or one
/// token over and over until the length limit, such as `!!!!!!!!`.
fn garbled(text: &str) -> bool {
    let chars = text
        .chars()
        .filter(|char| !char.is_whitespace())
        .collect::<Vec<_>>();
    text.contains(char::REPLACEMENT_CHARACTER)
        || (chars.len() >= 32 && chars.iter().collect::<HashSet<_>>().len() <= 2)
}

/// Length of a WAV from `recording::wav`, by its byte rate.
#[allow(clippy::cast_precision_loss)]
fn wav_seconds(wav: &[u8]) -> f32 {
    let byte_rate = wav
        .get(28..32)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u32::from_le_bytes);
    if byte_rate == 0 {
        return 0.0;
    }
    wav.len().saturating_sub(44) as f32 / byte_rate as f32
}

/// One llama-server process.
struct Process {
    backend: Backend,
    child: std::sync::Mutex<Child>,
    url: String,
    token: String,
    http: reqwest::Client,
}

impl Process {
    async fn start(assets: &Assets, backend: Backend) -> Result<Self> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        let token = uuid::Uuid::new_v4().simple().to_string();
        let executable = if backend == Backend::Cpu {
            let assets = assets.clone();
            tokio::task::spawn_blocking(move || assets.cpu_only_server())
                .await?
                .context("prepare CPU-only llama-server")?
        } else {
            assets.server()
        };
        let mut command = Command::new(&executable);
        command
            .current_dir(
                executable
                    .parent()
                    .context("missing llama-server directory")?,
            )
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--alias",
                MODEL_ID,
            ])
            .arg("--model")
            .arg(assets.root.join(MODEL_FILES[0].name))
            .arg("--mmproj")
            .arg(assets.root.join(MODEL_FILES[1].name))
            .args([
                "--ctx-size",
                "4096",
                "--parallel",
                "1",
                "--n-predict",
                "768",
                "--no-webui",
                "--offline",
            ])
            .args(backend_args(backend))
            .env("LLAMA_API_KEY", &token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

        let mut child = command.spawn().context("start local llama-server")?;
        // Disable proxy env/settings for localhost so audio can only reach this process.
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(1))
            .timeout(Duration::from_mins(2))
            .build()?;
        let url = format!("http://127.0.0.1:{port}");
        tokio::time::timeout(Duration::from_secs(45), async {
            loop {
                if let Some(status) = child.try_wait()? {
                    bail!("local llama-server exited with {status}");
                }
                if http
                    .get(format!("{url}/health"))
                    .timeout(Duration::from_secs(1))
                    .send()
                    .await
                    .is_ok_and(|response| response.status().is_success())
                {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        })
        .await
        .context("local llama-server startup timed out")??;
        Ok(Self {
            backend,
            child: std::sync::Mutex::new(child),
            url,
            token,
            http,
        })
    }

    fn alive(&self) -> bool {
        self.child
            .lock()
            .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
    }

    async fn transcribe(&self, wav: Vec<u8>, prompt: Option<&str>) -> Result<String> {
        let mut form = Form::new()
            .part(
                "file",
                Part::bytes(wav)
                    .file_name("speech.wav")
                    .mime_str("audio/wav")?,
            )
            .text("model", MODEL_ID)
            .text("response_format", "json")
            .text("temperature", "0");
        if let Some(prompt) = prompt {
            form = form.text("prompt", prompt.to_owned());
        }
        let result: Transcript = self
            .http
            .post(format!("{}/v1/audio/transcriptions", self.url))
            .bearer_auth(&self.token)
            .multipart(form)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(clean_text(&result.text))
    }
}

/// Device flags for llama-server. Vulkan and Metal take the runtime's own
/// choice: every layer that fits on the discrete GPU, or the integrated one.
fn backend_args(backend: Backend) -> &'static [&'static str] {
    match backend {
        Backend::Native if cfg!(all(target_os = "macos", target_arch = "aarch64")) => &[],
        Backend::Vulkan => &[],
        Backend::Native | Backend::Cpu => &[
            "--device",
            "none",
            "--gpu-layers",
            "0",
            "--no-mmproj-offload",
        ],
    }
}

fn clean_text(text: &str) -> String {
    let text = text.split_once("<asr_text>").map_or(text, |(_, text)| text);
    text.replace("<|im_end|>", "")
        .replace("<|endoftext|>", "")
        .replace("<|im_start|>", "")
        .replace("</asr_text>", "")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognition_uses_terms_as_context_and_strips_control_tokens() {
        let words = ["  dog.codes ", "Dog.Codes", "   ", "千问 ASR"].map(str::to_owned);
        assert_eq!(
            hotword_prompt(&words, &[]).unwrap().as_deref(),
            Some("Vocabulary: dog.codes, 千问 ASR.")
        );
        assert_eq!(hotword_prompt(&[], &[]).unwrap(), None);
        assert!(hotword_prompt(&["词".repeat(65)], &[]).is_err());
        assert_eq!(
            clean_text("language Chinese<asr_text>你好，dog.codes。<|im_end|>"),
            "你好，dog.codes。"
        );
    }

    #[test]
    fn gpu_failures_and_garbage_fall_back_to_the_cpu() {
        for trusted in [false, true] {
            assert_eq!(judge(&Attempt::Failed, 1.0, trusted), Verdict::FallBack);
            assert_eq!(judge(&Attempt::Rejected, 9.0, trusted), Verdict::Accept);
            let bangs = "!".repeat(768);
            assert_eq!(
                judge(&Attempt::Text(&bangs), 9.0, trusted),
                Verdict::FallBack
            );
            assert_eq!(
                judge(&Attempt::Text("你好，dog.codes。"), 9.0, trusted),
                Verdict::Accept
            );
            // A short stretch is often silence: the user has not started talking.
            assert_eq!(judge(&Attempt::Text(""), 1.2, trusted), Verdict::Accept);
        }
        assert_eq!(judge(&Attempt::Text(""), 3.0, false), Verdict::CrossCheck);
        assert_eq!(judge(&Attempt::Text(""), 30.0, true), Verdict::Accept);
    }

    #[test]
    fn only_runaway_or_broken_text_counts_as_garbled() {
        assert!(garbled(&"!".repeat(32)));
        assert!(garbled(&"<0x00> ".repeat(40).replace("<0x00>", "ẞẞ")));
        assert!(garbled(&"ab".repeat(20)));
        assert!(garbled("hello \u{FFFD} world"));
        assert!(!garbled(""));
        assert!(!garbled("哈哈哈哈哈哈"));
        assert!(!garbled(
            "好的，我们明天下午三点开会，讨论一下 dog.codes 的语音输入。"
        ));
        assert!(!garbled(&"no no ".repeat(4)));
    }

    #[test]
    fn wav_length_comes_from_the_byte_rate() {
        let wav = |seconds: u32, rate: u32| {
            super::super::recording::wav(&vec![0; (seconds * rate) as usize], rate).unwrap()
        };
        assert!((wav_seconds(&wav(3, 16_000)) - 3.0).abs() < 1e-3);
        assert!((wav_seconds(&wav(2, 48_000)) - 2.0).abs() < 1e-3);
        assert!(wav_seconds(b"RIFF").abs() < f32::EPSILON);
    }

    #[test]
    fn cpu_runs_pin_every_layer_off_the_gpu_and_vulkan_runs_do_not() {
        assert!(backend_args(Backend::Vulkan).is_empty());
        assert_eq!(
            backend_args(Backend::Cpu),
            [
                "--device",
                "none",
                "--gpu-layers",
                "0",
                "--no-mmproj-offload"
            ]
        );
        assert_eq!(
            backend_args(Backend::Native).is_empty(),
            cfg!(all(target_os = "macos", target_arch = "aarch64"))
        );
    }

    /// A client error is the request's fault and says nothing about the GPU;
    /// a dropped connection or a server error does.
    #[tokio::test]
    async fn only_server_side_errors_blame_the_gpu() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for status in ["400 Bad Request", "500 Internal Server Error"] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0; 1024]).await;
                let response =
                    format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let request = || async {
            anyhow::Ok(
                reqwest::Client::builder()
                    .no_proxy()
                    .build()?
                    .get(&url)
                    .send()
                    .await?
                    .error_for_status()?
                    .text()
                    .await?,
            )
        };
        assert!(matches!(Attempt::of(&request().await), Attempt::Rejected));
        assert!(matches!(Attempt::of(&request().await), Attempt::Failed));
        // The server is gone now.
        assert!(matches!(Attempt::of(&request().await), Attempt::Failed));
        assert!(matches!(
            Attempt::of(&Err(anyhow::anyhow!("decode"))),
            Attempt::Failed
        ));
    }

    #[test]
    fn automatic_terms_are_local_deduplicated_and_cannot_invalidate_manual_words() {
        let manual = vec!["Claude   Code".into(), "店铺".into()];
        let mut automatic = vec![
            "claude code".into(),
            "钵钵虾".into(),
            "Gemini 4 Neon".into(),
            "x".repeat(65),
            "invalid\nentry".to_owned(),
        ];
        assert_eq!(
            hotword_prompt(&manual, &automatic).unwrap().unwrap(),
            "Vocabulary: Claude Code, 店铺, 钵钵虾, Gemini 4 Neon."
        );
        automatic.extend((0..500).map(|n| format!("model-{n}")));
        let prompt = hotword_prompt(&manual, &automatic).unwrap().unwrap();
        assert!(prompt.split(", ").count() > 100);
        assert!(prompt.chars().count() <= 2212);
        let full: Vec<_> = (0..100).map(|i| format!("term{i}")).collect();
        assert!(
            hotword_prompt(&full, &automatic)
                .unwrap()
                .unwrap()
                .contains("钵钵虾")
        );
        assert!(prompt.starts_with("Vocabulary: Claude Code, 店铺, 钵钵虾, Gemini 4 Neon"));
        assert!(hotword_prompt(&automatic, &[]).is_err());
    }
}
