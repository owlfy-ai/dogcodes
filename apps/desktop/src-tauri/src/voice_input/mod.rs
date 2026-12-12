mod assets;
mod inference;
mod recording;

use assets::{Assets, Progress};
use recording::Recording;
use serde::Serialize;
use tauri::{AppHandle, Manager, State, ipc::Channel};
use tokio::sync::{Mutex, oneshot};

#[derive(Default)]
pub(super) struct VoiceInput {
    installing: Mutex<()>,
    session: Mutex<Option<Session>>,
}

struct Session {
    id: String,
    recording: Option<Recording>,
    cancellation: Option<oneshot::Sender<()>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum VoiceError {
    Unavailable,
    #[cfg(target_os = "macos")]
    MacosVersion,
    SetupFailed,
    Downloading,
    NeedsDownload,
    Busy,
    Microphone,
    NoSpeech,
    InvalidHotwords,
    Cancelled,
    RecognitionFailed,
}

impl VoiceError {
    fn report(self, error: impl std::fmt::Display) -> Self {
        eprintln!("voice input {self:?}: {error}");
        self
    }
}

fn assets(app: &AppHandle) -> Result<Assets, VoiceError> {
    // The upstream llama.cpp macOS runtime declares 13.3 in LC_BUILD_VERSION.
    #[cfg(target_os = "macos")]
    if plist::Value::from_file("/System/Library/CoreServices/SystemVersion.plist")
        .ok()
        .and_then(|value| {
            let mut version = value
                .as_dictionary()?
                .get("ProductVersion")?
                .as_string()?
                .split('.');
            Some((
                version.next()?.parse::<u32>().ok()?,
                version.next()?.parse::<u32>().ok()?,
            ))
        })
        .is_some_and(|version| version < (13, 3))
    {
        return Err(VoiceError::MacosVersion);
    }
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| VoiceError::Unavailable)?;
    Assets::for_platform(root.join("voice-input")).ok_or(VoiceError::Unavailable)
}

#[tauri::command]
pub(super) fn voice_input_download_size(app: AppHandle) -> Result<u64, VoiceError> {
    Ok(assets(&app)?.missing_bytes())
}

#[tauri::command]
pub(super) async fn voice_input_install(
    app: AppHandle,
    voice: State<'_, VoiceInput>,
    progress: Channel<Progress>,
) -> Result<(), VoiceError> {
    let assets = assets(&app)?;
    let _install = voice
        .installing
        .try_lock()
        .map_err(|_| VoiceError::Downloading)?;
    assets
        .install(progress)
        .await
        .map_err(|error| VoiceError::SetupFailed.report(error))
}

#[tauri::command]
pub(super) async fn voice_input_start(
    app: AppHandle,
    voice: State<'_, VoiceInput>,
    id: String,
) -> Result<(), VoiceError> {
    if !assets(&app)?.ready() {
        return Err(if voice.installing.try_lock().is_err() {
            VoiceError::Downloading
        } else {
            VoiceError::NeedsDownload
        });
    }
    let mut session = voice.session.lock().await;
    if session.is_some() {
        return Err(VoiceError::Busy);
    }
    let recording = Recording::start()
        .await
        .map_err(|error| VoiceError::Microphone.report(error))?;
    *session = Some(Session {
        id,
        recording: Some(recording),
        cancellation: None,
    });
    Ok(())
}

#[tauri::command]
pub(super) async fn voice_input_cancel(
    voice: State<'_, VoiceInput>,
    id: String,
) -> Result<(), VoiceError> {
    let mut session = voice.session.lock().await;
    if session.as_ref().is_some_and(|session| session.id == id) {
        // Drop the microphone stop sender or the in-flight recognition cancellation sender.
        session.take();
    }
    Ok(())
}

#[tauri::command]
pub(super) async fn voice_input_finish(
    app: AppHandle,
    voice: State<'_, VoiceInput>,
    id: String,
    hotwords: Vec<String>,
) -> Result<String, VoiceError> {
    let (recording, cancelled) = {
        let mut slot = voice.session.lock().await;
        let session = slot
            .as_mut()
            .filter(|session| session.id == id)
            .ok_or(VoiceError::Cancelled)?;
        let recording = session.recording.take().ok_or(VoiceError::Busy)?;
        let (cancel, cancelled) = oneshot::channel();
        session.cancellation = Some(cancel);
        (recording, cancelled)
    };
    let result = tokio::select! {
        () = async { let _ = cancelled.await; } => Err(VoiceError::Cancelled),
        result = finish(&app, recording, &hotwords) => result,
    };
    let mut slot = voice.session.lock().await;
    if slot.as_ref().is_some_and(|session| session.id == id) {
        slot.take();
    }
    result
}

async fn finish(
    app: &AppHandle,
    recording: Recording,
    hotwords: &[String],
) -> Result<String, VoiceError> {
    let assets = assets(app)?;
    let wav = recording
        .finish()
        .await
        .map_err(|error| VoiceError::Microphone.report(error))?;
    if wav.is_empty() {
        return Err(VoiceError::NoSpeech);
    }
    let prompt = inference::hotword_prompt(hotwords).map_err(|_| VoiceError::InvalidHotwords)?;
    let text = inference::transcribe(&assets, wav, prompt)
        .await
        .map_err(|error| VoiceError::RecognitionFailed.report(error))?;
    if text.is_empty() {
        return Err(VoiceError::NoSpeech);
    }
    Ok(text)
}
