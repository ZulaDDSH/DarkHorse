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
