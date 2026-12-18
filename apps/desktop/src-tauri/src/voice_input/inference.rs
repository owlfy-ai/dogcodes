use super::assets::{Assets, MODEL_FILES, MODEL_ID};
use anyhow::{Context, Result, bail};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::collections::HashSet;
use std::net::{Ipv4Addr, TcpListener};
use std::process::Stdio;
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

/// A llama-server kept alive across recordings, so each one does not pay the model load.
pub(super) struct Server {
    child: std::sync::Mutex<Child>,
    url: String,
    token: String,
    http: reqwest::Client,
}

impl Server {
    pub async fn start(assets: &Assets) -> Result<Self> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        let token = uuid::Uuid::new_v4().simple().to_string();
        let executable = assets.server();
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
            .env("LLAMA_API_KEY", &token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            command.args([
                "--device",
                "none",
                "--gpu-layers",
                "0",
                "--no-mmproj-offload",
            ]);
        }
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
            child: std::sync::Mutex::new(child),
            url,
            token,
            http,
        })
    }

    pub fn alive(&self) -> bool {
        self.child
            .lock()
            .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
    }

    pub async fn transcribe(&self, wav: Vec<u8>, prompt: Option<&str>) -> Result<String> {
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
