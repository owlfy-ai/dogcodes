mod agent_accounts;
mod agent_login;
mod agent_scan;
mod agent_updates;
mod app_update;
mod artifact_export;
mod attachment_service;
mod attachments;
mod attention;
mod browser_component;
mod browser_cookies;
mod cef_install;
mod clipboard;
mod computer_notice;
mod computer_notice_layout;
mod computer_use;
pub mod daemon;
mod execution_targets;
mod external_links;
mod phone_preview;
mod project_icon;
mod project_registry;
mod project_runs;
mod remote_workspace;
#[cfg(feature = "review-acceptance")]
mod review_acceptance;
mod review_commands;
mod review_repairs;
mod review_window;
mod service_diagnostics;
mod submission_intents;
mod task_deletion;
mod terminal;
pub mod terminal_host;
mod terminal_installation;
mod turn_review;
mod turn_timing;
mod voice_input;
mod window_geometry;
#[cfg(all(windows, test))]
mod windows_test_manifest;
mod workspace_browser;

use agent_protocol::{
    ArtifactChunk, ArtifactCursor, ArtifactExportRequest, ArtifactPage, ArtifactReadRequest,
};
use tauri_plugin_dialog::DialogExt;

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use agent_core::Core;
use agent_domain::{
    ExecutorRef, ProjectId, ProviderId, SCRATCH_PROJECT_NAME, TaskId, UNTITLED_TASK_TITLE,
};
use agent_protocol::{
    ActorRef, BootstrapSnapshot, BuiltContextPackage, CommandAck, CommandEnvelope,
    ContextEditRequest, ContextPreviewRequest, CoreCommand, CreateTask, EventEnvelope,
    EventStreamMessage, InstallationStatus, ReconcileMissingInstallation, RecordInstallationProbe,
    RegisterProject, TimelineItem, WorkspaceSnapshotSummary,
};
use agent_registry::{
    DiscoveryContext, InstallationStatus as ProbeStatus, ProviderManifest, probe_installation,
};
use agent_store::SqliteStore;
use agent_workspace::GitWorkspaceContextProvider;
use claude_driver::ClaudeDriver;
use codex_driver::CodexDriver;
use driver_api::{AgentDriver, FakeDriver};
use tauri::{Emitter, Manager, ipc::Channel};
use tokio::sync::{broadcast::error::RecvError, oneshot};
pub(crate) use workspace_ops::{review, review_file_actions, state_changes, workspace_service};
use zcode_driver::ZcodeDriver;

#[tauri::command]
async fn core_remote_control(
    state: tauri::State<'_, DesktopState>,
    call: serde_json::Value,
) -> Result<serde_json::Value, String> {
    state.core.remote_control(call).await
}

#[tauri::command]
async fn core_composer_context(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    query: serde_json::Value,
) -> Result<serde_json::Value, String> {
    require_main_artifact_window(window.label())?;
    state.core.composer_context(query).await
}

/// Controls project sharing, so only the main window may use it.
#[tauri::command]
async fn core_lan_control(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    call: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if window.label() != "main" {
        return Err("backendText.m66f59e00".into());
    }
    state.core.lan_control(call).await
}

/// Carries connection secrets, so only the main window may use it.
#[tauri::command]
async fn core_execution_target(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    call: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if window.label() != "main" {
        return Err("backendText.m66f59e00".into());
    }
    state.core.execution_target(call).await
}

struct DesktopState {
    core: Arc<daemon::CoreClient>,
    subscriptions: Mutex<HashMap<String, oneshot::Sender<()>>>,
    export_gate: tokio::sync::Mutex<()>,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum StartupStatus {
    Ready,
    #[cfg(not(feature = "review-acceptance"))]
    ServiceUnavailable,
    StorageRecoveryRequired,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum StartupFailureCode {
    StorageDirectoryUnavailable,
    HostLeaseUnavailable,
    DatabaseCheckFailed,
    /// Written by a newer dogcodes; left untouched until that version is installed.
    DatabaseFromNewerVersion,
    ScratchDirectoryUnavailable,
    #[cfg(feature = "review-acceptance")]
    HistoryRecoveryFailed,
    #[cfg(not(feature = "review-acceptance"))]
    ServiceUnavailable,
}
struct StartupFailure(Option<StartupFailureCode>);
struct StartupExportGate(tokio::sync::Mutex<()>);
fn startup_diagnostic_value(failure: &StartupFailure) -> serde_json::Value {
    serde_json::json!({"schemaVersion":1,"component":"startup","code":failure.0,"applicationVersion":env!("CARGO_PKG_VERSION"),"generatedAt":chrono::Utc::now(),"automaticReplay":false})
}
struct HostLease {
    file: std::fs::File,
}

impl Drop for HostLease {
    fn drop(&mut self) {
        // Closing alone can leave a Unix flock held by a concurrent fork's
        // inherited descriptor until exec. Ownership ends with this guard.
        let _ = self.file.unlock();
    }
}

fn acquire_host_lease(app_data: &std::path::Path) -> Result<HostLease, StartupFailureCode> {
    std::fs::create_dir_all(app_data)
        .map_err(|_| StartupFailureCode::StorageDirectoryUnavailable)?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(app_data.join("host.lock"))
        .map_err(|_| StartupFailureCode::HostLeaseUnavailable)?;
    file.try_lock()
        .map_err(|_| StartupFailureCode::HostLeaseUnavailable)?;
    Ok(HostLease { file })
}

/// A development checkout can require a newer store than the installed app.
/// Route the entire service (lease, endpoint and side files included) before
/// startup. Never retry a failed open against a blank database.
#[cfg(all(debug_assertions, not(feature = "review-acceptance")))]
fn development_data_directory(
    default: std::path::PathBuf,
    override_dir: Option<std::ffi::OsString>,
) -> Result<std::path::PathBuf, &'static str> {
    if let Some(value) = override_dir {
        let path = std::path::PathBuf::from(value);
        if !path.is_absolute() {
            return Err("isolated data directory must be absolute");
        }
        return Ok(path);
    }

    let version = rusqlite::Connection::open_with_flags(
        default.join("app-v5.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .and_then(|db| db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)));
    let current = agent_store::STORE_FORMAT_VERSION;
    // Unknown, damaged, unversioned and newer stores retain the normal
    // diagnostics. Only a positively identified older format is isolated.
    if let Ok(previous) = version
        && (1..current).contains(&previous)
    {
        let name = format!("dev-store-v{current}");
        eprintln!(
            "DogCodes dev: default database format {previous} is older than {current}. \
             Using separate data in {name}/. Original projects and conversations remain in the default database."
        );
        return Ok(default.join(name));
    }
    Ok(default)
}

fn prepare_desktop_storage(
    app_data: &std::path::Path,
) -> Result<(SqliteStore, std::path::PathBuf), StartupFailureCode> {
    std::fs::create_dir_all(app_data)
        .map_err(|_| StartupFailureCode::StorageDirectoryUnavailable)?;
    let store = SqliteStore::open(app_data.join("app-v5.db")).map_err(|error| match error {
        agent_core::RepositoryError::Unavailable(reason)
            if reason == agent_store::NEWER_FORMAT_ERROR =>
        {
            StartupFailureCode::DatabaseFromNewerVersion
        }
        _ => StartupFailureCode::DatabaseCheckFailed,
    })?;
    let scratch = app_data.join("scratch");
    std::fs::create_dir_all(&scratch)
        .map_err(|_| StartupFailureCode::ScratchDirectoryUnavailable)?;
    Ok((store, scratch))
}

#[cfg(test)]
async fn register_local_project(
    core: &Arc<daemon::CoreClient>,
    display_name: String,
    path: String,
) -> Result<ProjectId, String> {
    register_local_multi_project(core, display_name, path, vec![]).await
}

// Validation, duplicate reuse and ID allocation run in the service so every
// client shares them; the desktop only adapts the window entry point.
async fn register_local_multi_project(
    core: &Arc<daemon::CoreClient>,
    display_name: String,
    path: String,
    additional_directories: Vec<String>,
) -> Result<ProjectId, String> {
    core.register_project(project_registry::ProjectRegistration {
        display_name,
        path,
        additional_directories,
    })
    .await
    .map(|registered| registered.project_id)
}

#[tauri::command]
async fn core_register_local_project(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    display_name: String,
    path: String,
    additional_directories: Option<Vec<String>>,
) -> Result<ProjectId, String> {
    require_main_artifact_window(window.label())?;
    register_local_multi_project(
        &state.core,
        display_name,
        path,
        additional_directories.unwrap_or_default(),
    )
    .await
}

async fn update_local_project(
    core: &Arc<daemon::CoreClient>,
    project_id: ProjectId,
    expected_stream_version: u64,
    display_name: String,
    path: String,
    additional_directories: Vec<String>,
) -> Result<(), String> {
    core.update_project(project_registry::ProjectEdit {
        project_id,
        expected_stream_version,
        display_name,
        path,
        additional_directories,
    })
    .await
}

#[tauri::command]
async fn core_update_local_project(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    project_id: ProjectId,
    expected_stream_version: u64,
    display_name: String,
    path: String,
    additional_directories: Vec<String>,
) -> Result<(), String> {
    require_main_artifact_window(window.label())?;
    update_local_project(
        &state.core,
        project_id,
        expected_stream_version,
        display_name,
        path,
        additional_directories,
    )
    .await
}

#[tauri::command]
async fn core_reveal_local_project(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    project_id: ProjectId,
) -> Result<(), String> {
    require_main_artifact_window(window.label())?;
    let project = state
        .core
        .bootstrap()
        .await?
        .projects
        .into_iter()
        .find(|project| project.project_id == project_id)
        .ok_or("backendText.projectMissing")?;
    if project.target_id.is_some() {
        return Err("backendText.projectFolderOnServer".into());
    }
    let target = tokio::fs::canonicalize(&project.path)
        .await
        .map_err(|_| "backendText.m9145d731")?;
    if !target.is_dir() {
        return Err("backendText.m167102a9".into());
    }
    show_local_directory(&target, true).await
}

async fn show_local_directory(
    target: &std::path::Path,
    // Only Finder can select a folder in its parent.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))] reveal: bool,
) -> Result<(), String> {
    if !target.is_absolute() || !target.is_dir() {
        return Err("backendText.m167102a9".into());
    }
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = tokio::process::Command::new("/usr/bin/open");
        if reveal {
            command.arg("-R");
        }
        command.arg(target);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = tokio::process::Command::new("explorer.exe");
        command.arg(target);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = {
        let mut command = tokio::process::Command::new("xdg-open");
        command.arg(target);
        command
    };
    let status = command
        .status()
        .await
        .map_err(|_| "backendText.mded4e274")?;
    if !status.success() {
        return Err("backendText.mded4e274".into());
    }
    Ok(())
}

#[tauri::command]
async fn core_pick_project_directory(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    require_main_artifact_window(window.label())?;
    let (sender, receiver) = oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("backendText.m54514257");
    // Without a starting folder the system picker reopens wherever it was last
    // left, often the filesystem root. Hidden entries stay governed by the
    // picker's own toggle (⌘⇧. on macOS), which is off by default.
    if let Some(directory) = project_picker_start(&app) {
        dialog = dialog.set_directory(directory);
    }
    dialog.pick_folder(move |path| {
        let _ = sender.send(path);
    });
    let Some(path) = receiver.await.map_err(|_| "backendText.m0127acbc")? else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|_| "backendText.mbcbd68de")?;
    if !path.is_dir() {
        return Err("backendText.mb64c7d94".into());
    }
    let path = path.to_str().ok_or("backendText.m6d00d2cb")?;
    Ok(Some(path.to_owned()))
}

/// Windows opens on "This PC" so every drive is listed; elsewhere, the home directory.
fn project_picker_start(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    if cfg!(windows) {
        return Some("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}".into());
    }
    app.path().home_dir().ok().filter(|home| home.is_dir())
}

#[tauri::command]
async fn restart_application(window: tauri::WebviewWindow) -> Result<(), String> {
    require_main_artifact_window(window.label())?;
    let app = window.app_handle().clone();
    if let Some(service) = app.try_state::<Arc<daemon::lifecycle::BackgroundService>>() {
        let service = service.inner().clone();
        tokio::task::spawn_blocking(move || service.shutdown())
            .await
            .map_err(|_| "background stop failed")?;
    }
    app.state::<daemon::lifecycle::ExitControl>()
        .approved
        .store(true, std::sync::atomic::Ordering::Release);
    app.request_restart();
    Ok(())
}

// Reveal only after the frontend has painted its themed shell.
#[tauri::command]
fn show_main_window(window: tauri::WebviewWindow) -> Result<(), String> {
    require_main_artifact_window(window.label())?;
    window.show().map_err(|error| error.to_string())?;
    #[cfg(all(feature = "review-acceptance", target_os = "macos"))]
    if std::env::var_os("DOGCODES_TEST_CEF").is_some() {
        window.set_focus().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn core_startup_status(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, StartupStatus>,
) -> Result<StartupStatus, String> {
    require_main_artifact_window(window.label())?;
    Ok(state.inner().clone())
}

#[tauri::command]
async fn core_prepare_session_rebuild(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: TaskId,
    expected_version: u64,
) -> Result<(), String> {
    require_main_artifact_window(window.label())?;
    state
        .core
        .prepare_session_rebuild(&ActorRef::LocalUser, &task_id, expected_version)
        .await
        .map_err(|_| "backendText.mbc1fce2e".into())
}

#[tauri::command]
async fn core_recovery_snapshot(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
) -> Result<agent_protocol::RecoverySnapshot, String> {
    require_main_artifact_window(window.label())?;
    state
        .core
        .recovery_snapshot(&ActorRef::LocalUser)
        .await
        .map_err(|_| "backendText.m7c824ded".into())
}

#[tauri::command]
fn core_startup_diagnostics(
    window: tauri::WebviewWindow,
    failure: tauri::State<'_, StartupFailure>,
) -> Result<serde_json::Value, String> {
    require_main_artifact_window(window.label())?;
    Ok(startup_diagnostic_value(&failure))
}

#[tauri::command]
async fn core_export_startup_diagnostics(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    failure: tauri::State<'_, StartupFailure>,
    gate: tauri::State<'_, StartupExportGate>,
) -> Result<&'static str, String> {
    require_main_artifact_window(window.label())?;
    let _guard = gate.0.try_lock().map_err(|_| "backendText.mfa6c91d8")?;
    let mut report = startup_diagnostic_value(&failure);
    if let Some(directory) = app.try_state::<service_diagnostics::DiagnosticDirectory>() {
        report["serviceDiagnostics"] = service_diagnostics::report(&directory.0);
    }
    let content = serde_json::to_vec_pretty(&report).map_err(|_| "backendText.ma1ef9099")?;
    let (sender, receiver) = oneshot::channel();
    app.dialog()
        .file()
        .set_parent(&window)
        .set_title("backendText.mb10acde3")
        .set_file_name("startup-diagnostics.json")
        .save_file(move |path| {
            let _ = sender.send(path);
        });
    let Some(path) = receiver.await.map_err(|_| "backendText.m2d1b9ea9")? else {
        return Ok("cancelled");
    };
    let path = path.into_path().map_err(|_| "backendText.mf66f180b")?;
    tauri::async_runtime::spawn_blocking(move || {
        artifact_export::save_new_artifact(&path, &content)
    })
    .await
    .map_err(|_| "backendText.m6e4445df")??;
    Ok("saved")
}

#[tauri::command]
async fn core_export_diagnostics(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
) -> Result<&'static str, String> {
    require_main_artifact_window(window.label())?;
    let _guard = state
        .export_gate
        .try_lock()
        .map_err(|_| "backendText.mfa6c91d8")?;
    let snapshot = state
        .core
        .recovery_snapshot(&ActorRef::LocalUser)
        .await
        .map_err(|_| "backendText.md85b7eb8")?;
    let content = serde_json::to_vec_pretty(&snapshot).map_err(|_| "backendText.ma1ef9099")?;
    let (sender, receiver) = oneshot::channel();
    app.dialog()
        .file()
        .set_parent(&window)
        .set_title("backendText.m57cbe091")
        .set_file_name("diagnostics.json")
        .save_file(move |path| {
            let _ = sender.send(path);
        });
    let Some(path) = receiver.await.map_err(|_| "backendText.m2d1b9ea9")? else {
        return Ok("cancelled");
    };
    let path = path.into_path().map_err(|_| "backendText.mf66f180b")?;
    tauri::async_runtime::spawn_blocking(move || {
        artifact_export::save_new_artifact(&path, &content)
    })
    .await
    .map_err(|_| "backendText.m6e4445df")??;
    Ok("saved")
}

#[tauri::command]
async fn core_task_artifacts(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: String,
    before: Option<ArtifactCursor>,
    limit: Option<usize>,
) -> Result<ArtifactPage, String> {
    require_main_artifact_window(window.label())?;
    let task_id = TaskId::parse(task_id).map_err(|error| error.to_string())?;
    state
        .core
        .task_artifacts(
            &ActorRef::LocalUser,
            &task_id,
            before.as_ref(),
            limit.unwrap_or(20),
        )
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_read_artifact(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    request: ArtifactReadRequest,
) -> Result<ArtifactChunk, String> {
    require_main_artifact_window(window.label())?;
    state
        .core
        .read_artifact(&ActorRef::LocalUser, &request)
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_export_artifact(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    request: ArtifactExportRequest,
) -> Result<&'static str, String> {
    require_main_artifact_window(window.label())?;
    if !request.confirmed_sensitive_export {
        return Err("confirm the artifact's sensitive content before exporting".into());
    }
    let _guard = state
        .export_gate
        .try_lock()
        .map_err(|_| "another export dialog is open")?;
    let artifact = state
        .core
        .verified_local_artifact(
            &ActorRef::LocalUser,
            &request.task_id,
            &request.artifact_id,
            &request.expected_payload_sha256,
        )
        .await
        .map_err(|error| error.clone())?;
    let extension = if artifact.metadata.media_type == "application/vnd.dogcodes.git-diff.v1.patch"
    {
        "patch"
    } else {
        "json"
    };
    let (sender, receiver) = oneshot::channel();
    app.dialog()
        .file()
        .set_parent(&window)
        .set_title("backendText.m45cbb9cf")
        .set_file_name(format!("{}.{extension}", artifact.metadata.artifact_id))
        .save_file(move |path| {
            let _ = sender.send(path);
        });
    let Some(path) = receiver
        .await
        .map_err(|_| "export dialog closed unexpectedly")?
    else {
        return Ok("cancelled");
    };
    let path = path
        .into_path()
        .map_err(|_| "export destination is not a local path")?;
    tauri::async_runtime::spawn_blocking(move || {
        artifact_export::save_new_artifact(&path, &artifact.content)
    })
    .await
    .map_err(|_| "artifact export worker failed")??;
    Ok("saved")
}

fn require_main_artifact_window(label: &str) -> Result<(), String> {
    if label != "main" {
        return Err("artifact access is only available in the main window".into());
    }
    Ok(())
}

#[tauri::command]
fn core_startup_trace(window: tauri::WebviewWindow, stage: String, elapsed_ms: u64) {
    if !cfg!(debug_assertions) || window.label() != "main" {
        return;
    }
    if ![
        "frontend.module_ready",
        "frontend.app_mounted",
        "frontend.bootstrap_ready",
        "frontend.timeline_ready",
        "frontend.event_loop_stall",
    ]
    .contains(&stage.as_str())
    {
        return;
    }
    if let Some(directory) = window.try_state::<service_diagnostics::DiagnosticDirectory>() {
        daemon::record_frontend_startup(&directory.0, &stage, elapsed_ms);
    }
}

#[tauri::command]
async fn core_phone_watch(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    task_id: TaskId,
    device: serde_json::Value,
    subscription_id: String,
    on_frame: Channel<serde_json::Value>,
) -> Result<(), String> {
    review_window::require_task_window(window.label(), &task_id.to_string())?;
    let core = state.core.clone();
    let (cancel, stopped) = oneshot::channel();
    {
        let mut subscriptions = state.subscriptions.lock().map_err(|e| e.to_string())?;
        if subscriptions.contains_key(&subscription_id) {
            return Err("Duplicate preview subscription".into());
        }
        subscriptions.insert(subscription_id.clone(), cancel);
    }
    tauri::async_runtime::spawn(async move {
        tokio::select! {
            _ = stopped => {}
            _ = phone_preview::pump(device, |call|core.phone_use(&task_id,call), |frame|on_frame.send(frame).map(|()|true).map_err(|e|e.to_string())) => {}
        }
        if let Some(state) = app.try_state::<DesktopState>()
            && let Ok(mut subscriptions) = state.subscriptions.lock()
        {
            subscriptions.remove(&subscription_id);
        }
    });
    Ok(())
}

/// Stream H.264 preview packets as raw bytes. A capture error ends the stream
/// with a packet whose first byte is zero, followed by its message.
#[tauri::command]
async fn core_phone_video(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    task_id: TaskId,
    device: serde_json::Value,
    subscription_id: String,
    on_packet: Channel<tauri::ipc::InvokeResponseBody>,
) -> Result<(), String> {
    review_window::require_task_window(window.label(), &task_id.to_string())?;
    let mut packets = state.core.phone_video(&task_id, device).await?;
    let (cancel, mut stopped) = oneshot::channel();
    {
        let mut subscriptions = state.subscriptions.lock().map_err(|e| e.to_string())?;
        if subscriptions.contains_key(&subscription_id) {
            return Err("Duplicate preview subscription".into());
        }
        subscriptions.insert(subscription_id.clone(), cancel);
    }
    tauri::async_runtime::spawn(async move {
        loop {
            let packet = tokio::select! {
                _ = &mut stopped => break,
                packet = packets.recv() => packet,
            };
            let Some(packet) = packet else { break };
            let failed = packet.is_err();
            let bytes = packet.unwrap_or_else(|error| {
                let mut bytes = vec![0];
                bytes.extend_from_slice(error.as_bytes());
                bytes
            });
            if on_packet
                .send(tauri::ipc::InvokeResponseBody::Raw(bytes))
                .is_err()
                || failed
            {
                break;
            }
        }
        if let Some(state) = app.try_state::<DesktopState>()
            && let Ok(mut subscriptions) = state.subscriptions.lock()
        {
            subscriptions.remove(&subscription_id);
        }
    });
    Ok(())
}

#[tauri::command]
async fn core_phone_tools(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: Option<TaskId>,
    call: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if let Some(task) = task_id {
        review_window::require_task_window(window.label(), &task.to_string())?;
    } else {
        require_main_artifact_window(window.label())?;
    }
    state.core.phone_tools(call).await
}

#[tauri::command]
async fn core_phone_use(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: TaskId,
    call: serde_json::Value,
) -> Result<serde_json::Value, String> {
    review_window::require_task_window(window.label(), &task_id.to_string())?;
    state.core.phone_use(&task_id, call).await
}

#[tauri::command]
async fn core_computer_use(
    state: tauri::State<'_, DesktopState>,
    call: serde_json::Value,
) -> Result<serde_json::Value, String> {
    state.core.computer_use(call).await
}

#[tauri::command]
async fn core_browser_use(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: agent_domain::TaskId,
    call: serde_json::Value,
) -> Result<serde_json::Value, String> {
    review_window::require_task_window(window.label(), &task_id.to_string())?;
    if call["type"] == "native_layout" {
        return Err("Use the native layout command".into());
    }
    state.core.browser_use(&task_id, call).await
}

// JSON metadata terminated by LF followed by raw JPEG bytes, if the frame changed.
#[tauri::command]
async fn core_browser_frame(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: agent_domain::TaskId,
    since: Option<u64>,
) -> Result<tauri::ipc::Response, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    review_window::require_task_window(window.label(), &task_id.to_string())?;
    let mut page = state
        .core
        .browser_use(&task_id, serde_json::json!({"type":"frame","since":since}))
        .await?;
    let image = page
        .as_object_mut()
        .and_then(|object| object.remove("image"));
    let mut bytes = serde_json::to_vec(&page).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    if let Some(serde_json::Value::String(data)) = image {
        STANDARD
            .decode_vec(data, &mut bytes)
            .map_err(|error| error.to_string())?;
    }
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn core_browser_import(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: agent_domain::TaskId,
    site: String,
    tab: String,
    profile: String,
    source: String,
) -> Result<serde_json::Value, String> {
    require_main_artifact_window(window.label())?;
    let site = site.trim();
    let url = reqwest::Url::parse(&format!("https://{site}/"))
        .map_err(|_| "Enter the site hostname whose cookies you want to import.")?;
    let host = url.host_str().ok_or("Enter a site hostname.")?.to_owned();
    if site.is_empty() || !site.eq_ignore_ascii_case(&host) {
        return Err("Enter only the site hostname, such as example.com.".into());
    }
    let (sender, receiver) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .pick_file(move |file| {
            let _ = sender.send(file);
        });
    let Some(path) = receiver
        .await
        .map_err(|_| "Import dialog closed unexpectedly.")?
    else {
        return Ok(serde_json::Value::Null);
    };
    let path = path
        .into_path()
        .map_err(|_| "Choose a local cookie file.")?;
    let cookies =
        tauri::async_runtime::spawn_blocking(move || browser_cookies::read(&path, &host, &source))
            .await
            .map_err(|_| "Cookie import stopped.")??;
    state
        .core
        .browser_use(
            &task_id,
            serde_json::json!({"type":"import_cookies","cookies":cookies,"profile":profile,"expectedTab":tab}),
        )
        .await
}

#[tauri::command]
async fn core_history_preferences(
    state: tauri::State<'_, DesktopState>,
) -> Result<agent_protocol::HistoryPreferencesSnapshot, String> {
    state.core.history_preferences().await
}

#[tauri::command]
async fn core_agent_accounts(
    state: tauri::State<'_, DesktopState>,
) -> Result<agent_accounts::AgentAccountsView, String> {
    state.core.agent_accounts().await
}

#[tauri::command]
async fn core_refresh_agent_accounts(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    provider_id: String,
    replace: Option<bool>,
) -> Result<agent_accounts::AgentAccountsView, String> {
    require_main_artifact_window(window.label())?;
    let view = state
        .core
        .refresh_agent_accounts(&provider_id, replace.unwrap_or(false))
        .await?;
    // Accounts that started now have quota to read and can take conversations.
    let _ = app.emit("quota-provider-ready", ());
    Ok(view)
}

#[tauri::command]
async fn core_workflow(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    call: agent_core::workflow::WorkflowCall,
) -> Result<serde_json::Value, String> {
    use agent_core::workflow::{BotCall, WorkflowCall};
    let inner = match &call {
        WorkflowCall::AsBot { call, .. } => call.as_ref(),
        other => other,
    };
    if matches!(
        inner,
        WorkflowCall::Bot {
            request: BotCall::ExportTemplate {}
                | BotCall::Library {}
                | BotCall::ImportTemplate { .. }
        }
    ) {
        require_main_artifact_window(window.label())?;
    }
    if matches!(
        inner,
        WorkflowCall::Bot {
            request: BotCall::ExportTemplate {}
        }
    ) {
        let _guard = state
            .export_gate
            .try_lock()
            .map_err(|_| "backendText.mfa6c91d8")?;
        let template = state.core.workflow(call).await?;
        let content = serde_json::to_vec_pretty(&template).map_err(|_| "backendText.ma1ef9099")?;
        let (sender, receiver) = oneshot::channel();
        window
            .app_handle()
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name("dogcodes-bot.json")
            .save_file(move |path| {
                let _ = sender.send(path);
            });
        let Some(path) = receiver.await.map_err(|_| "backendText.m2d1b9ea9")? else {
            return Ok(serde_json::Value::Null);
        };
        let path = path.into_path().map_err(|_| "backendText.mf66f180b")?;
        tauri::async_runtime::spawn_blocking(move || {
            artifact_export::save_new_artifact(&path, &content)
        })
        .await
        .map_err(|_| "backendText.m6e4445df")??;
        return Ok(serde_json::json!({"saved":true}));
    }
    if matches!(
        inner,
        WorkflowCall::Bot {
            request: BotCall::Home {}
        }
    ) {
        require_main_artifact_window(window.label())?;
        // Only open the directory resolved by Core for this Bot. The UI
        // cannot supply paths or shell arguments.
        let home = state.core.workflow(call).await?;
        let path = home["folder"].as_str().ok_or("backendText.m167102a9")?;
        show_local_directory(std::path::Path::new(path), false).await?;
        return Ok(serde_json::Value::Null);
    }
    state.core.workflow(call).await
}

#[tauri::command]
async fn core_agent_preferences(
    state: tauri::State<'_, DesktopState>,
) -> Result<agent_protocol::AgentPreferencesSnapshot, String> {
    state.core.agent_preferences().await
}

#[tauri::command]
async fn core_bootstrap(
    state: tauri::State<'_, DesktopState>,
) -> Result<BootstrapSnapshot, String> {
    state.core.bootstrap().await.map_err(|error| error.clone())
}

#[tauri::command]
async fn core_quota_snapshots(
    state: tauri::State<'_, DesktopState>,
    task_id: Option<String>,
    installation_id: Option<String>,
    force: Option<bool>,
) -> Result<Vec<agent_core::QuotaSnapshotView>, String> {
    let task_id = task_id
        .map(|value| value.parse::<TaskId>().map_err(|error| error.to_string()))
        .transpose()?;
    state
        .core
        .quota_snapshots_for(
            task_id.as_ref(),
            installation_id.as_deref(),
            force.unwrap_or(false),
        )
        .await
}

#[tauri::command]
async fn core_permission_catalog(
    state: tauri::State<'_, DesktopState>,
    executor: agent_domain::ExecutorRef,
    task_id: Option<agent_domain::TaskId>,
    refresh: Option<bool>,
) -> Result<driver_api::PermissionCatalog, String> {
    state
        .core
        .cached_permission_catalog(&executor, task_id.as_ref(), refresh.unwrap_or(false))
        .await
}

#[tauri::command]
async fn core_scan_agent(
    state: tauri::State<'_, DesktopState>,
    provider_id: String,
    fresh: Option<bool>,
) -> Result<agent_protocol::BootstrapSnapshot, String> {
    state
        .core
        .scan_agent_with_freshness(&provider_id, fresh.unwrap_or(true))
        .await
}

#[tauri::command]
async fn core_model_ready_executors(
    state: tauri::State<'_, DesktopState>,
) -> Result<Vec<agent_domain::ExecutorRef>, String> {
    state.core.registered_executors().await
}

#[tauri::command]
async fn core_catalog_revision(state: tauri::State<'_, DesktopState>) -> Result<u64, String> {
    state.core.catalog_revision().await
}

#[tauri::command]
async fn core_available_models(
    state: tauri::State<'_, DesktopState>,
    executor: agent_domain::ExecutorRef,
    selected_model: Option<String>,
    task_id: Option<agent_domain::TaskId>,
    refresh: Option<bool>,
) -> Result<driver_api::ModelCatalog, String> {
    state
        .core
        .cached_model_catalog(
            &executor,
            selected_model.as_deref(),
            task_id.as_ref(),
            refresh.unwrap_or(false),
        )
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_pending_approvals(
    state: tauri::State<'_, DesktopState>,
    task_id: String,
    limit: Option<usize>,
) -> Result<Vec<agent_protocol::PendingApproval>, String> {
    let task_id = task_id
        .parse::<TaskId>()
        .map_err(|error| error.to_string())?;
    state
        .core
        .pending_approvals(&task_id, limit.unwrap_or(20))
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_query_history(
    state: tauri::State<'_, DesktopState>,
    query: agent_core::history::HistoryQuery,
) -> Result<agent_core::history::HistoryPage, String> {
    state.core.query_history(&query).await
}

#[tauri::command]
async fn core_search_conversations(
    state: tauri::State<'_, DesktopState>,
    text: String,
) -> Result<Vec<agent_core::history::ConversationMatch>, String> {
    state.core.search_conversations(&text).await
}

#[tauri::command]
async fn core_timeline(
    state: tauri::State<'_, DesktopState>,
    task_id: String,
) -> Result<Vec<TimelineItem>, String> {
    let task_id = task_id
        .parse::<TaskId>()
        .map_err(|error| error.to_string())?;
    state
        .core
        .timeline(&task_id)
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_live_thought_preview(
    state: tauri::State<'_, DesktopState>,
    item_id: String,
) -> Result<Option<String>, String> {
    state.core.live_thought_preview(&item_id).await
}

#[tauri::command]
async fn core_timeline_snapshot(
    state: tauri::State<'_, DesktopState>,
    task_id: String,
) -> Result<agent_protocol::TimelineSnapshot, String> {
    let task_id = task_id
        .parse::<TaskId>()
        .map_err(|error| error.to_string())?;
    state.core.timeline_snapshot(&task_id).await
}

#[tauri::command]
async fn core_workspace_snapshots(
    state: tauri::State<'_, DesktopState>,
    task_id: String,
    limit: Option<usize>,
) -> Result<Vec<WorkspaceSnapshotSummary>, String> {
    let task_id = task_id
        .parse::<TaskId>()
        .map_err(|error| error.to_string())?;
    state
        .core
        .workspace_snapshots(&task_id, limit.unwrap_or(20))
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_build_context_preview(
    state: tauri::State<'_, DesktopState>,
    request: ContextPreviewRequest,
) -> Result<BuiltContextPackage, String> {
    state
        .core
        .build_context_preview(request)
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_build_edited_context_preview(
    state: tauri::State<'_, DesktopState>,
    edit: ContextEditRequest,
) -> Result<BuiltContextPackage, String> {
    state
        .core
        .build_edited_context_preview(edit)
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_execute(
    state: tauri::State<'_, DesktopState>,
    mut envelope: CommandEnvelope<CoreCommand>,
) -> Result<CommandAck, String> {
    if matches!(
        &envelope.payload,
        CoreCommand::RecordTestResult(_)
            | CoreCommand::RecordInstallationProbe(_)
            | CoreCommand::ReconcileMissingInstallation(_)
    ) {
        return Err("internal commands are not available to the UI".into());
    }
    envelope.actor = ActorRef::LocalUser;
    state.core.execute(envelope).await
}

#[tauri::command]
async fn core_invalidate_pending_command(
    state: tauri::State<'_, DesktopState>,
    mut envelope: CommandEnvelope<CoreCommand>,
) -> Result<agent_core::command_invalidation::CommandInvalidation, String> {
    envelope.actor = ActorRef::LocalUser;
    state.core.invalidate_pending_command(envelope).await
}

#[tauri::command]
async fn core_command_receipt(
    state: tauri::State<'_, DesktopState>,
    mut envelope: CommandEnvelope<CoreCommand>,
) -> Result<Option<CommandAck>, String> {
    if matches!(
        &envelope.payload,
        CoreCommand::RecordTestResult(_)
            | CoreCommand::RecordInstallationProbe(_)
            | CoreCommand::ReconcileMissingInstallation(_)
    ) {
        return Err("internal commands are not available to the UI".into());
    }
    envelope.actor = ActorRef::LocalUser;
    state.core.command_receipt(envelope).await
}

#[tauri::command]
async fn core_invalidate_approval_response(
    state: tauri::State<'_, DesktopState>,
    query: agent_core::approval_receipts::ApprovalReceiptQuery,
    original_version: u64,
) -> Result<agent_core::approval_receipts::ApprovalInvalidation, String> {
    state
        .core
        .invalidate_approval_response(query, original_version)
        .await
}

#[tauri::command]
async fn core_prepare_approval_response(
    state: tauri::State<'_, DesktopState>,
    mut envelope: CommandEnvelope<CoreCommand>,
) -> Result<agent_core::approval_receipts::ApprovalReceiptQuery, String> {
    envelope.actor = ActorRef::LocalUser;
    state.core.prepare_approval_response(envelope).await
}

#[tauri::command]
async fn core_approval_receipt(
    state: tauri::State<'_, DesktopState>,
    query: agent_core::approval_receipts::ApprovalReceiptQuery,
) -> Result<Option<agent_core::approval_receipts::ApprovalReceipt>, String> {
    state.core.approval_receipt(query).await
}

#[tauri::command]
async fn core_sync_events(
    state: tauri::State<'_, DesktopState>,
    after_sequence: u64,
    limit: usize,
) -> Result<Vec<EventEnvelope>, String> {
    state
        .core
        .sync_events(after_sequence, limit)
        .await
        .map_err(|error| error.clone())
}

#[tauri::command]
async fn core_subscribe(
    app: tauri::AppHandle,
    state: tauri::State<'_, DesktopState>,
    after_sequence: u64,
    subscription_id: String,
    on_event: Channel<EventStreamMessage>,
) -> Result<(), String> {
    if subscription_id.trim().is_empty() {
        return Err("subscriptionId must not be empty".into());
    }
    let subscription = state
        .core
        .subscribe(after_sequence)
        .await
        .map_err(|error| error.clone())?;
    let core = Arc::clone(&state.core);
    let (cancel_tx, mut cancel_rx) = oneshot::channel();
    let old = state
        .subscriptions
        .lock()
        .map_err(|error| error.to_string())?
        .insert(subscription_id.clone(), cancel_tx);
    if let Some(old) = old {
        let _ = old.send(());
    }

    tauri::async_runtime::spawn(async move {
        tokio::select! {
            () = pump_event_stream(core, subscription, after_sequence, on_event) => {}
            _ = &mut cancel_rx => {}
        }
        // The pump may exit on its own (e.g. after a terminal stream error);
        // drop the cancel entry so the map does not grow across reconnects.
        if let Some(subscriptions) = app.try_state::<DesktopState>()
            && let Ok(mut subscriptions) = subscriptions.subscriptions.lock()
        {
            subscriptions.remove(&subscription_id);
        }
    });
    Ok(())
}

#[tauri::command]
fn core_unsubscribe(
    state: tauri::State<'_, DesktopState>,
    subscription_id: String,
) -> Result<(), String> {
    if let Some(cancel) = state
        .subscriptions
        .lock()
        .map_err(|error| error.to_string())?
        .remove(&subscription_id)
    {
        let _ = cancel.send(());
    }
    Ok(())
}

async fn pump_event_stream(
    core: Arc<daemon::CoreClient>,
    mut subscription: agent_core::EventSubscription,
    after_sequence: u64,
    channel: Channel<EventStreamMessage>,
) {
    let mut last_sequence = after_sequence;
    if channel
        .send(EventStreamMessage::ReplayStarted {
            after_sequence: last_sequence,
        })
        .is_err()
    {
        return;
    }
    if send_ordered(&channel, &subscription.replay, &mut last_sequence).is_err() {
        return;
    }
    if channel
        .send(EventStreamMessage::CaughtUp { last_sequence })
        .is_err()
    {
        return;
    }

    loop {
        match subscription.live.recv().await {
            Ok(event) if event.sequence <= last_sequence => {}
            Ok(event) if event.sequence == last_sequence + 1 => {
                if send_event(&channel, event, &mut last_sequence).is_err() {
                    return;
                }
            }
            Ok(_) | Err(RecvError::Lagged(_)) => {
                // A transient storage failure must not kill the ordered stream;
                // retry with backoff before handing the error to the UI, which
                // will then resubscribe from its last applied sequence.
                let mut attempt = 0_u32;
                loop {
                    match sync_all_events(&core, last_sequence).await {
                        Ok(events) => {
                            if send_ordered(&channel, &events, &mut last_sequence).is_err() {
                                return;
                            }
                            break;
                        }
                        Err(message) => {
                            attempt += 1;
                            if attempt >= 3 {
                                let _ = channel.send(EventStreamMessage::Error {
                                    message,
                                    retryable: true,
                                    last_sequence,
                                });
                                return;
                            }
                            tokio::time::sleep(std::time::Duration::from_millis(
                                200_u64 << attempt,
                            ))
                            .await;
                        }
                    }
                }
            }
            Err(RecvError::Closed) => {
                let _ = channel.send(EventStreamMessage::Error {
                    message: "Core event stream closed".into(),
                    retryable: true,
                    last_sequence,
                });
                return;
            }
        }
    }
}

async fn sync_all_events(
    core: &daemon::CoreClient,
    after_sequence: u64,
) -> Result<Vec<EventEnvelope>, String> {
    let mut cursor = after_sequence;
    let mut events = Vec::new();
    loop {
        let page = core
            .sync_events(cursor, 1_000)
            .await
            .map_err(|error| error.clone())?;
        let page_len = page.len();
        if let Some(last) = page.last() {
            cursor = last.sequence;
        }
        events.extend(page);
        if page_len < 1_000 {
            return Ok(events);
        }
    }
}

fn send_ordered(
    channel: &Channel<EventStreamMessage>,
    events: &[EventEnvelope],
    last_sequence: &mut u64,
) -> tauri::Result<()> {
    for event in events {
        if event.sequence <= *last_sequence {
            continue;
        }
        send_event(channel, event.clone(), last_sequence)?;
    }
    Ok(())
}

fn send_event(
    channel: &Channel<EventStreamMessage>,
    event: EventEnvelope,
    last_sequence: &mut u64,
) -> tauri::Result<()> {
    let sequence = event.sequence;
    channel.send(EventStreamMessage::Event(Box::new(event)))?;
    *last_sequence = sequence;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// Starts one desktop instance and its owned Core child process.
///
/// # Panics
///
/// Panics when Tauri cannot initialize or run the platform event loop.
pub fn run() {
    let builder = tauri::Builder::default().manage(daemon::lifecycle::ExitControl::default());
    #[cfg(not(feature = "review-acceptance"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));
    builder
        .manage(agent_updates::AgentUpdates::default())
        .manage(app_update::AppUpdates::default())
        .manage(voice_input::VoiceInput::default())
        .manage(workspace_browser::WorkspaceWatchers::default())
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                daemon::lifecycle::request_exit(window.app_handle());
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window
                    .state::<workspace_browser::WorkspaceWatchers>()
                    .close_window(window.label());
                if window.label() == "main" {
                    service_diagnostics::record("desktop_window_destroyed", "stopping owned Core");
                    if let Some(service) =
                        window.try_state::<Arc<daemon::lifecycle::BackgroundService>>()
                    {
                        service.shutdown();
                    }
                    window
                        .state::<daemon::lifecycle::ExitControl>()
                        .approved
                        .store(true, std::sync::atomic::Ordering::Release);
                    window.app_handle().exit(0);
                }
            }
        })
        .on_page_load(|window, payload| {
            // Keep the static recovery screen reachable if the JS bundle fails.
            if window.label() == "main"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
            {
                let window = window.window();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    if !window.is_visible().unwrap_or(true) {
                        let _ = window.show();
                    }
                });
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            attention::install(app.handle());
            #[cfg(not(feature = "review-acceptance"))]
            app_update::start(app.handle());
            if let Some(window) = app.get_webview_window("main") {
                // Windows draws its own title bar in the web UI.
                #[cfg(target_os = "windows")]
                if let Err(error) = window.set_decorations(false) {
                    eprintln!("could not hide native title bar: {error}");
                }
                if let Err(error) = window_geometry::fit_to_work_area(&window) {
                    eprintln!("could not fit main window to screen: {error}");
                }
            }
            #[cfg(not(feature = "review-acceptance"))]
            {
                let app_data = app.path().app_data_dir()?;
                #[cfg(debug_assertions)]
                let app_data = development_data_directory(
                    app_data,
                    std::env::var_os("DOGCODES_DESKTOP_DATA_DIR"),
                )?;
                service_diagnostics::install(&app_data);
                agent_accounts::install(&app_data);
                app.manage(service_diagnostics::DiagnosticDirectory(app_data.clone()));
                app.manage(StartupExportGate(tokio::sync::Mutex::new(())));
                cef_install::start(app, &app_data);
                let service = Arc::new(daemon::lifecycle::BackgroundService::new(app_data.clone()));
                app.manage(service.clone());
                if let Ok(core) = tauri::async_runtime::block_on(service.start()) {
                    app.manage(StartupFailure(None));
                    app.manage(StartupStatus::Ready);
                    app.manage(DesktopState {
                        core: core.clone(),
                        subscriptions: Mutex::new(HashMap::new()),
                        export_gate: tokio::sync::Mutex::new(()),
                    });
                } else if SqliteStore::written_by_newer_version(app_data.join("app-v5.db")) {
                    // The service refuses newer data read-only; tell the user why.
                    app.manage(StartupFailure(Some(
                        StartupFailureCode::DatabaseFromNewerVersion,
                    )));
                    app.manage(StartupStatus::StorageRecoveryRequired);
                } else {
                    app.manage(StartupFailure(Some(StartupFailureCode::ServiceUnavailable)));
                    app.manage(StartupStatus::ServiceUnavailable);
                }
            }
            #[cfg(feature = "review-acceptance")]
            {
                #[cfg(not(feature = "review-acceptance"))]
                let app_data = app.path().app_data_dir()?;
                #[cfg(feature = "review-acceptance")]
                let app_data = review_acceptance::new_data_directory()?;
                if std::env::var_os("DOGCODES_TEST_CEF").is_some() {
                    cef_install::start(app, &app_data);
                }
                #[cfg(feature = "review-acceptance")]
                app.manage(review_acceptance::AcceptanceDirectory(app_data.clone()));
                agent_accounts::install(&app_data);
                // Recovery may finalize abandoned turns only while this host owns
                // the database's lifetime lease. A second app must not recover a live host.
                app.manage(service_diagnostics::DiagnosticDirectory(app_data.clone()));
                app.manage(StartupExportGate(tokio::sync::Mutex::new(())));
                let lease = match acquire_host_lease(&app_data) {
                    Ok(lease) => lease,
                    Err(code) => {
                        app.manage(StartupFailure(Some(code)));
                        app.manage(StartupStatus::StorageRecoveryRequired);
                        return Ok(());
                    }
                };
                app.manage(lease);
                let (store, scratch_path) = match prepare_desktop_storage(&app_data) {
                    Ok(storage) => storage,
                    Err(code) => {
                        app.manage(StartupFailure(Some(code)));
                        app.manage(StartupStatus::StorageRecoveryRequired);
                        return Ok(());
                    }
                };
                let store = Arc::new(store);
                let core = Arc::new(
                    Core::with_workspace_context(
                        store,
                        Arc::new(
                            GitWorkspaceContextProvider::default()
                                .with_review_directory(app_data.join("review")),
                        ),
                    )
                    .with_history_query_program(std::env::current_exe()?)
                    .with_browser_program(std::env::current_exe()?)
                    .with_browser_profiles(app_data.join("browser-profiles"))
                    .with_conversation_drafts(scratch_path.clone()),
                );
                if tauri::async_runtime::block_on(async {
                    core.recover_interrupted_turns().await?;
                    core.recover_queued_followups().await
                })
                .is_err()
                {
                    app.manage(StartupFailure(Some(
                        StartupFailureCode::HistoryRecoveryFailed,
                    )));
                    app.manage(StartupStatus::StorageRecoveryRequired);
                    return Ok(());
                }
                app.manage(StartupFailure(None));
                let fake_driver = Arc::new(FakeDriver::new("fake")?);
                tauri::async_runtime::block_on(async {
                    core.register_driver(fake_driver).await;
                    initialize_builtin_installations(&core).await;
                    tauri::async_runtime::spawn(Core::run_workflows(Arc::downgrade(&core)));
                });
                app.manage(DesktopState {
                    core: daemon::CoreClient::local_at(Arc::clone(&core), &app_data),
                    subscriptions: Mutex::new(HashMap::new()),
                    export_gate: tokio::sync::Mutex::new(()),
                });
                app.manage(StartupStatus::Ready);
                #[cfg(feature = "review-acceptance")]
                if let Some(window) = app.get_webview_window("main") {
                    window.set_title("dog.codes · ISOLATED REVIEW ACCEPTANCE")?;
                }
                #[cfg(feature = "review-acceptance")]
                let acceptance_app = app.handle().clone();
                let discovery_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if !cfg!(feature = "review-acceptance")
                        || (cfg!(feature = "review-acceptance")
                            && std::env::var_os("DOGCODES_RECOVERY_GUI").is_some())
                    {
                        scan_builtin_agents(Arc::clone(&core), Some(discovery_app)).await;
                    }
                    ensure_initial_conversation(Arc::clone(&core), scratch_path.clone()).await;
                    #[cfg(feature = "review-acceptance")]
                    match review_acceptance::seed(&core, &scratch_path).await {
                        Ok(false) if !review_acceptance::restart_test() => return,
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("isolated review fixture failed: {error}");
                            return;
                        }
                    }
                    #[cfg(feature = "review-acceptance")]
                    if let Some(window) = acceptance_app.get_webview_window("main")
                        && std::env::var_os("DOGCODES_REVIEW_MANUAL").is_none()
                    {
                        let script = if review_acceptance::history_test() {
                            include_str!("review_acceptance_history.js")
                        } else if review_acceptance::live::mixed_test() {
                            include_str!("review_acceptance_live_mixed.js")
                        } else if review_acceptance::live_test() {
                            include_str!("review_acceptance_live.js")
                        } else if review_acceptance::multi_test() {
                            include_str!("review_acceptance_multi.js")
                        } else {
                            include_str!("review_acceptance.js")
                        };
                        if let Err(error) = window.eval(script) {
                            eprintln!("isolated review injection failed: {error}");
                        }
                    }
                });
            }
            if let Some(state) = app.try_state::<DesktopState>() {
                // The notice has its own non-activating window even while main is minimized.
                computer_notice::start(app.handle(), state.core.clone())?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            voice_input::voice_input_download_size,
            voice_input::voice_input_install,
            voice_input::voice_input_start,
            voice_input::voice_input_cancel,
            voice_input::voice_input_finish,
            core_remote_control,
            core_lan_control,
            core_composer_context,
            core_execution_target,
            external_links::open_website,
            agent_login::open_agent_login,
            agent_login::open_agent_install,
            app_update::app_update_ready,
            app_update::app_update_install,
            attachments::core_save_attachment,
            attachments::core_attachment_upload_receipt,
            attachments::core_read_attachment,
            attachments::core_export_attachment,
            project_runs::core_project_runs,
            project_runs::watch::core_project_runs_watch,
            project_runs::watch::core_project_runs_unwatch,
            project_runs::core_project_runs_analyze,
            project_runs::core_project_run_edit,
            project_runs::core_project_run_operation,
            project_runs::core_project_run_open,
            terminal::core_terminal_open,
            terminal::core_terminal_open_on_target,
            terminal::core_terminal_release_target,
            terminal::core_terminal_list,
            terminal::core_terminal_get,
            terminal::core_terminal_read,
            terminal::core_terminal_input,
            terminal::core_terminal_resize,
            terminal::core_terminal_close,
            #[cfg(feature = "review-acceptance")]
            review_acceptance::report,
            #[cfg(feature = "review-acceptance")]
            review_acceptance::mutate_review_fixture,
            review_window::core_review_window_open,
            review_window::core_review_window_close,
            review_window::core_review_window_is_open,
            review_window::core_review_window_running,
            review_commands::core_review_query,
            review_commands::core_review_workspaces,
            task_deletion::core_task_deletion,
            review_commands::core_open_workspace_file,
            review_commands::core_workspace_file_applications,
            review_commands::core_reveal_workspace_file,
            attention::notify_attention,
            attention::set_attention_badge,
            attention::take_attention_click,
            attention::withdraw_attention,
            review_commands::core_reveal_workspace_directory,
            review_commands::core_workspace_file_path,
            clipboard::read_clipboard,
            workspace_browser::bridges::core_workspace_watch,
            workspace_browser::bridges::core_workspace_unwatch,
            workspace_browser::core_workspace_find_files,
            workspace_browser::core_workspace_roots,
            workspace_browser::core_workspace_directory,
            workspace_browser::core_workspace_preview,
            core_subagent_history,
            review_commands::core_review_snapshot_lease,
            review_commands::core_review_file,
            review_commands::core_review_git_action,
            review_commands::core_review_git_operation,
            review_commands::core_review_git_credential,
            review_commands::core_review_git_credential_answer,
            review_commands::core_review_git_advance,
            review_commands::core_review_git_close,
            review_commands::core_review_file_operation,
            review_commands::core_review_file_close,
            review_repairs::core_review_repair,
            review_commands::core_review_operations,
            review_commands::core_review_watch,
            review_commands::core_review_unwatch,
            review_commands::core_review_commit_summary,
            review_commands::core_review_history,
            review_commands::core_review_branches,
            review_commands::core_review_index,
            review_commands::core_review_discard,
            review_commands::core_review_batch_files,
            review_commands::core_review_preview,
            review_commands::core_review_reveal,
            review_commands::core_review_ignore,
            core_pick_project_directory,
            core_reveal_local_project,
            project_icon::core_project_icons,
            core_register_local_project,
            core_update_local_project,
            restart_application,
            daemon::lifecycle::core_service_restart,
            daemon::lifecycle::desktop_close_labels,
            show_main_window,
            core_startup_status,
            core_startup_diagnostics,
            core_export_startup_diagnostics,
            core_startup_trace,
            core_bootstrap,
            core_workflow,
            core_agent_preferences,
            core_agent_accounts,
            core_refresh_agent_accounts,
            core_history_preferences,
            core_computer_use,
            core_browser_use,
            core_browser_frame,
            browser_component::core_browser_component,
            cef_install::core_cef_status,
            cef_install::core_cef_layout,
            core_browser_import,
            core_phone_tools,
            core_phone_use,
            core_phone_watch,
            core_phone_video,
            computer_notice::core_computer_notice,
            computer_notice::computer_use_permissions,
            turn_review::core_review_executors,
            turn_review::core_turn_reviews,
            turn_review::core_fork_task,
            turn_review::core_fork_receipt,
            turn_review::core_review_source,
            turn_review::core_start_turn_review,
            turn_review::core_start_project_review,
            turn_review::core_cancel_turn_review,
            core_recovery_snapshot,
            core_prepare_session_rebuild,
            core_export_diagnostics,
            core_quota_snapshots,
            core_available_models,
            core_model_ready_executors,
            core_catalog_revision,
            agent_updates::core_check_agent_update,
            agent_updates::core_upgrade_agent,
            agent_updates::core_open_agent_updater,
            core_scan_agent,
            core_permission_catalog,
            core_timeline,
            core_timeline_snapshot,
            core_live_thought_preview,
            core_query_history,
            core_search_conversations,
            core_pending_approvals,
            core_workspace_snapshots,
            core_task_artifacts,
            review_commands::core_turn_undo,
            review_commands::core_turn_undo_status,
            review_commands::core_turn_undo_files,
            core_read_artifact,
            core_export_artifact,
            core_build_context_preview,
            core_build_edited_context_preview,
            core_execute,
            core_command_receipt,
            core_invalidate_pending_command,
            submission_intents::core_submission_intents,
            submission_intents::watch::core_submission_watch,
            submission_intents::watch::core_submission_unwatch,
            core_prepare_approval_response,
            core_invalidate_approval_response,
            core_approval_receipt,
            core_sync_events,
            core_subscribe,
            core_unsubscribe
        ])
        .build(tauri::generate_context!())
        .expect("failed to build dogcodes desktop")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { api, code, .. }
                if code != Some(tauri::RESTART_EXIT_CODE)
                    && !app
                        .state::<daemon::lifecycle::ExitControl>()
                        .approved
                        .load(std::sync::atomic::Ordering::Acquire) =>
            {
                api.prevent_exit();
                daemon::lifecycle::request_exit(app);
            }
            tauri::RunEvent::Exit => {
                if let Some(service) = app.try_state::<Arc<daemon::lifecycle::BackgroundService>>()
                {
                    service.shutdown();
                }
            }
            _ => {}
        });
}

async fn ensure_initial_conversation(core: Arc<Core>, scratch_path: std::path::PathBuf) {
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    if !snapshot.tasks.is_empty() {
        return;
    }

    let preferred_executor = snapshot
        .installations
        .iter()
        .filter(|installation| {
            installation.status == InstallationStatus::Ready
                && installation.target_id.is_none()
                && installation.provider_id.as_str() != "fake"
        })
        .min_by_key(|installation| {
            let priority = match installation.provider_id.as_str() {
                "codex" => 0,
                "claude-code" => 1,
                "kimi" => 2,
                "grok" => 3,
                _ => 10,
            };
            (priority, installation.provider_id.as_str())
        })
        .and_then(|installation| {
            ProviderId::parse(&installation.provider_id)
                .ok()
                .map(|provider_id| ExecutorRef {
                    provider_id,
                    installation_id: Some(installation.installation_id.to_string()),
                    account_id: None,
                })
        })
        .unwrap_or_else(|| ExecutorRef {
            provider_id: ProviderId::parse("fake").expect("fake provider id is valid"),
            installation_id: None,
            account_id: None,
        });

    let project_id = if let Some(project) = snapshot.projects.first() {
        project.project_id.clone()
    } else {
        let project_id = ProjectId::new();
        let mut register = CommandEnvelope::local(CoreCommand::RegisterProject(RegisterProject {
            target_id: None,
            additional_directories: vec![],
            project_id: project_id.clone(),
            display_name: SCRATCH_PROJECT_NAME.into(),
            path: scratch_path.to_string_lossy().into_owned(),
        }));
        register.actor = ActorRef::SystemRecovery;
        if core.execute(register).await.is_err() {
            return;
        }
        project_id
    };

    let Ok(latest) = core.bootstrap().await else {
        return;
    };
    if !latest.tasks.is_empty() {
        return;
    }
    let mut create = CommandEnvelope::local(CoreCommand::CreateTask(CreateTask {
        task_id: TaskId::new(),
        project_id,
        title: UNTITLED_TASK_TITLE.into(),
        preferred_executor,
    }));
    create.actor = ActorRef::SystemRecovery;
    let _ = core.execute(create).await;
}

async fn scan_builtin_agents(core: Arc<Core>, app: Option<tauri::AppHandle>) {
    let mut scans = tokio::task::JoinSet::new();
    for source in BUILTIN_AGENT_MANIFESTS {
        let core = Arc::clone(&core);
        let app = app.clone();
        scans.spawn(async move {
            let _ = scan_builtin_agent(core, source, false).await;
            if let Some(app) = app {
                let _ = app.emit("quota-provider-ready", ());
            }
        });
    }
    while scans.join_next().await.is_some() {}
}

pub(crate) use agent_registry::BUILTIN_MANIFESTS as BUILTIN_AGENT_MANIFESTS;

async fn scan_builtin_agent(
    core: Arc<Core>,
    source: &'static str,
    fresh: bool,
) -> Result<(), String> {
    static SCANS: std::sync::OnceLock<agent_scan::ScanCoordinator> = std::sync::OnceLock::new();
    let manifest =
        ProviderManifest::parse_toml(source).map_err(|_| "invalid agent manifest".to_string())?;
    let key = format!("{:p}:{}", Arc::as_ptr(&core), manifest.id);
    let coordinator = SCANS.get_or_init(Default::default);
    let probe = async move {
        let mut diagnostic = agent_scan::ScanDiagnostic::begin(manifest.id.as_str(), fresh);
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(90),
            Box::pin(scan_builtin_agent_inner(core, source)),
        )
        .await
        .unwrap_or_else(|_| Err("agent detection timed out".to_string()));
        diagnostic.finish(&result);
        result
    };
    if fresh {
        coordinator.run_fresh(key, probe).await
    } else {
        coordinator.run(key, probe).await
    }
}

pub(crate) async fn initialize_builtin_installations(core: &Arc<Core>) {
    let mut builtin_providers = std::collections::HashSet::new();
    for source in BUILTIN_AGENT_MANIFESTS {
        if let Ok(manifest) = ProviderManifest::parse_toml(source) {
            builtin_providers.insert(manifest.id.as_str().to_owned());
            core.select_installation(manifest.id.as_str(), None).await;
        }
    }
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    for installation in snapshot.installations {
        if installation.provider_id == "fake"
            || builtin_providers.contains(&installation.provider_id)
        {
            continue;
        }
        core.select_installation(&installation.provider_id, None)
            .await;
        let mut envelope = CommandEnvelope::local(CoreCommand::ReconcileMissingInstallation(
            ReconcileMissingInstallation {
                installation_id: installation.installation_id,
                provider_id: installation.provider_id,
                executable: installation.executable,
            },
        ));
        envelope.actor = ActorRef::SystemRecovery;
        let _ = core.execute(envelope).await;
    }
}

async fn scan_builtin_agent_inner(core: Arc<Core>, source: &str) -> Result<(), String> {
    let manifest =
        ProviderManifest::parse_toml(source).map_err(|_| "invalid agent manifest".to_string())?;
    let context = DiscoveryContext::from_current_process();
    service_diagnostics::record(
        "agent_discovery_begin",
        &format!("provider={}", manifest.id),
    );
    let preferred = match terminal_installation::preferred_executable(&manifest, &context).await {
        Ok(path) => path,
        Err(error) => {
            core.select_installation(manifest.id.as_str(), None).await;
            return Err(error);
        }
    };
    service_diagnostics::record(
        "agent_discovery_end",
        &format!(
            "provider={} executable={}",
            manifest.id,
            preferred
                .as_ref()
                .map_or_else(|| "<not-found>".into(), |path| path.to_string_lossy())
        ),
    );
    core.select_installation(
        manifest.id.as_str(),
        preferred
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
    )
    .await;
    let executables = preferred.into_iter().collect::<Vec<_>>();
    scan_discovered_agents(core, &manifest, executables).await
}

async fn scan_discovered_agents(
    core: Arc<Core>,
    manifest: &ProviderManifest,
    executables: Vec<std::path::PathBuf>,
) -> Result<(), String> {
    let snapshot = core
        .bootstrap()
        .await
        .map_err(|_| "installation snapshot unavailable".to_string())?;
    let discovered_paths = executables
        .iter()
        .map(|executable| executable.to_string_lossy().into_owned())
        .collect::<BTreeSet<_>>();
    let registered = core.registered_executors().await;
    let mut readiness_paths = discovered_paths.clone();
    for executable in executables {
        service_diagnostics::record(
            "agent_version_probe_begin",
            &format!(
                "provider={} executable={}",
                manifest.id,
                executable.display()
            ),
        );
        let report = probe_installation(manifest, executable)
            .await
            .map_err(|_| "agent installation probe failed".to_string())?;
        service_diagnostics::record(
            "agent_version_probe_end",
            &format!(
                "provider={} executable={} status={:?} version={:?} elapsed_ms={} diagnostic={:?}",
                manifest.id,
                report.executable.display(),
                report.status,
                report.version,
                report.elapsed_millis,
                report.diagnostic
            ),
        );
        // agy holds its credential lock for the entire live session, including
        // the idle time between turns. Re-probing a verified, unchanged driver
        // would wait behind that session and downgrade Ready until scan timeout.
        // Keep the same driver too: replacing it would orphan its live sessions.
        let reuse_antigravity = manifest.protocol.kind == "antigravity"
            && matches!(report.status, ProbeStatus::Installed | ProbeStatus::Ready)
            && snapshot.installations.iter().any(|previous| {
                previous.provider_id == report.provider_id.as_str()
                    && std::path::Path::new(&previous.executable) == report.executable
                    && previous.fingerprint == report.fingerprint
                    && previous.status == InstallationStatus::Ready
                    && registered.iter().any(|executor| {
                        executor.provider_id.as_str() == previous.provider_id
                            && executor.installation_id.as_deref()
                                == Some(previous.installation_id.as_str())
                    })
            });
        let status = match report.status {
            ProbeStatus::Installed | ProbeStatus::Ready if reuse_antigravity => {
                readiness_paths.remove(&report.executable.to_string_lossy().into_owned());
                InstallationStatus::Ready
            }
            ProbeStatus::Installed => InstallationStatus::Installed,
            ProbeStatus::NotConfigured => InstallationStatus::NotConfigured,
            ProbeStatus::Ready => InstallationStatus::Ready,
            ProbeStatus::UnsupportedVersion => InstallationStatus::UnsupportedVersion,
            ProbeStatus::Broken => InstallationStatus::Broken,
        };
        let mut envelope = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
            RecordInstallationProbe {
                target_id: None,
                provider_id: report.provider_id.to_string(),
                executable: report.executable.to_string_lossy().into_owned(),
                fingerprint: report.fingerprint,
                status,
                version: report.version.map(|version| version.to_string()),
                version_text: report.version_text,
                diagnostic: report.diagnostic,
                elapsed_millis: report.elapsed_millis,
            },
        ));
        envelope.actor = ActorRef::SystemRecovery;
        let _ = core.execute(envelope).await;
    }

    for installation in snapshot.installations.iter().filter(|installation| {
        installation.target_id.is_none()
            && is_missing_from_successful_scan(
                &installation.provider_id,
                &installation.executable,
                manifest.id.as_str(),
                &discovered_paths,
            )
    }) {
        let mut envelope = CommandEnvelope::local(CoreCommand::ReconcileMissingInstallation(
            ReconcileMissingInstallation {
                installation_id: installation.installation_id.clone(),
                provider_id: installation.provider_id.clone(),
                executable: installation.executable.clone(),
            },
        ));
        envelope.actor = ActorRef::SystemRecovery;
        let _ = core.execute(envelope).await;
    }

    service_diagnostics::record(
        "agent_readiness_begin",
        &format!(
            "provider={} protocol={}",
            manifest.id, manifest.protocol.kind
        ),
    );
    match manifest.protocol.kind.as_str() {
        "app_server_json_rpc" => register_ready_codex_drivers(core, &discovered_paths).await,
        "acp" => register_ready_acp_drivers(core, manifest, &discovered_paths).await,
        "pi_rpc" => register_ready_pi_drivers(core, manifest, &discovered_paths).await,
        "claude_stream_json" => {
            register_ready_claude_drivers(core, manifest, &discovered_paths).await;
        }
        "antigravity" => {
            register_ready_antigravity_drivers(core, manifest, &readiness_paths).await;
        }
        "zcode_app_server" => {
            register_ready_zcode_drivers(core, manifest, &discovered_paths).await;
        }
        // Custom protocols (e.g. ZCode app-server) stay discovery-only until a
        // dedicated driver crate lands behind an M0 fact probe.
        _ => {}
    }
    service_diagnostics::record("agent_readiness_end", &format!("provider={}", manifest.id));
    Ok(())
}

/// Provider accounts can be read even when model/session readiness fails.
fn provider_account_monitor(
    installation: &agent_protocol::InstallationSummary,
    executable: &agent_runtime::TargetExecutable,
    session: Option<Arc<dyn driver_api::QuotaProvider>>,
) -> Option<Arc<provider_quota::AccountMonitor>> {
    let executor = ExecutorRef {
        provider_id: agent_domain::ProviderId::parse(&installation.provider_id).ok()?,
        installation_id: Some(installation.installation_id.to_string()),
        account_id: None,
    };
    provider_quota::AccountMonitor::new(executor, executable, installation.version.clone(), session)
        .map(Arc::new)
}

async fn register_provider_account_monitor(
    core: &Core,
    installation: &agent_protocol::InstallationSummary,
    session: Option<Arc<dyn driver_api::QuotaProvider>>,
) -> bool {
    let executable = agent_runtime::TargetExecutable::local(&installation.executable);
    let Some(monitor) = provider_account_monitor(installation, &executable, session) else {
        return false;
    };
    core.register_quota_provider(monitor).await;
    true
}

/// Probe the native ACP control plane before registering an execution driver.
async fn register_ready_acp_drivers(
    core: Arc<Core>,
    manifest: &ProviderManifest,
    discovered_paths: &BTreeSet<String>,
) {
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    for installation in snapshot.installations.iter().filter(|installation| {
        installation.target_id.is_none()
            && installation.provider_id == manifest.id.as_str()
            && discovered_paths.contains(&installation.executable)
            && installation.status != InstallationStatus::UnsupportedVersion
    }) {
        register_provider_account_monitor(&core, installation, None).await;
        let executable = std::path::PathBuf::from(&installation.executable);
        let mut args = manifest.discovery.launch_args.clone();
        // An app-bundled CLI script (the Qoder desktop apps) runs through the
        // app's own Electron binary; acp-driver switches to node mode for this
        // shape. Their standalone CLIs run directly.
        if let Some(script) = manifest.bundled_script_for(&executable) {
            args.insert(0, script.to_string_lossy().into_owned());
        }
        let launch = acp_driver::AcpLaunch {
            executable: executable.into(),
            args,
        };
        register_probed_acp_driver(&core, manifest, installation, launch).await;
        // Accounts sign in on their own, so they run even when the default login does not.
        agent_accounts::register_account_drivers(&core, installation, false).await;
    }
}

async fn register_probed_acp_driver(
    core: &Arc<Core>,
    manifest: &ProviderManifest,
    installation: &agent_protocol::InstallationSummary,
    launch: acp_driver::AcpLaunch,
) {
    let started = std::time::Instant::now();
    // Keep the authenticated connection. CodeBuddy's existing cwd check retires
    // this readiness connection before opening a task in another workspace.
    let readiness = acp_driver::AcpDriver::connect_ready(
        manifest.id.as_str(),
        installation.installation_id.as_str(),
        launch,
        installation.version.clone(),
    )
    .await;
    let elapsed_millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    record_readiness_error(installation, readiness.as_ref().err());
    match readiness {
        Ok(driver) => {
            let driver = Arc::new(driver);
            core.register_driver(driver.clone()).await;
            core.warm_agent_catalogs(driver.executor()).await;
            // Native account queries do not submit model prompts.
            if !register_provider_account_monitor(core, installation, Some(driver.clone())).await {
                core.register_quota_provider(driver).await;
            }
            if installation.status != InstallationStatus::Ready {
                record_readiness(
                    core,
                    installation,
                    InstallationStatus::Ready,
                    None,
                    elapsed_millis,
                )
                .await;
            }
        }
        Err(error @ driver_api::DriverError::NotConfigured(_)) => {
            record_readiness(
                core,
                installation,
                InstallationStatus::NotConfigured,
                Some(driver_api::failure::kind(&error).into()),
                elapsed_millis,
            )
            .await;
        }
        Err(_) => {
            record_readiness(
                core,
                installation,
                InstallationStatus::Broken,
                Some("ACP initialize handshake failed".into()),
                elapsed_millis,
            )
            .await;
        }
    }
}

async fn register_ready_pi_drivers(
    core: Arc<Core>,
    manifest: &ProviderManifest,
    paths: &BTreeSet<String>,
) {
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    for installation in snapshot.installations.iter().filter(|i| {
        i.target_id.is_none()
            && i.provider_id == manifest.id.as_str()
            && paths.contains(&i.executable)
            && i.status != InstallationStatus::UnsupportedVersion
    }) {
        register_provider_account_monitor(&core, installation, None).await;
        let started = std::time::Instant::now();
        let executable = std::path::PathBuf::from(&installation.executable);
        let result = pi_driver::PiDriver::connect_ready(
            installation.installation_id.as_str(),
            executable,
            installation.version.clone(),
        )
        .await;
        record_readiness_error(installation, result.as_ref().err());
        let (status, diagnostic) = match result {
            Ok(driver) => {
                let driver = Arc::new(driver);
                core.register_driver(driver.clone()).await;
                core.warm_agent_catalogs(driver.executor()).await;
                register_provider_account_monitor(&core, installation, Some(driver)).await;
                (InstallationStatus::Ready, None)
            }
            Err(error @ driver_api::DriverError::NotConfigured(_)) => (
                InstallationStatus::NotConfigured,
                Some(driver_api::failure::kind(&error).into()),
            ),
            Err(_) => (
                InstallationStatus::Broken,
                Some("Pi RPC readiness probe failed".into()),
            ),
        };
        record_readiness(
            &core,
            installation,
            status,
            diagnostic,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        )
        .await;
    }
}

/// Registers the native stream-json driver for Claude Code installations
/// after a real control-plane probe; no npm adapter is required or launched.
async fn register_ready_claude_drivers(
    core: Arc<Core>,
    manifest: &ProviderManifest,
    discovered_paths: &BTreeSet<String>,
) {
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    for installation in snapshot.installations.iter().filter(|installation| {
        installation.target_id.is_none()
            && installation.provider_id == manifest.id.as_str()
            && discovered_paths.contains(&installation.executable)
            && installation.status != InstallationStatus::UnsupportedVersion
    }) {
        let started = std::time::Instant::now();
        let executable = std::path::PathBuf::from(&installation.executable);
        let readiness = ClaudeDriver::connect_ready(
            manifest.id.as_str(),
            installation.installation_id.as_str(),
            executable,
            installation.version.clone(),
            driver_api::SessionResumeCapability::Supported,
        )
        .await;
        let elapsed_millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        record_readiness_error(installation, readiness.as_ref().err());
        match readiness {
            Ok(driver) => {
                let driver = Arc::new(driver);
                core.register_driver(driver.clone()).await;
                core.warm_agent_catalogs(driver.executor()).await;
                core.register_quota_provider(driver).await;
                if installation.status != InstallationStatus::Ready {
                    record_readiness(
                        &core,
                        installation,
                        InstallationStatus::Ready,
                        None,
                        elapsed_millis,
                    )
                    .await;
                }
            }
            Err(error @ driver_api::DriverError::NotConfigured(_)) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::NotConfigured,
                    Some(driver_api::failure::kind(&error).into()),
                    elapsed_millis,
                )
                .await;
            }
            Err(_) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::Broken,
                    Some("Claude Code stream-json handshake failed".into()),
                    elapsed_millis,
                )
                .await;
            }
        }
        // Accounts sign in on their own, so they run even when the default login does not.
        agent_accounts::register_account_drivers(&core, installation, false).await;
    }
}

async fn register_ready_codex_drivers(core: Arc<Core>, discovered_paths: &BTreeSet<String>) {
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    for installation in snapshot.installations.iter().filter(|installation| {
        installation.target_id.is_none()
            && installation.provider_id == "codex"
            && discovered_paths.contains(&installation.executable)
            && installation.status != InstallationStatus::UnsupportedVersion
    }) {
        let Some(version) = installation.version.clone() else {
            continue;
        };
        let started = std::time::Instant::now();
        let readiness = CodexDriver::connect_ready(
            std::path::Path::new(&installation.executable),
            installation.installation_id.to_string(),
            version,
        )
        .await;
        record_readiness_error(installation, readiness.as_ref().err());
        let elapsed_millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        match readiness {
            Ok(driver) => {
                let driver = Arc::new(driver);
                core.register_driver(driver.clone()).await;
                core.warm_agent_catalogs(driver.executor()).await;
                core.register_quota_provider(driver).await;
                if installation.status != InstallationStatus::Ready {
                    record_readiness(
                        &core,
                        installation,
                        InstallationStatus::Ready,
                        None,
                        elapsed_millis,
                    )
                    .await;
                }
            }
            Err(error @ driver_api::DriverError::NotConfigured(_)) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::NotConfigured,
                    Some(driver_api::failure::kind(&error).into()),
                    elapsed_millis,
                )
                .await;
            }
            Err(_) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::Broken,
                    Some("Codex App Server readiness probe failed".into()),
                    elapsed_millis,
                )
                .await;
            }
        }
        // Accounts sign in on their own, so they run even when the default login does not.
        agent_accounts::register_account_drivers(&core, installation, false).await;
    }
}

/// Registers the native stream-json driver for Antigravity installations
/// after a real event-surface probe; no extra dependencies are required.
async fn register_ready_antigravity_drivers(
    core: Arc<Core>,
    manifest: &ProviderManifest,
    discovered_paths: &BTreeSet<String>,
) {
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    for installation in snapshot.installations.iter().filter(|installation| {
        installation.target_id.is_none()
            && installation.provider_id == manifest.id.as_str()
            && discovered_paths.contains(&installation.executable)
            && installation.status != InstallationStatus::UnsupportedVersion
    }) {
        let started = std::time::Instant::now();
        let executable = std::path::PathBuf::from(&installation.executable);
        let readiness = antigravity_driver::AntigravityDriver::connect_ready(
            manifest.id.as_str(),
            installation.installation_id.as_str(),
            executable.into(),
            installation.version.clone(),
        )
        .await;
        record_readiness_error(installation, readiness.as_ref().err());
        let elapsed_millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        match readiness {
            Ok(driver) => {
                let driver = Arc::new(driver);
                core.register_driver(driver.clone()).await;
                core.warm_agent_catalogs(driver.executor()).await;
                core.register_quota_provider(driver).await;
                if installation.status != InstallationStatus::Ready {
                    record_readiness(
                        &core,
                        installation,
                        InstallationStatus::Ready,
                        None,
                        elapsed_millis,
                    )
                    .await;
                }
            }
            Err(error @ driver_api::DriverError::NotConfigured(_)) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::NotConfigured,
                    Some(driver_api::failure::kind(&error).into()),
                    elapsed_millis,
                )
                .await;
            }
            Err(_) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::Broken,
                    Some("agy stream-json event surface probe failed".into()),
                    elapsed_millis,
                )
                .await;
            }
        }
    }
}

/// Registers the native account monitor independently of model readiness.
/// Only a successful zero-model-call probe registers the execution driver.
async fn register_ready_zcode_drivers(
    core: Arc<Core>,
    manifest: &ProviderManifest,
    discovered_paths: &BTreeSet<String>,
) {
    let Ok(snapshot) = core.bootstrap().await else {
        return;
    };
    for installation in snapshot.installations.iter().filter(|installation| {
        installation.target_id.is_none()
            && installation.provider_id == manifest.id.as_str()
            && discovered_paths.contains(&installation.executable)
            && installation.status != InstallationStatus::UnsupportedVersion
    }) {
        let started = std::time::Instant::now();
        // The manifest probes the app binary; the driver additionally needs
        // the bundled CLI script next to it.
        let app_binary = std::path::PathBuf::from(&installation.executable);
        let Some(resources) = agent_runtime::electron_resources_directory(&app_binary) else {
            continue;
        };
        let launch = zcode_driver::ZcodeLaunch {
            app_binary,
            cli_script: resources.join("glm/zcode.cjs"),
        };
        // The personal account's monitor GET does not need a model catalog or
        // an app-server session. Keep it available when model readiness fails.
        if let Ok(monitor) = ZcodeDriver::new(
            manifest.id.as_str(),
            installation.installation_id.as_str(),
            launch.clone(),
            installation.version.clone(),
            driver_api::SessionResumeCapability::Unknown,
        ) {
            core.register_quota_provider(Arc::new(monitor)).await;
        }
        let readiness = ZcodeDriver::connect_ready(
            manifest.id.as_str(),
            installation.installation_id.as_str(),
            launch,
            installation.version.clone(),
            driver_api::SessionResumeCapability::Unknown,
        )
        .await;
        record_readiness_error(installation, readiness.as_ref().err());
        let elapsed_millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        match readiness {
            Ok(driver) => {
                let driver = Arc::new(driver);
                core.register_driver(driver.clone()).await;
                core.warm_agent_catalogs(driver.executor()).await;
                // Reuse the ready driver for both account and task-scoped usage.
                core.register_quota_provider(driver).await;
                if installation.status != InstallationStatus::Ready {
                    record_readiness(
                        &core,
                        installation,
                        InstallationStatus::Ready,
                        None,
                        elapsed_millis,
                    )
                    .await;
                }
            }
            Err(error @ driver_api::DriverError::NotConfigured(_)) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::NotConfigured,
                    Some(driver_api::failure::kind(&error).into()),
                    elapsed_millis,
                )
                .await;
            }
            Err(_) => {
                record_readiness(
                    &core,
                    installation,
                    InstallationStatus::Broken,
                    Some("zcode app-server probe failed".into()),
                    elapsed_millis,
                )
                .await;
            }
        }
    }
}

fn record_readiness_error(
    installation: &agent_protocol::InstallationSummary,
    error: Option<&driver_api::DriverError>,
) {
    if let Some(error) = error {
        // Metadata-handshake errors only; never capture raw native stdio. The
        // service recorder applies the same redaction and size cap as other events.
        service_diagnostics::record(
            "agent_readiness_error",
            &format!(
                "provider={} kind={} error={error}",
                installation.provider_id,
                driver_api::failure::kind(error),
            ),
        );
    }
}

pub(crate) async fn record_readiness(
    core: &Arc<Core>,
    installation: &agent_protocol::InstallationSummary,
    status: InstallationStatus,
    diagnostic: Option<String>,
    elapsed_millis: u64,
) {
    service_diagnostics::record(
        "agent_readiness_result",
        &format!(
            "provider={} status={status:?} elapsed_ms={elapsed_millis} diagnostic={diagnostic:?}",
            installation.provider_id
        ),
    );
    let mut envelope = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
        RecordInstallationProbe {
            target_id: installation.target_id.clone(),
            provider_id: installation.provider_id.clone(),
            executable: installation.executable.clone(),
            fingerprint: installation.fingerprint.clone(),
            status,
            version: installation.version.clone(),
            version_text: installation.version_text.clone(),
            diagnostic,
            elapsed_millis,
        },
    ));
    envelope.actor = ActorRef::SystemRecovery;
    let _ = core.execute(envelope).await;
}

fn is_missing_from_successful_scan(
    installation_provider: &str,
    installation_executable: &str,
    scanned_provider: &str,
    discovered_paths: &BTreeSet<String>,
) -> bool {
    installation_provider == scanned_provider
        && !discovered_paths.contains(installation_executable)
        // PATH and manifest candidates are discovery hints, not proof that a
        // previously verified absolute executable was uninstalled. Desktop
        // app bundles are especially easy to miss when the launcher inherits
        // a different PATH. Only emit `installation_removed` after the stored
        // executable itself has actually disappeared.
        && matches!(
            std::fs::metadata(installation_executable),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn provider_account_monitors_register_before_an_execution_driver_is_ready() {
        let core = Arc::new(Core::new(Arc::new(SqliteStore::open_in_memory().unwrap())));
        for provider in [
            "opencode",
            "pi",
            "deepseek-harness",
            "minimax-code",
            "codebuddy",
        ] {
            let mut command = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
                RecordInstallationProbe {
                    target_id: None,
                    provider_id: provider.into(),
                    executable: format!("/fixture/{provider}"),
                    fingerprint: "account-monitor-fixture".into(),
                    status: InstallationStatus::NotConfigured,
                    version: Some("1.0.0".into()),
                    version_text: None,
                    diagnostic: None,
                    elapsed_millis: 0,
                },
            ));
            command.actor = ActorRef::SystemRecovery;
            core.execute(command).await.unwrap();
            let installation = core
                .bootstrap()
                .await
                .unwrap()
                .installations
                .into_iter()
                .find(|i| i.provider_id == provider)
                .unwrap();
            assert_eq!(
                register_provider_account_monitor(&core, &installation, None).await,
                provider != "codebuddy"
            );
        }
        // Monitoring does not grant model readiness or register an execution process.
        assert!(core.registered_executors().await.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn zcode_account_quota_survives_model_readiness_failure() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("Contents/MacOS/ZCode");
        let resources = directory.path().join("Contents/Resources");
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::create_dir_all(resources.join("glm")).unwrap();
        std::fs::create_dir_all(resources.join("config/provider")).unwrap();
        std::fs::write(resources.join("glm/zcode.cjs"), "").unwrap();
        std::fs::write(resources.join("config/provider/zcode-builtin.json"), "{}").unwrap();
        // Isolated native/account helpers. No user credentials or provider calls.
        std::fs::write(&executable, r#"#!/bin/sh
if [ "$1" = "-e" ]; then
  input=$(cat)
  case "$input" in
    *quota_identity*) echo '{"identity":"fixture-account"}' ;;
    *'"action":"quota"'*) echo '{"identity":"fixture-account","snapshot":{"windows":[{"id":"5h","scope":null,"windowMinutes":300,"usedPercent":13,"resetsAtUnix":null}],"context":null,"collectedAtUnixMs":1,"staleAfterUnixMs":60001,"planType":"BigModel","source":"native_credentials_pull","confidence":"provider_reported","parserVersion":"fixture"}}' ;;
    *) echo '{"overlay":{"revision":"fixture","providers":{},"states":{}},"authorized":{},"checkedAt":0,"version":"fixture"}' ;;
  esac
  exit 0
fi
while IFS= read -r request; do
  id=$(printf '%s' "$request" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$request" in
    *provider/updateAccountConfig*) echo "{\"id\":$id,\"result\":{\"receivedRevision\":\"fixture\"}}" ;;
    *) echo "{\"id\":$id,\"error\":{\"code\":-32603,\"message\":\"Model config is missing\"}}" ;;
  esac
done
"#).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        #[cfg(target_os = "macos")]
        {
            let helper = directory
                .path()
                .join("Contents/Frameworks/ZCode Helper.app/Contents");
            std::fs::create_dir_all(helper.join("MacOS")).unwrap();
            std::fs::copy(&executable, helper.join("MacOS/ZCode Helper")).unwrap();
            let mut metadata = plist::Dictionary::new();
            metadata.insert("LSUIElement".into(), plist::Value::Boolean(true));
            plist::Value::Dictionary(metadata)
                .to_file_xml(helper.join("Info.plist"))
                .unwrap();
        }
        let manifest =
            ProviderManifest::parse_toml(include_str!("../../../../drivers/manifests/zcode.toml"))
                .unwrap();
        let core = Arc::new(Core::new(Arc::new(SqliteStore::open_in_memory().unwrap())));
        let mut probe = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
            RecordInstallationProbe {
                target_id: None,
                provider_id: "zcode".into(),
                executable: executable.to_string_lossy().into_owned(),
                fingerprint: "fixture".into(),
                status: InstallationStatus::Installed,
                version: Some("0.16.9".into()),
                version_text: Some("0.16.9".into()),
                diagnostic: None,
                elapsed_millis: 0,
            },
        ));
        probe.actor = ActorRef::SystemRecovery;
        core.execute(probe).await.unwrap();
        register_ready_zcode_drivers(
            core.clone(),
            &manifest,
            &BTreeSet::from([executable.to_string_lossy().into_owned()]),
        )
        .await;
        let installation = core.bootstrap().await.unwrap().installations.remove(0);
        assert_eq!(installation.status, InstallationStatus::NotConfigured);
        assert!(core.registered_executors().await.is_empty());
        // Exercise the desktop RPC entry point, not just the helper directly.
        let client = daemon::CoreClient::local(core);
        let views = client
            .quota_snapshots_for(None, Some(installation.installation_id.as_str()), true)
            .await
            .unwrap();
        assert_eq!(views.len(), 1);
        assert!(views[0].diagnostic.is_none(), "{views:?}");
        assert_eq!(
            views[0].quota.as_ref().unwrap().windows[0].used_percent,
            Some(13.0)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn antigravity_rescan_preserves_registered_driver_and_ready_status() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("agy");
        let script = r#"#!/bin/sh
case "$1" in
  --version) echo 1.2.13 ;;
  models) echo 'Usage: agy models [flags]' ;;
  *)
    echo probe >> "${0}.probes"
    echo '{"event":"init"}'
    cat > /dev/null
    ;;
esac
"#;
        std::fs::write(&executable, script).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let manifest = ProviderManifest::parse_toml(include_str!(
            "../../../../drivers/manifests/antigravity.toml"
        ))
        .unwrap();
        let core = Arc::new(Core::new(Arc::new(SqliteStore::open_in_memory().unwrap())));
        core.select_installation(
            "antigravity",
            Some(executable.to_string_lossy().into_owned()),
        )
        .await;
        // The first scan must probe the binary and may initialize native proxy
        // services. The deadline below applies to rescanning a registered driver.
        scan_discovered_agents(core.clone(), &manifest, vec![executable.clone()])
            .await
            .unwrap();
        for _ in 0..2 {
            core.select_installation(
                "antigravity",
                Some(executable.to_string_lossy().into_owned()),
            )
            .await;
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                scan_discovered_agents(core.clone(), &manifest, vec![executable.clone()]),
            )
            .await
            .expect("rescan must not wait for a live session's credential lock")
            .unwrap();
            assert_eq!(
                core.bootstrap().await.unwrap().installations[0].status,
                InstallationStatus::Ready
            );
        }
        let probes = executable.with_extension("probes");
        assert_eq!(std::fs::read_to_string(&probes).unwrap(), "probe\n");

        // A changed binary must still be validated, even with a registered driver.
        std::fs::write(&executable, format!("{script}\n# upgraded binary\n")).unwrap();
        scan_discovered_agents(core.clone(), &manifest, vec![executable.clone()])
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&probes).unwrap(), "probe\nprobe\n");

        // Persisted Ready alone is insufficient after a daemon restart.
        let cold_core = Arc::new(Core::new(Arc::new(SqliteStore::open_in_memory().unwrap())));
        let installation = core.bootstrap().await.unwrap().installations.remove(0);
        record_readiness(
            &cold_core,
            &installation,
            InstallationStatus::Ready,
            None,
            0,
        )
        .await;
        scan_discovered_agents(cold_core.clone(), &manifest, vec![executable])
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&probes).unwrap(),
            "probe\nprobe\nprobe\n"
        );
        assert_eq!(cold_core.registered_executors().await.len(), 1);
        core.select_installation("antigravity", Some("/different/agy".into()))
            .await;
        assert!(core.registered_executors().await.is_empty());
    }

    #[tokio::test]
    async fn local_project_is_persisted_and_new_task_uses_selected_directory() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = directory.path().join("项目 with spaces");
        std::fs::create_dir(&workspace).unwrap();
        let database = directory.path().join("state.db");
        let task_id = TaskId::new();
        let project_id;
        {
            let core = Arc::new(Core::new(Arc::new(SqliteStore::open(&database).unwrap())));
            project_id = register_local_project(
                &daemon::CoreClient::local(core.clone()),
                String::new(),
                workspace.to_str().unwrap().into(),
            )
            .await
            .unwrap();
            core.execute(CommandEnvelope::local(CoreCommand::CreateTask(
                CreateTask {
                    task_id: task_id.clone(),
                    project_id: project_id.clone(),
                    title: "目录验证".into(),
                    preferred_executor: ExecutorRef {
                        provider_id: ProviderId::parse("fake").unwrap(),
                        installation_id: None,
                        account_id: None,
                    },
                },
            )))
            .await
            .unwrap();
        }
        // Reopen the real SQLite store, rather than checking only in-memory UI state.
        let core = Arc::new(Core::new(Arc::new(SqliteStore::open(&database).unwrap())));
        let snapshot = core.bootstrap().await.unwrap();
        let task = snapshot
            .tasks
            .iter()
            .find(|task| task.task_id == task_id)
            .unwrap();
        assert_eq!(task.project_id, project_id);
        let project = snapshot
            .projects
            .iter()
            .find(|project| project.project_id == task.project_id)
            .unwrap();
        assert_eq!(
            project.path,
            crate::project_registry::plain_path(workspace.canonicalize().unwrap())
                .to_str()
                .unwrap()
        );
        assert_eq!(project.display_name, "项目 with spaces");
        assert!(!workspace.join(".git").exists());
    }

    #[tokio::test]
    async fn local_project_rejects_missing_paths_files_and_relative_paths_without_writing() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("file.txt");
        std::fs::write(&file, "fixture").unwrap();
        let core = Arc::new(Core::new(Arc::new(SqliteStore::open_in_memory().unwrap())));
        for path in [
            file.to_str().unwrap().to_owned(),
            directory.path().join("missing").to_str().unwrap().into(),
            "relative/path".into(),
        ] {
            assert!(
                register_local_project(
                    &daemon::CoreClient::local(core.clone()),
                    String::new(),
                    path
                )
                .await
                .is_err()
            );
        }
        assert!(core.bootstrap().await.unwrap().projects.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn local_project_reuses_existing_directory_through_symlinks() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = directory.path().join("workspace");
        let alias = directory.path().join("alias");
        std::fs::create_dir(&workspace).unwrap();
        std::os::unix::fs::symlink(&workspace, &alias).unwrap();
        let core = Arc::new(Core::new(Arc::new(SqliteStore::open_in_memory().unwrap())));
        let first = register_local_project(
            &daemon::CoreClient::local(core.clone()),
            "original".into(),
            workspace.to_str().unwrap().into(),
        )
        .await
        .unwrap();
        let second = register_local_project(
            &daemon::CoreClient::local(core.clone()),
            "original".into(),
            alias.to_str().unwrap().into(),
        )
        .await
        .unwrap();
        assert_eq!(first, second);
        assert_eq!(core.bootstrap().await.unwrap().projects.len(), 1);
    }

    #[tokio::test]
    async fn multi_directory_projects_normalize_persist_and_keep_distinct_roots() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("frontend");
        let second = directory.path().join("backend");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let core = Arc::new(Core::new(store));
        let project = register_local_multi_project(
            &daemon::CoreClient::local(core.clone()),
            "Product".into(),
            first.to_str().unwrap().into(),
            vec![
                second.to_str().unwrap().into(),
                second.to_str().unwrap().into(),
                first.to_str().unwrap().into(),
            ],
        )
        .await
        .unwrap();
        let snapshot = core.bootstrap().await.unwrap();
        let saved = snapshot
            .projects
            .iter()
            .find(|p| p.project_id == project)
            .unwrap();
        assert_eq!(
            saved.additional_directories,
            vec![
                crate::project_registry::plain_path(second.canonicalize().unwrap())
                    .to_str()
                    .unwrap()
            ]
        );
        let single = register_local_multi_project(
            &daemon::CoreClient::local(core.clone()),
            "Product".into(),
            first.to_str().unwrap().into(),
            vec![],
        )
        .await
        .unwrap();
        assert_ne!(single, project);
        assert!(
            register_local_multi_project(
                &daemon::CoreClient::local(core.clone()),
                "Bad".into(),
                first.to_str().unwrap().into(),
                vec!["relative".into()]
            )
            .await
            .is_err()
        );
        assert_eq!(core.bootstrap().await.unwrap().projects.len(), 2);
    }

    #[tokio::test]
    async fn editing_local_projects_normalizes_paths_and_rejects_stale_or_invalid_updates() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let core = Arc::new(Core::new(store.clone()));
        let client = daemon::CoreClient::local(core.clone());
        let path = first.path().to_str().unwrap().to_owned();
        let other = second.path().to_str().unwrap().to_owned();
        let id = register_local_multi_project(&client, "Before".into(), path.clone(), vec![])
            .await
            .unwrap();
        update_local_project(
            &client,
            id.clone(),
            1,
            " After ".into(),
            other.clone(),
            vec![path.clone(), path.clone(), other.clone()],
        )
        .await
        .unwrap();
        let project = core.bootstrap().await.unwrap().projects.remove(0);
        assert_eq!(project.project_id, id);
        assert_eq!(project.display_name, "After");
        assert_eq!(
            project.path,
            crate::project_registry::plain_path(second.path().canonicalize().unwrap())
                .to_str()
                .unwrap()
        );
        assert_eq!(
            project.additional_directories,
            vec![
                crate::project_registry::plain_path(first.path().canonicalize().unwrap())
                    .to_str()
                    .unwrap()
            ]
        );
        assert_eq!(project.stream_version, 2);
        assert!(
            update_local_project(&client, id.clone(), 1, "Stale".into(), path.clone(), vec![])
                .await
                .unwrap_err()
                .contains("backendText.mbd1d34ba")
        );
        assert!(
            update_local_project(
                &client,
                id,
                2,
                "Invalid".into(),
                path,
                vec!["relative".into()]
            )
            .await
            .is_err()
        );
        store.rebuild_projections().unwrap();
        assert_eq!(core.bootstrap().await.unwrap().projects, vec![project]);
    }

    #[test]
    fn startup_failures_are_classified_without_private_data_and_lease_is_exclusive() {
        let dir = tempfile::tempdir().unwrap();
        let lease = acquire_host_lease(dir.path()).unwrap();
        assert!(matches!(
            acquire_host_lease(dir.path()),
            Err(StartupFailureCode::HostLeaseUnavailable)
        ));
        drop(lease);
        assert!(acquire_host_lease(dir.path()).is_ok());
        std::fs::write(dir.path().join("app-v5.db"), b"private corrupt fixture").unwrap();
        assert!(matches!(
            prepare_desktop_storage(dir.path()),
            Err(StartupFailureCode::DatabaseCheckFailed)
        ));
        let value = startup_diagnostic_value(&StartupFailure(Some(
            StartupFailureCode::DatabaseCheckFailed,
        )))
        .to_string();
        assert!(value.contains("database_check_failed"));
        assert!(!value.contains("private"));
        assert!(!value.contains(dir.path().to_str().unwrap()));
        assert!(!dir.path().join("scratch").exists());
    }

    #[test]
    fn failed_storage_preparation_preserves_database_and_does_not_create_scratch() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("app-v5.db");
        std::fs::write(&path, b"damaged fixture").unwrap();
        assert!(prepare_desktop_storage(directory.path()).is_err());
        assert!(!directory.path().join("scratch").exists());
        assert_eq!(std::fs::read(path).unwrap(), b"damaged fixture");
    }

    #[test]
    fn newer_database_format_has_its_own_startup_code_and_is_left_unchanged() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("app-v5.db");
        drop(prepare_desktop_storage(directory.path()).unwrap());
        assert!(!SqliteStore::written_by_newer_version(&path));
        rusqlite::Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", agent_store::STORE_FORMAT_VERSION + 1)
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(SqliteStore::written_by_newer_version(&path));
        assert!(matches!(
            prepare_desktop_storage(directory.path()),
            Err(StartupFailureCode::DatabaseFromNewerVersion)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[cfg(all(debug_assertions, not(feature = "review-acceptance")))]
    #[test]
    fn development_data_directory_isolates_older_store_and_reopens_the_same_dev_store() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let path = root.join("app-v5.db");
        let current = agent_store::STORE_FORMAT_VERSION;
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE old_data(value TEXT); INSERT INTO old_data VALUES ('keep');",
        )
        .unwrap();
        db.pragma_update(None, "user_version", current - 1).unwrap();
        drop(db);
        let original = std::fs::read(&path).unwrap();
        let select = || development_data_directory(root.into(), None).unwrap();
        let dev = select();
        assert_eq!(dev, root.join(format!("dev-store-v{current}")));
        let (store, scratch) = prepare_desktop_storage(&dev).unwrap();
        assert_eq!(scratch, dev.join("scratch"));
        assert!(!root.join("scratch").exists());
        drop(store);
        assert_eq!(select(), dev);
        drop(prepare_desktop_storage(&select()).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(
            development_data_directory(root.into(), Some(root.into())).unwrap(),
            root
        );
        assert!(development_data_directory(root.into(), Some("relative".into())).is_err());
    }

    #[cfg(all(debug_assertions, not(feature = "review-acceptance")))]
    #[test]
    fn development_data_directory_preserves_first_launch_and_storage_errors() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let path = root.join("app-v5.db");
        let select = || development_data_directory(root.into(), None).unwrap();
        assert_eq!(select(), root);
        assert!(!path.exists());
        std::fs::write(&path, b"damaged fixture").unwrap();
        assert_eq!(select(), root);
        assert!(prepare_desktop_storage(&select()).is_err());
        let clean = root.join("clean");
        drop(prepare_desktop_storage(&clean).unwrap());
        assert_eq!(
            development_data_directory(clean.clone(), None).unwrap(),
            clean
        );
        rusqlite::Connection::open(clean.join("app-v5.db"))
            .unwrap()
            .pragma_update(None, "user_version", agent_store::STORE_FORMAT_VERSION + 1)
            .unwrap();
        assert_eq!(
            development_data_directory(clean.clone(), None).unwrap(),
            clean
        );
    }

    #[test]
    fn first_launch_prepares_store_and_scratch() {
        let directory = tempfile::tempdir().unwrap();
        let (_store, scratch) = prepare_desktop_storage(directory.path()).unwrap();
        assert!(scratch.is_dir());
        assert!(directory.path().join("app-v5.db").is_file());
    }

    #[test]
    fn artifact_commands_are_restricted_to_the_main_window() {
        assert!(require_main_artifact_window("main").is_ok());
        assert!(require_main_artifact_window("companion").is_err());
        assert!(require_main_artifact_window("remote").is_err());
    }

    #[test]
    fn successful_scan_only_reconciles_paths_that_actually_disappeared() {
        let directory = tempfile::tempdir().unwrap();
        let existing = directory.path().join("codex");
        std::fs::write(&existing, b"fixture").unwrap();
        let existing = existing.to_string_lossy().into_owned();
        let missing = directory
            .path()
            .join("removed-codex")
            .to_string_lossy()
            .into_owned();
        let discovered = BTreeSet::from([existing.clone()]);

        assert!(!is_missing_from_successful_scan(
            "codex",
            &existing,
            "codex",
            &discovered,
        ));
        // A transient PATH/manifest miss must not delete a still-present
        // desktop-bundled runtime from the installation projection.
        assert!(!is_missing_from_successful_scan(
            "codex",
            &existing,
            "codex",
            &BTreeSet::new(),
        ));
        assert!(is_missing_from_successful_scan(
            "codex",
            &missing,
            "codex",
            &discovered,
        ));
        assert!(!is_missing_from_successful_scan(
            "claude",
            &missing,
            "codex",
            &discovered,
        ));
    }

    #[test]
    fn the_claude_manifest_targets_the_native_stream_json_channel() {
        let manifest = ProviderManifest::parse_toml(include_str!(
            "../../../../drivers/manifests/claude-code.toml"
        ))
        .unwrap();
        assert_eq!(manifest.protocol.kind, "claude_stream_json");
        assert!(manifest.discovery.requires_executables.is_empty());
    }

    #[test]
    fn every_embedded_agent_manifest_is_valid() {
        for source in [
            include_str!("../../../../drivers/manifests/codex.toml"),
            include_str!("../../../../drivers/manifests/claude-code.toml"),
            include_str!("../../../../drivers/manifests/kimi.toml"),
            include_str!("../../../../drivers/manifests/grok.toml"),
            include_str!("../../../../drivers/manifests/zcode.toml"),
            include_str!("../../../../drivers/manifests/codebuddy.toml"),
            include_str!("../../../../drivers/manifests/workbuddy.toml"),
            include_str!("../../../../drivers/manifests/antigravity.toml"),
            include_str!("../../../../drivers/manifests/pi.toml"),
            include_str!("../../../../drivers/manifests/muse.toml"),
            include_str!("../../../../drivers/manifests/opencode.toml"),
            include_str!("../../../../drivers/manifests/deepseek-harness.toml"),
            include_str!("../../../../drivers/manifests/kiro.toml"),
            include_str!("../../../../drivers/manifests/qoder-cn.toml"),
            include_str!("../../../../drivers/manifests/qoder.toml"),
            include_str!("../../../../drivers/manifests/minimax-code.toml"),
        ] {
            ProviderManifest::parse_toml(source).unwrap();
        }
    }

    #[test]
    fn acp_providers_declare_a_launch_mode() {
        for source in [
            include_str!("../../../../drivers/manifests/kimi.toml"),
            include_str!("../../../../drivers/manifests/grok.toml"),
            include_str!("../../../../drivers/manifests/codebuddy.toml"),
        ] {
            let manifest = ProviderManifest::parse_toml(source).unwrap();
            assert!(
                !manifest.discovery.launch_args.is_empty()
                    || !manifest.discovery.requires_executables.is_empty(),
                "{} must declare launch args or an adapter requirement",
                manifest.id.as_str(),
            );
        }
    }

    #[tokio::test]
    async fn retired_provider_installations_are_reconciled_away_on_startup() {
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let core = Arc::new(Core::new(store.clone()));
        let remote = agent_domain::TargetId::new();
        for (provider, executable, target_id) in [
            ("cursor", "/Users/dev/.local/bin/cursor-agent", None),
            ("cursor", "/Users/dev/.cursor/versions/1/cursor-agent", None),
            ("cursor", "/remote/bin/cursor-agent", Some(remote.clone())),
            ("grok", "/Users/dev/.local/bin/grok", None),
            ("grok", "/remote/bin/grok", Some(remote.clone())),
        ] {
            let mut envelope = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
                RecordInstallationProbe {
                    target_id,
                    provider_id: provider.into(),
                    executable: executable.into(),
                    fingerprint: format!("fp-{executable}"),
                    status: InstallationStatus::Ready,
                    version: Some("1.0.0".into()),
                    version_text: Some("1.0.0".into()),
                    diagnostic: None,
                    elapsed_millis: 1,
                },
            ));
            envelope.actor = ActorRef::SystemRecovery;
            core.execute(envelope).await.unwrap();
        }
        initialize_builtin_installations(&core).await;
        let visible = core.bootstrap().await.unwrap().installations;
        assert!(!visible.iter().any(|item| item.provider_id == "cursor"));
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].provider_id, "grok");
        assert_eq!(visible[0].target_id, Some(remote));

        store.rebuild_projections().unwrap();
        let reopened = Core::new(store);
        let persisted = reopened.bootstrap().await.unwrap().installations;
        assert!(!persisted.iter().any(|item| item.provider_id == "cursor"));
        assert_eq!(persisted.len(), 2);
    }

    #[tokio::test]
    async fn empty_installation_creates_a_scratch_conversation_with_offline_fallback() {
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let core = Arc::new(Core::new(store));
        let scratch = tempfile::tempdir().unwrap();

        ensure_initial_conversation(Arc::clone(&core), scratch.path().to_path_buf()).await;

        let snapshot = core.bootstrap().await.unwrap();
        assert_eq!(snapshot.projects.len(), 1);
        assert_eq!(snapshot.projects[0].display_name, SCRATCH_PROJECT_NAME);
        assert_eq!(snapshot.projects[0].path, scratch.path().to_string_lossy());
        assert_eq!(snapshot.tasks.len(), 1);
        assert_eq!(
            snapshot.tasks[0].preferred_executor.provider_id.as_str(),
            "fake"
        );
        assert!(
            snapshot.tasks[0]
                .preferred_executor
                .installation_id
                .is_none()
        );
    }

    #[tokio::test]
    async fn scratch_conversation_prefers_the_exact_ready_agent_installation() {
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let core = Arc::new(Core::new(store));
        let scratch = tempfile::tempdir().unwrap();
        let mut probe = CommandEnvelope::local(CoreCommand::RecordInstallationProbe(
            RecordInstallationProbe {
                target_id: None,
                provider_id: "codex".into(),
                executable: "/opt/codex/bin/codex".into(),
                fingerprint: "ready-codex".into(),
                status: InstallationStatus::Ready,
                version: Some("1.0.0".into()),
                version_text: Some("codex 1.0.0".into()),
                diagnostic: None,
                elapsed_millis: 3,
            },
        ));
        probe.actor = ActorRef::SystemRecovery;
        core.execute(probe).await.unwrap();
        let installation_id = core.bootstrap().await.unwrap().installations[0]
            .installation_id
            .to_string();

        ensure_initial_conversation(Arc::clone(&core), scratch.path().to_path_buf()).await;

        let snapshot = core.bootstrap().await.unwrap();
        assert_eq!(
            snapshot.tasks[0].preferred_executor.provider_id.as_str(),
            "codex"
        );
        assert_eq!(
            snapshot.tasks[0]
                .preferred_executor
                .installation_id
                .as_deref(),
            Some(installation_id.as_str()),
        );
    }
}

#[tauri::command]
async fn core_subagent_history(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopState>,
    task_id: TaskId,
    item_id: String,
) -> Result<Vec<serde_json::Value>, String> {
    require_main_artifact_window(window.label())?;
    state
        .core
        .subagent_history(&task_id, &item_id)
        .await
        .map_err(|_| "backendText.mf83e3699".into())
}
