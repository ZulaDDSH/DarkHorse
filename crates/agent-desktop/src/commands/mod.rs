use agent_protocol::{JsonRpcRequest, JsonRpcResponse, RequestId};
use serde_json::Value;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

use crate::bridge::DesktopApp;
use crate::state::{DesktopConfig, HealthResponse, StudioSnapshot};

pub const HARNESS_EVENT_CHANNEL: &str = "harness-event";

#[derive(Debug, Clone)]
pub struct TauriState {
    pub bridge: DesktopApp,
}

#[tauri::command]
pub async fn get_snapshot(state: State<'_, TauriState>) -> Result<StudioSnapshot, String> {
    Ok(state.bridge.snapshot().await)
}

#[tauri::command]
pub async fn get_health(state: State<'_, TauriState>) -> Result<HealthResponse, String> {
    Ok(state.bridge.health().await)
}

#[tauri::command]
pub async fn send_rpc(
    method: String,
    params: Option<Value>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let request_id = RequestId::new(state.bridge.next_request_id());
    let request = JsonRpcRequest::new(request_id, method, params);
    state
        .bridge
        .forward_request(request)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_config(state: State<'_, TauriState>) -> DesktopConfig {
    state.bridge.config().clone()
}

#[tauri::command]
pub async fn pick_folder() -> Result<Option<String>, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Open Project Folder")
        .pick_folder()
        .await;
    Ok(picked.map(|handle| handle.path().to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(format!(
            "refusing to open non-HTTP(S) URL `{trimmed}`; expected http:// or https://"
        ));
    }

    #[cfg(target_os = "windows")]
    let status = tokio::process::Command::new("cmd")
        .args(["/C", "start", "", trimmed])
        .status()
        .await
        .map_err(|err| format!("failed to launch browser: {err}"))?;

    #[cfg(target_os = "macos")]
    let status = tokio::process::Command::new("open")
        .arg(trimmed)
        .status()
        .await
        .map_err(|err| format!("failed to launch browser: {err}"))?;

    #[cfg(all(unix, not(target_os = "macos")))]
    let status = tokio::process::Command::new("xdg-open")
        .arg(trimmed)
        .status()
        .await
        .map_err(|err| format!("failed to launch browser: {err}"))?;

    if !status.success() {
        return Err(format!("browser launcher exited with status {status}"));
    }

    Ok(())
}

pub fn spawn_event_forwarder<F>(bridge: DesktopApp, emit_snapshot: F) -> JoinHandle<()>
where
    F: Fn(StudioSnapshot) + Send + 'static,
{
    let mut rx = bridge.subscribe();
    tokio::spawn(async move {
        while let Ok(_) | Err(RecvError::Lagged(_)) = rx.recv().await {
            let snapshot = bridge.snapshot().await;
            emit_snapshot(snapshot);
        }
    })
}

pub fn spawn_tauri_event_bridge(bridge: DesktopApp, app_handle: AppHandle) -> JoinHandle<()> {
    spawn_event_forwarder(bridge, move |snapshot| {
        let _ = app_handle.emit(HARNESS_EVENT_CHANNEL, &snapshot);
    })
}
