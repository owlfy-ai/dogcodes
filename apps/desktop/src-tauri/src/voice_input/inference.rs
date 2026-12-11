use super::assets::{Assets, MODEL_FILES, MODEL_ID};
use anyhow::{Context, Result, bail};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::collections::HashSet;
use std::net::{Ipv4Addr, TcpListener};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[derive(Deserialize)]
struct Transcript {
    text: String,
}

pub(super) fn hotword_prompt(words: &[String]) -> Result<Option<String>> {
    let mut seen = HashSet::new();
    let words = words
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
    Ok((!words.is_empty()).then(|| format!("Vocabulary: {}.", words.join(", "))))
}

pub(super) async fn transcribe(
    assets: &Assets,
    wav: Vec<u8>,
    prompt: Option<String>,
) -> Result<String> {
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
        form = form.text("prompt", prompt);
    }
    let result: Transcript = http
        .post(format!("{url}/v1/audio/transcriptions"))
        .bearer_auth(token)
        .multipart(form)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(clean_text(&result.text))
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
            hotword_prompt(&words).unwrap().as_deref(),
            Some("Vocabulary: dog.codes, 千问 ASR.")
        );
        assert_eq!(hotword_prompt(&[]).unwrap(), None);
        assert!(hotword_prompt(&["词".repeat(65)]).is_err());
        assert_eq!(
            clean_text("language Chinese<asr_text>你好，dog.codes。<|im_end|>"),
            "你好，dog.codes。"
        );
    }
}
