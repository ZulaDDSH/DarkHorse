use agent_protocol::methods::names;
use agent_protocol::{
    CommitmentAction, CommitmentStatus, JsonRpcRequest, JsonRpcResponse, MemoryAskParams,
    MemoryCommitmentsListParams, MemoryCommitmentsUpdateParams, MemoryDeleteParams,
    MemoryGraphParams, MemoryKind, MemoryListParams, MemoryOrganizeParams, MemoryPinParams,
    MemorySaveParams, MemoryScope, MemorySearchParams, MemoryVoiceIngestParams,
    PluginInstallParams, PluginInstallResult, PluginKind, PluginListAvailableParams,
    PluginListAvailableResult, PluginListInstalledParams, PluginListInstalledResult,
    PluginRegistrySyncParams, PluginRegistrySyncResult, PluginSetEnabledParams,
    PluginSetEnabledResult, PluginUninstallParams, PluginUninstallResult, ProjectId, RequestId,
    ThreadForkParams, ThreadId, ThreadRewindParams, ThreadSetModelParams,
};
use serde_json::Value;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::bridge::DesktopApp;
use crate::browser::{self, BrowserTab, BrowserTabList, BrowserTabManager, BrowserViewportBounds};
use crate::git::{
    WorkspaceDiffFile, accept_workspace_file, list_workspace_diffs, resolve_workspace_root,
    revert_workspace_file,
};
use crate::state::{DesktopConfig, HealthResponse, StudioSnapshot};

pub const HARNESS_EVENT_CHANNEL: &str = "harness-event";

#[derive(Debug, Clone)]
pub struct TauriState {
    pub bridge: DesktopApp,
    pub browser: BrowserTabManager,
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
pub async fn plugin_registry_sync(
    registry_url: Option<String>,
    state: State<'_, TauriState>,
) -> Result<PluginRegistrySyncResult, String> {
    state
        .bridge
        .forward_typed(
            names::PLUGIN_REGISTRY_SYNC,
            &PluginRegistrySyncParams { registry_url },
        )
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn plugin_list_available(
    kind: Option<PluginKind>,
    query: Option<String>,
    state: State<'_, TauriState>,
) -> Result<PluginListAvailableResult, String> {
    state
        .bridge
        .forward_typed(
            names::PLUGIN_LIST_AVAILABLE,
            &PluginListAvailableParams { kind, query },
        )
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn plugin_list_installed(
    include_disabled: Option<bool>,
    state: State<'_, TauriState>,
) -> Result<PluginListInstalledResult, String> {
    state
        .bridge
        .forward_typed(
            names::PLUGIN_LIST_INSTALLED,
            &PluginListInstalledParams {
                include_disabled: include_disabled.unwrap_or(true),
            },
        )
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn plugin_install(
    plugin_id: String,
    state: State<'_, TauriState>,
) -> Result<PluginInstallResult, String> {
    state
        .bridge
        .forward_typed(names::PLUGIN_INSTALL, &PluginInstallParams { plugin_id })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn plugin_uninstall(
    plugin_id: String,
    state: State<'_, TauriState>,
) -> Result<PluginUninstallResult, String> {
    state
        .bridge
        .forward_typed(
            names::PLUGIN_UNINSTALL,
            &PluginUninstallParams { plugin_id },
        )
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn plugin_set_enabled(
    plugin_id: String,
    enabled: bool,
    state: State<'_, TauriState>,
) -> Result<PluginSetEnabledResult, String> {
    state
        .bridge
        .forward_typed(
            names::PLUGIN_SET_ENABLED,
            &PluginSetEnabledParams { plugin_id, enabled },
        )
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

#[tauri::command]
pub async fn browser_open_tab(
    url: String,
    title: Option<String>,
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<BrowserTab, String> {
    let tab = state
        .browser
        .open_tab(&url, title.as_deref())
        .await
        .map_err(|err| err.to_string())?;
    if let Err(err) = browser::open_webview(&app, &tab) {
        warn!(tab_id = %tab.id, error = %err, "unable to attach native child webview for browser tab");
    }
    Ok(tab)
}

#[tauri::command]
pub async fn browser_close_tab(
    id: String,
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<(), String> {
    state
        .browser
        .close_tab(&id)
        .await
        .map_err(|err| err.to_string())?;
    browser::close_webview(&app, &id);
    Ok(())
}

#[tauri::command]
pub async fn browser_focus_tab(
    id: String,
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<BrowserTab, String> {
    let tab = state
        .browser
        .focus_tab(&id)
        .await
        .map_err(|err| err.to_string())?;
    if let Err(err) = browser::ensure_webview(&app, &tab) {
        warn!(tab_id = %tab.id, error = %err, "unable to attach native child webview on focus");
    }
    browser::focus_webview(&app, &tab.id);
    Ok(tab)
}

#[tauri::command]
pub async fn browser_reload_tab(
    id: String,
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<BrowserTab, String> {
    let tab = state
        .browser
        .get_tab(&id)
        .await
        .map_err(|err| err.to_string())?;
    browser::ensure_webview(&app, &tab).map_err(|err| err.to_string())?;
    browser::reload_webview(&app, &tab.id).map_err(|err| err.to_string())?;
    Ok(tab)
}

#[tauri::command]
pub async fn browser_dock_active_tab(
    bounds: BrowserViewportBounds,
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<BrowserTab, String> {
    let list = state.browser.list_tab_state().await;
    let active_id = list
        .active_tab_id
        .filter(|id| list.tabs.iter().any(|t| &t.id == id))
        .or_else(|| list.tabs.first().map(|t| t.id.clone()))
        .ok_or_else(|| "no browser tab to dock".to_owned())?;
    let tab = state
        .browser
        .get_tab(&active_id)
        .await
        .map_err(|err| err.to_string())?;
    for other in &list.tabs {
        if other.id != tab.id {
            browser::hide_webview(&app, &other.id);
        }
    }
    browser::ensure_webview_at(&app, &tab, Some(bounds)).map_err(|err| err.to_string())?;
    browser::dock_webview(&app, &tab.id, bounds).map_err(|err| err.to_string())?;
    Ok(tab)
}

#[tauri::command]
pub async fn browser_navigate_tab(
    id: String,
    url: String,
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<BrowserTab, String> {
    let tab = state
        .browser
        .navigate_tab(&id, &url)
        .await
        .map_err(|err| err.to_string())?;
    browser::ensure_webview(&app, &tab).map_err(|err| err.to_string())?;
    browser::navigate_webview(&app, &tab).map_err(|err| err.to_string())?;
    Ok(tab)
}

#[tauri::command]
pub async fn browser_set_muted(
    id: String,
    muted: bool,
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<BrowserTab, String> {
    let existing = state
        .browser
        .get_tab(&id)
        .await
        .map_err(|err| err.to_string())?;
    browser::ensure_webview(&app, &existing).map_err(|err| err.to_string())?;
    browser::apply_webview_mute(&app, &existing.id, muted).map_err(|err| err.to_string())?;
    state
        .browser
        .set_muted(&id, muted)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn browser_list_tabs(state: State<'_, TauriState>) -> Result<BrowserTabList, String> {
    Ok(state.browser.list_tab_state().await)
}

async fn forward_typed_rpc<P: serde::Serialize>(
    state: &State<'_, TauriState>,
    method: &'static str,
    params: &P,
) -> Result<JsonRpcResponse, String> {
    let request = JsonRpcRequest::typed(
        RequestId::new(state.bridge.next_request_id()),
        method,
        params,
    )
    .map_err(|err| err.to_string())?;
    state
        .bridge
        .forward_request(request)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn thread_fork(
    thread_id: ThreadId,
    fork_from_frame_id: Option<String>,
    title: Option<String>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ThreadForkParams {
        thread_id,
        fork_from_frame_id,
        title,
    };
    forward_typed_rpc(&state, names::THREAD_FORK, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn thread_set_model(
    thread_id: ThreadId,
    model: String,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ThreadSetModelParams { thread_id, model };
    forward_typed_rpc(&state, names::THREAD_SET_MODEL, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn thread_rewind(
    thread_id: ThreadId,
    frame_id: u64,
    force: Option<bool>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ThreadRewindParams {
        thread_id,
        frame_id,
        force: force.unwrap_or(false),
    };
    forward_typed_rpc(&state, names::THREAD_REWIND, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_workspace_diffs(
    workspace: Option<String>,
    state: State<'_, TauriState>,
) -> Result<Vec<WorkspaceDiffFile>, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    list_workspace_diffs(&root).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_accept_file(
    workspace: Option<String>,
    path: String,
    state: State<'_, TauriState>,
) -> Result<String, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    accept_workspace_file(&root, &path).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_revert_file(
    workspace: Option<String>,
    path: String,
    untracked: bool,
    state: State<'_, TauriState>,
) -> Result<String, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    revert_workspace_file(&root, &path, untracked).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_list(
    scope: Option<MemoryScope>,
    project_id: Option<ProjectId>,
    tag: Option<String>,
    pinned_only: Option<bool>,
    limit: Option<usize>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryListParams {
        scope,
        project_id,
        tag,
        pinned_only: pinned_only.unwrap_or(false),
        limit,
    };
    forward_typed_rpc(&state, names::MEMORY_LIST, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_search(
    query: String,
    scope: Option<MemoryScope>,
    project_id: Option<ProjectId>,
    limit: Option<usize>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemorySearchParams {
        query,
        scope,
        project_id,
        limit,
    };
    forward_typed_rpc(&state, names::MEMORY_SEARCH, &params).await
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)]
pub async fn memory_save(
    id: Option<String>,
    scope: MemoryScope,
    project_id: Option<ProjectId>,
    title: String,
    content: String,
    tags: Option<Vec<String>>,
    pinned: Option<bool>,
    kind: Option<MemoryKind>,
    topic: Option<String>,
    links: Option<Vec<String>>,
    supersedes: Option<String>,
    source_thread_id: Option<ThreadId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemorySaveParams {
        id,
        scope,
        project_id,
        title,
        content,
        tags: tags.unwrap_or_default(),
        pinned: pinned.unwrap_or(false),
        kind: kind.unwrap_or_default(),
        topic,
        links: links.unwrap_or_default(),
        supersedes,
        source_thread_id,
    };
    forward_typed_rpc(&state, names::MEMORY_SAVE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_delete(
    id: String,
    scope: Option<MemoryScope>,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryDeleteParams {
        id,
        scope,
        project_id,
    };
    forward_typed_rpc(&state, names::MEMORY_DELETE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_pin(
    id: String,
    pinned: bool,
    scope: Option<MemoryScope>,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryPinParams {
        id,
        pinned,
        scope,
        project_id,
    };
    forward_typed_rpc(&state, names::MEMORY_PIN, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_graph(
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryGraphParams { project_id };
    forward_typed_rpc(&state, names::MEMORY_GRAPH, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_ask(
    question: String,
    project_id: Option<ProjectId>,
    limit: Option<usize>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryAskParams {
        question,
        project_id,
        limit,
    };
    forward_typed_rpc(&state, names::MEMORY_ASK, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_organize(
    apply: Option<bool>,
    use_llm: Option<bool>,
    undo_snapshot_id: Option<String>,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryOrganizeParams {
        apply: apply.unwrap_or(false),
        use_llm: use_llm.unwrap_or(false),
        undo_snapshot_id,
        project_id,
    };
    forward_typed_rpc(&state, names::MEMORY_ORGANIZE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_commitments_list(
    project_id: Option<ProjectId>,
    status: Option<CommitmentStatus>,
    include_snoozed: Option<bool>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryCommitmentsListParams {
        project_id,
        status,
        include_snoozed: include_snoozed.unwrap_or(false),
    };
    forward_typed_rpc(&state, names::MEMORY_COMMITMENTS_LIST, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_commitments_update(
    id: String,
    action: CommitmentAction,
    snooze_days: Option<u32>,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryCommitmentsUpdateParams {
        id,
        action,
        snooze_days,
        project_id,
    };
    forward_typed_rpc(&state, names::MEMORY_COMMITMENTS_UPDATE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn memory_voice_ingest(
    audio_path: Option<String>,
    audio_base64: Option<String>,
    mime_type: Option<String>,
    project_id: Option<ProjectId>,
    title: Option<String>,
    source_thread_id: Option<ThreadId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = MemoryVoiceIngestParams {
        audio_path,
        audio_base64,
        mime_type,
        project_id,
        title,
        source_thread_id,
    };
    forward_typed_rpc(&state, names::MEMORY_VOICE_INGEST, &params).await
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
