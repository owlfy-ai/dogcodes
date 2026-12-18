//! Development builds keep the last recordings with every recognition step, to
//! diagnose accuracy. Release builds never write audio to disk.

use super::VoiceError;
use super::recording::{Audio, wav};
use super::streaming::Outcome;
use std::path::Path;
use tauri::{AppHandle, Manager};

const KEEP: usize = 20;

pub(super) fn save(
    app: &AppHandle,
    audio: &Audio,
    outcome: &Outcome,
    result: &Result<String, VoiceError>,
) {
    let Ok(root) = app.path().app_local_data_dir() else {
        return;
    };
    let root = root.join("voice-input").join("traces");
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    if let Err(error) = write(&root.join(&stamp), audio, outcome, result) {
        eprintln!("voice input trace not saved: {error:#}");
        return;
    }
    eprintln!("voice input trace saved to {}", root.join(stamp).display());
    prune(&root);
}

fn write(
    dir: &Path,
    audio: &Audio,
    outcome: &Outcome,
    result: &Result<String, VoiceError>,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join("recording.wav"),
        wav(&audio.snapshot(0), audio.rate)?,
    )?;
    let trace = serde_json::json!({
        "rate": audio.rate,
        "prompt": outcome.prompt,
        "result": match result {
            Ok(text) => serde_json::json!({ "text": text }),
            Err(error) => serde_json::json!({ "error": error }),
        },
        "steps": outcome.dictation.steps,
        // RMS per 20 ms frame, to check where speech and pauses were found.
        "levels": outcome.dictation.levels().iter().map(|level| level.round()).collect::<Vec<_>>(),
    });
    std::fs::write(dir.join("trace.json"), serde_json::to_vec_pretty(&trace)?)?;
    Ok(())
}

fn prune(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut dirs: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    dirs.sort();
    for old in dirs.iter().rev().skip(KEEP) {
        let _ = std::fs::remove_dir_all(old);
    }
}
