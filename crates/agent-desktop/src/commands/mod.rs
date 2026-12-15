use agent_protocol::methods::names;
use agent_protocol::{
    BoardCardApproveMergeParams, BoardCardCreateParams, BoardCardMoveParams, BoardCardRejectParams,
    BoardColumn, BoardListParams, BudgetAcknowledgeParams, BudgetResetParams, BudgetSetLimitParams,
    BudgetStatusParams, CardId, CommitmentAction, CommitmentStatus, ExecutionBackendConfig,
    JsonRpcRequest, JsonRpcResponse, MemoryAskParams, MemoryCommitmentsListParams,
    MemoryCommitmentsUpdateParams, MemoryDeleteParams, MemoryGraphParams, MemoryKind,
    MemoryListParams, MemoryOrganizeParams, MemoryPinParams, MemorySaveParams, MemoryScope,
    MemorySearchParams, MemoryVoiceIngestParams, PluginInstallParams, PluginInstallResult,
    PluginKind, PluginListAvailableParams, PluginListAvailableResult, PluginListInstalledParams,
    PluginListInstalledResult, PluginRegistrySyncParams, PluginRegistrySyncResult,
    PluginSetEnabledParams, PluginSetEnabledResult, PluginUninstallParams, PluginUninstallResult,
    ProjectId, ProviderBudgetLimit, RequestId, ScheduleAddParams, ScheduleListParams,
    ScheduleRemoveParams, ScheduleRunNowParams, ScheduleSetEnabledParams, ScheduleTarget,
    SkillDraftFromThreadParams, SkillListParams, SkillReadParams, SkillSaveParams, SkillScope,
    SkillSetEnabledParams, ThreadForkParams, ThreadId, ThreadRewindParams, ThreadSetModelParams,
};
use serde_json::Value;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::antigravity::{AntigravitySessionSummary, AntigravityWatcher};
use crate::bridge::DesktopApp;
use crate::browser::{self, BrowserTab, BrowserTabList, BrowserTabManager, BrowserViewportBounds};
use crate::computer_use::{
    self, ComputerInputAction, ComputerScreenshotResult, ComputerUseSettings, ComputerUseStatus,
    OsWindowInfo,
};
use crate::git::{
    WorkspaceDiffFile, WorktreeCleanupResult, WorktreeInfo, accept_workspace_file,
    cleanup_merged_worktrees, list_git_worktrees, list_workspace_diffs, prune_git_worktrees,
    remove_git_worktree, resolve_workspace_root, revert_workspace_file,
};
use crate::instructions::{
    AgentInstructionFile, delete_instruction_file_at, list_instruction_files_at, resolve_home_dir,
    save_instruction_file_at,
};
use crate::logs::{AppLogEntry, AppLogStore};
use crate::mobile_relay::{MobileRelayManager, MobileRelayStatus, PairingTicket};
use crate::sparky_persona::{
    SparkyPersonaFile, build_persona_prompt_context_at, default_sparky_persona_dir,
    list_persona_files_at, reset_persona_file_at, save_persona_file_at,
};
use crate::state::{DesktopConfig, HealthResponse, StudioSnapshot};
use crate::terminal::{TerminalManager, TerminalSpawnResult};
use crate::updater::{UpdateCheckResult, UpdatePreferences, UpdateStateSnapshot, UpdaterManager};
use crate::voice::gemini_live::{SparkyLiveProjectRef, SparkyLiveStatePayload};
use crate::voice::{
    SparkyCleanedSpeech, SparkySynthesizedAudio, SparkyTranscribedSpeech, SparkyVoiceManager,
    SparkyVoicePreferences, SparkyVoiceStatus,
};

pub const HARNESS_EVENT_CHANNEL: &str = "harness-event";
pub const BOARD_UPDATED_CHANNEL: &str = "board-updated";

#[derive(Debug, Clone)]
pub struct TauriState {
    pub bridge: DesktopApp,
    pub browser: BrowserTabManager,
    pub logs: AppLogStore,
    pub terminal: TerminalManager,
    pub updater: UpdaterManager,
    pub voice: SparkyVoiceManager,
    pub antigravity: AntigravityWatcher,
    pub mobile_relay: MobileRelayManager,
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
pub async fn terminal_spawn(
    app: AppHandle,
    session_id: String,
    cwd: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
    command: Option<String>,
    state: State<'_, TauriState>,
) -> Result<TerminalSpawnResult, String> {
    let terminal = state.terminal.clone();
    tokio::task::spawn_blocking(move || {
        terminal.spawn(
            &app,
            &session_id,
            cwd.as_deref(),
            cols.unwrap_or(120),
            rows.unwrap_or(32),
            command.as_deref(),
        )
    })
    .await
    .map_err(|err| format!("terminal spawn task failed: {err}"))?
}

#[tauri::command]
pub async fn terminal_write(
    session_id: String,
    data: String,
    state: State<'_, TauriState>,
) -> Result<(), String> {
    let terminal = state.terminal.clone();
    tokio::task::spawn_blocking(move || terminal.write(&session_id, &data))
        .await
        .map_err(|err| format!("terminal write task failed: {err}"))?
}

#[tauri::command]
pub async fn terminal_resize(
    session_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, TauriState>,
) -> Result<(), String> {
    state.terminal.resize(&session_id, cols, rows)
}

#[tauri::command]
pub async fn terminal_kill(session_id: String, state: State<'_, TauriState>) -> Result<(), String> {
    let terminal = state.terminal.clone();
    tokio::task::spawn_blocking(move || terminal.kill(&session_id))
        .await
        .map_err(|err| format!("terminal kill task failed: {err}"))?
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn thread_session_path(thread_id: String, state: State<'_, TauriState>) -> String {
    state
        .bridge
        .thread_session_path(&ThreadId::new(thread_id))
        .to_string_lossy()
        .into_owned()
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
    let trimmed = url.trim().to_owned();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(format!(
            "refusing to open non-HTTP(S) URL `{trimmed}`; expected http:// or https://"
        ));
    }

    let redacted = tauri::Url::parse(&trimmed).map_or_else(
        |_| "<redacted>".to_owned(),
        |parsed| {
            let host = parsed.host_str().unwrap_or("");
            format!("{}://{}{}", parsed.scheme(), host, parsed.path())
        },
    );
    tracing::info!(url = %redacted, "opening external URL in default browser");
    tokio::task::spawn_blocking(move || open::that_detached(&trimmed))
        .await
        .map_err(|err| format!("failed to join browser launcher task: {err}"))?
        .map_err(|err| format!("failed to launch default browser: {err}"))?;

    Ok(())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_app_logs(state: State<'_, TauriState>) -> Vec<AppLogEntry> {
    state.logs.list()
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn clear_app_logs(state: State<'_, TauriState>) -> Result<(), String> {
    state.logs.clear();
    Ok(())
}

#[tauri::command]
pub async fn upload_logs_github_issue(title: String, body: String) -> Result<String, String> {
    let clean_title = title.trim();
    let final_title = if clean_title.is_empty() {
        "DarkHorse Studio diagnostic logs"
    } else {
        clean_title
    };
    let mut gh_cmd = tokio::process::Command::new("gh");
    #[cfg(windows)]
    gh_cmd.creation_flags(0x0800_0000);
    let mut child = gh_cmd
        .args([
            "issue",
            "create",
            "--repo",
            "ZulaDDSH/DarkHorse",
            "--title",
            final_title,
            "--body-file",
            "-",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| format!("GitHub CLI (`gh`) is unavailable: {err}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(body.as_bytes()).await;
    }

    let output = child
        .wait_with_output()
        .await
        .map_err(|err| format!("failed waiting for `gh issue create`: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("`gh issue create` failed with status {}", output.status)
        } else {
            stderr
        });
    }

    let url = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = open_external_url(url.clone()).await;
    }
    Ok(url)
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
    browser::hide_all_webviews(&app);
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
    browser::hide_all_webviews(&app);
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
pub async fn browser_hide_all_tabs(app: AppHandle) -> Result<(), String> {
    browser::hide_all_webviews(&app);
    Ok(())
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
pub async fn git_worktree_list(
    workspace: Option<String>,
    state: State<'_, TauriState>,
) -> Result<Vec<WorktreeInfo>, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    list_git_worktrees(&root).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_worktree_remove(
    workspace: Option<String>,
    path: String,
    force: bool,
    delete_branch: bool,
    state: State<'_, TauriState>,
) -> Result<String, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    remove_git_worktree(&root, &path, force, delete_branch).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_worktree_prune(
    workspace: Option<String>,
    state: State<'_, TauriState>,
) -> Result<String, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    prune_git_worktrees(&root).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_worktree_cleanup_merged(
    workspace: Option<String>,
    delete_branches: bool,
    state: State<'_, TauriState>,
) -> Result<WorktreeCleanupResult, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    cleanup_merged_worktrees(&root, delete_branches).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn agent_instructions_list(
    workspace: Option<String>,
    state: State<'_, TauriState>,
) -> Result<Vec<AgentInstructionFile>, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref()).ok();
    let home = resolve_home_dir();
    tokio::task::spawn_blocking(move || list_instruction_files_at(root.as_deref(), home.as_deref()))
        .await
        .map_err(|err| format!("failed to scan instruction files: {err}"))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn agent_instructions_save(
    workspace: Option<String>,
    id: String,
    content: String,
    state: State<'_, TauriState>,
) -> Result<AgentInstructionFile, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref()).ok();
    let home = resolve_home_dir();
    tokio::task::spawn_blocking(move || {
        save_instruction_file_at(root.as_deref(), home.as_deref(), &id, &content)
    })
    .await
    .map_err(|err| format!("failed to save instruction file: {err}"))?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn agent_instructions_delete(
    workspace: Option<String>,
    id: String,
    state: State<'_, TauriState>,
) -> Result<String, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref()).ok();
    let home = resolve_home_dir();
    tokio::task::spawn_blocking(move || {
        delete_instruction_file_at(root.as_deref(), home.as_deref(), &id)
    })
    .await
    .map_err(|err| format!("failed to delete instruction file: {err}"))?
}

#[tauri::command(rename_all = "snake_case")]
pub fn computer_use_status() -> ComputerUseStatus {
    let base = computer_use::default_base_dir();
    computer_use::get_status_at(&base)
}

#[tauri::command(rename_all = "snake_case")]
pub fn computer_use_set_settings(
    settings: ComputerUseSettings,
) -> Result<ComputerUseSettings, String> {
    let base = computer_use::default_base_dir();
    computer_use::save_settings_at(&base, settings)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn computer_use_list_windows() -> Result<Vec<OsWindowInfo>, String> {
    let base = computer_use::default_base_dir();
    computer_use::list_visible_windows(&base).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn computer_use_focus_window(pid: u32) -> Result<String, String> {
    let base = computer_use::default_base_dir();
    computer_use::focus_window(&base, pid).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn computer_use_screenshot() -> Result<ComputerScreenshotResult, String> {
    let base = computer_use::default_base_dir();
    computer_use::capture_screen(&base).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn computer_use_input(
    action: ComputerInputAction,
    confirmed: Option<bool>,
) -> Result<String, String> {
    let base = computer_use::default_base_dir();
    computer_use::execute_input(&base, action, confirmed.unwrap_or(false)).await
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RepoAgentsInspection {
    pub has_skills: bool,
    pub has_mcp: bool,
    pub skill_count: usize,
}

const MAX_REPO_SKILL_SCAN_ENTRIES: usize = 512;

pub fn inspect_repo_agents_dir_at(root: &std::path::Path) -> RepoAgentsInspection {
    let agents_dir = root.join(".agents");
    if !agents_dir.is_dir() {
        return RepoAgentsInspection {
            has_skills: false,
            has_mcp: false,
            skill_count: 0,
        };
    }

    let skills_dir = agents_dir.join("skills");
    let has_skills = skills_dir.is_dir();
    let mut skill_count = 0usize;

    if has_skills && let Ok(entries) = std::fs::read_dir(&skills_dir) {
        for entry in entries.take(MAX_REPO_SKILL_SCAN_ENTRIES).flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with('.') {
                continue;
            }
            if let Ok(file_type) = entry.file_type()
                && (file_type.is_dir()
                    || (file_type.is_file()
                        && std::path::Path::new(name_str.as_ref())
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))))
            {
                skill_count = skill_count.saturating_add(1);
            }
        }
    }

    let has_mcp = agents_dir.join("mcp.json").is_file();

    RepoAgentsInspection {
        has_skills,
        has_mcp,
        skill_count,
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn inspect_repo_agents_dir(
    workspace: Option<String>,
    state: State<'_, TauriState>,
) -> Result<RepoAgentsInspection, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let Ok(root) = resolve_workspace_root(workspace.as_deref(), fallback.as_deref()) else {
        return Ok(RepoAgentsInspection {
            has_skills: false,
            has_mcp: false,
            skill_count: 0,
        });
    };
    tokio::task::spawn_blocking(move || inspect_repo_agents_dir_at(&root))
        .await
        .map_err(|err| format!("repo .agents inspection failed: {err}"))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn workspace_list_files(
    workspace: Option<String>,
    query: Option<String>,
    state: State<'_, TauriState>,
) -> Result<Vec<String>, String> {
    let fallback = state.bridge.snapshot().await.workspace;
    let root = resolve_workspace_root(workspace.as_deref(), fallback.as_deref())?;
    tokio::task::spawn_blocking(move || crate::git::list_workspace_files(&root, query.as_deref()))
        .await
        .map_err(|err| format!("workspace file listing failed: {err}"))?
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

#[tauri::command]
pub async fn discover_external_chats() -> Result<Vec<crate::importer::ExternalChatSummary>, String>
{
    tokio::task::spawn_blocking(crate::importer::discover_external_chats)
        .await
        .map_err(|err| format!("chat discovery failed: {err}"))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn read_external_chat(
    source: String,
    id_or_path: String,
) -> Result<Vec<crate::importer::ExternalChatMessage>, String> {
    tokio::task::spawn_blocking(move || {
        crate::importer::read_external_chat_messages(&source, &id_or_path)
    })
    .await
    .map_err(|err| format!("chat read failed: {err}"))?
}

#[tauri::command]
pub async fn hooks_list() -> Result<Vec<crate::hooks::HookConfig>, String> {
    tokio::task::spawn_blocking(crate::hooks::list_hooks)
        .await
        .map_err(|err| format!("hooks list failed: {err}"))?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hooks_discover(
    workspace: Option<String>,
) -> Result<Vec<crate::hooks::HookConfig>, String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = workspace
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        crate::hooks::discover_machine_hooks(ws_path.as_deref())
    })
    .await
    .map_err(|err| format!("hooks discovery failed: {err}"))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hooks_save(
    hook: crate::hooks::HookConfig,
) -> Result<Vec<crate::hooks::HookConfig>, String> {
    tokio::task::spawn_blocking(move || {
        let path = crate::hooks::default_hooks_store_path();
        crate::hooks::upsert_hook_at(&path, hook)
    })
    .await
    .map_err(|err| format!("hooks save failed: {err}"))?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hooks_import(
    hooks: Vec<crate::hooks::HookConfig>,
) -> Result<Vec<crate::hooks::HookConfig>, String> {
    tokio::task::spawn_blocking(move || {
        let path = crate::hooks::default_hooks_store_path();
        crate::hooks::import_hooks_at(&path, hooks)
    })
    .await
    .map_err(|err| format!("hooks import failed: {err}"))?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hooks_toggle(
    id: String,
    enabled: bool,
) -> Result<Vec<crate::hooks::HookConfig>, String> {
    tokio::task::spawn_blocking(move || {
        let path = crate::hooks::default_hooks_store_path();
        crate::hooks::toggle_hook_at(&path, &id, enabled)
    })
    .await
    .map_err(|err| format!("hooks toggle failed: {err}"))?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hooks_delete(id: String) -> Result<Vec<crate::hooks::HookConfig>, String> {
    tokio::task::spawn_blocking(move || {
        let path = crate::hooks::default_hooks_store_path();
        crate::hooks::delete_hook_at(&path, &id)
    })
    .await
    .map_err(|err| format!("hooks delete failed: {err}"))?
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

#[tauri::command]
pub fn set_git_commit_user_only(user_only: bool) {
    crate::bridge::provider::set_git_commit_user_only(user_only);
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProfileStatusSummary {
    pub active: String,
    pub profiles: Vec<String>,
    pub execution_backend: ExecutionBackendConfig,
}

#[tauri::command]
pub fn profile_status() -> Result<ProfileStatusSummary, String> {
    let mgr = agent_core::ProfileManager::default_home();
    let active = mgr.active_profile_name();
    let profiles = mgr.list_profiles().map_err(|err| err.to_string())?;
    let paths = mgr
        .resolve_profile(Some(&active))
        .map_err(|err| err.to_string())?;
    let cfg = paths.load_config().unwrap_or_default();
    Ok(ProfileStatusSummary {
        active,
        profiles,
        execution_backend: cfg.execution_backend,
    })
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub async fn profile_use(
    name: String,
    state: State<'_, TauriState>,
) -> Result<ProfileStatusSummary, String> {
    state
        .bridge
        .ensure_idle_for_profile_switch()
        .await
        .map_err(|err| err.to_string())?;
    let mgr = agent_core::ProfileManager::default_home();
    let previous = mgr.active_profile_name();
    let _ = mgr.use_profile(&name).map_err(|err| err.to_string())?;
    if let Err(err) = state.bridge.rebind_embedded_profile().await {
        let _ = mgr.use_profile(&previous);
        return Err(err.to_string());
    }
    profile_status()
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub async fn profile_set_execution_backend(
    backend: ExecutionBackendConfig,
    state: State<'_, TauriState>,
) -> Result<ProfileStatusSummary, String> {
    state
        .bridge
        .apply_execution_backend(&backend)
        .map_err(|err| err.to_string())?;
    let mgr = agent_core::ProfileManager::default_home();
    let paths = mgr.resolve_profile(None).map_err(|err| err.to_string())?;
    let mut cfg = paths.load_config().map_err(|err| err.to_string())?;
    cfg.execution_backend = backend;
    paths.save_config(&cfg).map_err(|err| err.to_string())?;
    profile_status()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn schedule_list(
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ScheduleListParams { project_id };
    forward_typed_rpc(&state, names::SCHEDULE_LIST, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn schedule_add(
    name: String,
    cron: String,
    prompt: String,
    project_id: Option<ProjectId>,
    target: Option<ScheduleTarget>,
    enabled: Option<bool>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ScheduleAddParams {
        name,
        project_id,
        cron,
        prompt,
        target: target.unwrap_or_default(),
        enabled: enabled.unwrap_or(true),
    };
    forward_typed_rpc(&state, names::SCHEDULE_ADD, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn schedule_remove(
    id: String,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ScheduleRemoveParams { id };
    forward_typed_rpc(&state, names::SCHEDULE_REMOVE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn schedule_set_enabled(
    id: String,
    enabled: bool,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ScheduleSetEnabledParams { id, enabled };
    forward_typed_rpc(&state, names::SCHEDULE_SET_ENABLED, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn schedule_run_now(
    id: String,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = ScheduleRunNowParams { id };
    forward_typed_rpc(&state, names::SCHEDULE_RUN_NOW, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn skill_list(
    include_disabled: Option<bool>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = SkillListParams {
        include_disabled: include_disabled.unwrap_or(true),
    };
    forward_typed_rpc(&state, names::SKILL_LIST, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn skill_read(
    name: String,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = SkillReadParams { name };
    forward_typed_rpc(&state, names::SKILL_READ, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn skill_draft_from_thread(
    thread_id: ThreadId,
    name: Option<String>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = SkillDraftFromThreadParams { thread_id, name };
    forward_typed_rpc(&state, names::SKILL_DRAFT_FROM_THREAD, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn skill_save(
    name: String,
    scope: SkillScope,
    markdown: String,
    thread_id: Option<ThreadId>,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = SkillSaveParams {
        name,
        scope,
        markdown,
        thread_id,
        project_id,
    };
    forward_typed_rpc(&state, names::SKILL_SAVE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn skill_set_enabled(
    name: String,
    enabled: bool,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = SkillSetEnabledParams { name, enabled };
    forward_typed_rpc(&state, names::SKILL_SET_ENABLED, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn board_list(
    project_id: Option<ProjectId>,
    column: Option<BoardColumn>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BoardListParams { project_id, column };
    forward_typed_rpc(&state, names::BOARD_LIST, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn board_card_create(
    title: String,
    description: Option<String>,
    project_id: Option<ProjectId>,
    parent_card_id: Option<CardId>,
    column: Option<BoardColumn>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BoardCardCreateParams {
        project_id,
        parent_card_id,
        title,
        description: description.unwrap_or_default(),
        column,
    };
    forward_typed_rpc(&state, names::BOARD_CARD_CREATE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn board_card_move(
    card_id: CardId,
    column: BoardColumn,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BoardCardMoveParams {
        project_id,
        card_id,
        column,
    };
    forward_typed_rpc(&state, names::BOARD_CARD_MOVE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn board_card_approve_merge(
    card_id: CardId,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BoardCardApproveMergeParams {
        project_id,
        card_id,
    };
    forward_typed_rpc(&state, names::BOARD_CARD_APPROVE_MERGE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn board_card_reject(
    card_id: CardId,
    reason: Option<String>,
    target_column: Option<BoardColumn>,
    project_id: Option<ProjectId>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BoardCardRejectParams {
        project_id,
        card_id,
        reason,
        target_column,
    };
    forward_typed_rpc(&state, names::BOARD_CARD_REJECT, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn budget_status(
    provider: Option<String>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BudgetStatusParams { provider };
    forward_typed_rpc(&state, names::BUDGET_STATUS, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn budget_set_limit(
    limit: ProviderBudgetLimit,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BudgetSetLimitParams { limit };
    forward_typed_rpc(&state, names::BUDGET_SET_LIMIT, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn budget_acknowledge(
    provider: String,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BudgetAcknowledgeParams { provider };
    forward_typed_rpc(&state, names::BUDGET_ACKNOWLEDGE, &params).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn budget_reset(
    provider: Option<String>,
    state: State<'_, TauriState>,
) -> Result<JsonRpcResponse, String> {
    let params = BudgetResetParams { provider };
    forward_typed_rpc(&state, names::BUDGET_RESET, &params).await
}

#[tauri::command]
pub fn get_notification_prefs() -> crate::notifications::NotificationPreferences {
    crate::notifications::load_notification_prefs()
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_notification_prefs(
    prefs: crate::notifications::NotificationPreferences,
) -> Result<crate::notifications::NotificationPreferences, String> {
    crate::notifications::save_notification_prefs(&prefs)
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn send_native_notification(title: String, body: String, app: AppHandle) -> Result<(), String> {
    crate::notifications::send_native_notification_via_handle(&app, &title, &body)
}

pub const HARNESS_PATCH_CHANNEL: &str = "harness-patch";
const SNAPSHOT_COALESCE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(45);

pub fn spawn_event_forwarder<F>(bridge: DesktopApp, emit_snapshot: F) -> JoinHandle<()>
where
    F: Fn(StudioSnapshot) + Send + 'static,
{
    let mut rx = bridge.subscribe();
    tokio::spawn(async move {
        let mut dirty = false;
        let mut ticker = tokio::time::interval(SNAPSHOT_COALESCE_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                msg = rx.recv() => {
                    match msg {
                        Ok(_) | Err(RecvError::Lagged(_)) => {
                            dirty = true;
                        }
                        Err(RecvError::Closed) => break,
                    }
                }
                _ = ticker.tick(), if dirty => {
                    dirty = false;
                    let snapshot = bridge.snapshot().await;
                    emit_snapshot(snapshot);
                }
            }
        }
    })
}

pub fn spawn_tauri_event_bridge(bridge: DesktopApp, app_handle: AppHandle) -> JoinHandle<()> {
    let mut patch_rx = bridge.subscribe_patches();
    let patch_handle = app_handle.clone();
    tokio::spawn(async move {
        loop {
            match patch_rx.recv().await {
                Ok(patch) => {
                    let _ = patch_handle.emit(HARNESS_PATCH_CHANNEL, &patch);
                }
                Err(RecvError::Lagged(skipped)) => {
                    warn!(skipped, "harness patch receiver lagged; continuing");
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
    let mut notif_rx = bridge.subscribe_harness_events();
    let notif_handle = app_handle.clone();
    tokio::spawn(async move {
        loop {
            match notif_rx.recv().await {
                Ok(event) => {
                    if let agent_protocol::HarnessEvent::BoardUpdated {
                        project_id, card, ..
                    } = &event
                    {
                        let _ = notif_handle.emit(
                            BOARD_UPDATED_CHANNEL,
                            &serde_json::json!({
                                "project_id": project_id,
                                "card": card,
                            }),
                        );
                    }
                    let prefs = crate::notifications::load_notification_prefs();
                    if let Some((title, body)) =
                        crate::notifications::evaluate_harness_event_notification(&prefs, &event)
                    {
                        if let Err(err) = crate::notifications::send_native_notification_via_handle(
                            &notif_handle,
                            &title,
                            &body,
                        ) {
                            warn!(error = %err, "native notification dispatch failed");
                        }
                    }
                }
                Err(RecvError::Lagged(skipped)) => {
                    warn!(skipped, "harness notification receiver lagged; continuing");
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
    spawn_event_forwarder(bridge, move |snapshot| {
        let _ = app_handle.emit(HARNESS_EVENT_CHANNEL, &snapshot);
    })
}

#[tauri::command]
pub async fn updater_get_state(
    app: AppHandle,
    state: State<'_, TauriState>,
) -> Result<UpdateStateSnapshot, String> {
    let version = app.package_info().version.to_string();
    let active_turns = state.bridge.has_active_turns().await;
    Ok(state.updater.snapshot(version, active_turns).await)
}

#[tauri::command]
pub async fn updater_set_preferences(
    preferences: UpdatePreferences,
    state: State<'_, TauriState>,
) -> Result<UpdatePreferences, String> {
    state.updater.set_preferences(preferences).await
}

#[tauri::command]
pub async fn updater_check(
    app: AppHandle,
    manual: Option<bool>,
    state: State<'_, TauriState>,
) -> Result<UpdateCheckResult, String> {
    state
        .updater
        .check_for_updates(&app, manual.unwrap_or(true))
        .await
}

#[tauri::command]
pub async fn updater_download_and_install(
    app: AppHandle,
    force: Option<bool>,
    automatic: Option<bool>,
    state: State<'_, TauriState>,
) -> Result<(), String> {
    let force_restart = force.unwrap_or(false);
    let is_automatic = automatic.unwrap_or(false);
    let active_turns = state.bridge.has_active_turns().await;
    crate::updater::validate_restart_guard(active_turns, force_restart)?;

    let (update, bytes) = state.updater.download_update(&app, is_automatic).await?;

    let active_after_download = state.bridge.has_active_turns().await;
    crate::updater::validate_restart_guard(active_after_download, force_restart)?;

    state.bridge.stop_auto_queue();
    let terminal = state.terminal.clone();
    let _ = tokio::task::spawn_blocking(move || {
        terminal.kill_all();
    })
    .await;

    state
        .updater
        .install_downloaded_update(&app, &update, &bytes)?;
    app.restart();
}

#[tauri::command]
pub async fn sparky_voice_get_prefs(
    state: State<'_, TauriState>,
) -> Result<SparkyVoicePreferences, String> {
    Ok(state.voice.get_preferences().await)
}

#[tauri::command]
pub async fn sparky_voice_set_prefs(
    preferences: SparkyVoicePreferences,
    state: State<'_, TauriState>,
) -> Result<SparkyVoicePreferences, String> {
    state.voice.set_preferences(preferences).await
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_voice_list_voices(
    state: State<'_, TauriState>,
) -> Result<Vec<agent_core::VoiceDescriptor>, String> {
    Ok(state.voice.list_voices())
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_voice_clean_text(
    text: String,
    state: State<'_, TauriState>,
) -> Result<SparkyCleanedSpeech, String> {
    Ok(state.voice.clean_text(&text))
}

#[tauri::command]
pub async fn sparky_voice_synthesize(
    text: String,
    voice_id: Option<String>,
    rate_percent: Option<i16>,
    state: State<'_, TauriState>,
) -> Result<SparkySynthesizedAudio, String> {
    state
        .voice
        .synthesize(&text, voice_id.as_deref(), rate_percent)
        .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sparky_voice_transcribe(
    audio_base64: String,
    state: State<'_, TauriState>,
) -> Result<SparkyTranscribedSpeech, String> {
    state.voice.transcribe_wav_base64(&audio_base64).await
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_voice_status(
    state: State<'_, TauriState>,
) -> Result<SparkyVoiceStatus, String> {
    Ok(state.voice.status())
}

#[tauri::command]
pub async fn sparky_voice_install_pack(
    app: tauri::AppHandle,
    state: State<'_, TauriState>,
) -> Result<SparkyVoiceStatus, String> {
    state.voice.install_local_pack(app).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sparky_voice_install_piper(
    voice_id: String,
    app: tauri::AppHandle,
    state: State<'_, TauriState>,
) -> Result<SparkyVoiceStatus, String> {
    state.voice.install_piper_voice(app, &voice_id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sparky_live_start(
    voice_name: Option<String>,
    system_instruction: Option<String>,
    known_projects: Option<Vec<SparkyLiveProjectRef>>,
    app: tauri::AppHandle,
    state: State<'_, TauriState>,
) -> Result<SparkyLiveStatePayload, String> {
    let persona =
        build_persona_prompt_context_at(&default_sparky_persona_dir()).unwrap_or_default();
    let extra = system_instruction.unwrap_or_default();
    let combined = [persona.trim(), extra.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    state
        .voice
        .live_start(
            app,
            voice_name,
            combined,
            known_projects.unwrap_or_default(),
        )
        .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sparky_live_send_audio(
    pcm16_base64: String,
    state: State<'_, TauriState>,
) -> Result<(), String> {
    state.voice.live_send_audio(pcm16_base64).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sparky_live_send_text(
    text: String,
    state: State<'_, TauriState>,
) -> Result<(), String> {
    state.voice.live_send_text(text).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sparky_live_send_tool_response(
    id: String,
    name: String,
    response: Value,
    state: State<'_, TauriState>,
) -> Result<(), String> {
    state
        .voice
        .live_send_tool_response(id, name, response)
        .await
}

#[tauri::command]
pub async fn sparky_live_stop(state: State<'_, TauriState>) -> Result<(), String> {
    state.voice.live_stop().await;
    Ok(())
}

#[tauri::command]
pub async fn antigravity_list_sessions(
    state: State<'_, TauriState>,
) -> Result<Vec<AntigravitySessionSummary>, String> {
    Ok(state.antigravity.list_sessions().await)
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_persona_list() -> Result<Vec<SparkyPersonaFile>, String> {
    list_persona_files_at(&default_sparky_persona_dir())
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_persona_save(id: String, content: String) -> Result<SparkyPersonaFile, String> {
    save_persona_file_at(&default_sparky_persona_dir(), &id, &content)
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_persona_reset(id: String) -> Result<SparkyPersonaFile, String> {
    reset_persona_file_at(&default_sparky_persona_dir(), &id)
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn window_ready_show(window: tauri::WebviewWindow) -> Result<(), String> {
    let _ = window.unminimize();
    let _ = window.maximize();
    window.show().map_err(|err| err.to_string())?;
    let _ = window.set_focus();
    tracing::info!(label = %window.label(), "frontend mounted; main window shown");
    Ok(())
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_persona_context() -> Result<String, String> {
    build_persona_prompt_context_at(&default_sparky_persona_dir())
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_history_load(
    limit: Option<usize>,
) -> Result<Vec<crate::sparky_memory::SparkyAskMessage>, String> {
    crate::sparky_memory::load_ask_history_at(&default_sparky_persona_dir(), limit.unwrap_or(200))
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_history_append(
    message: crate::sparky_memory::SparkyAskMessage,
) -> Result<crate::sparky_memory::SparkyAskMessage, String> {
    crate::sparky_memory::append_ask_message_at(&default_sparky_persona_dir(), message)
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_history_clear() -> Result<(), String> {
    crate::sparky_memory::clear_ask_history_at(&default_sparky_persona_dir())
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_learning_get_prefs() -> Result<crate::sparky_memory::SparkyLearningPrefs, String>
{
    Ok(crate::sparky_memory::load_learning_prefs_at(
        &default_sparky_persona_dir(),
    ))
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_learning_set_prefs(
    prefs: crate::sparky_memory::SparkyLearningPrefs,
) -> Result<crate::sparky_memory::SparkyLearningPrefs, String> {
    crate::sparky_memory::save_learning_prefs_at(&default_sparky_persona_dir(), &prefs)
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_learning_list() -> Result<Vec<crate::sparky_memory::SparkyLearningEntry>, String>
{
    crate::sparky_memory::list_learning_log_at(&default_sparky_persona_dir())
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::unused_async)]
pub async fn sparky_learning_delete(entry_id: String) -> Result<bool, String> {
    crate::sparky_memory::delete_learning_entry_at(
        &default_sparky_persona_dir(),
        &agent_core::default_global_memory_dir(),
        &entry_id,
    )
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_learning_reflect_now()
-> Result<crate::sparky_memory::SparkyReflectResult, String> {
    let dir = default_sparky_persona_dir();
    let prefs = crate::sparky_memory::load_learning_prefs_at(&dir);
    crate::sparky_memory::reflect_and_learn_at(
        &dir,
        &agent_core::default_global_memory_dir(),
        prefs.sync_second_brain,
    )
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_projects_scan(
    projects: Vec<crate::sparky_memory::SparkyProjectTarget>,
) -> Result<Vec<crate::sparky_memory::SparkyProjectBrief>, String> {
    let dir = default_sparky_persona_dir();
    let prefs = crate::sparky_memory::load_learning_prefs_at(&dir);
    Ok(crate::sparky_memory::scan_projects_at(
        &dir,
        &agent_core::default_global_memory_dir(),
        &projects,
        prefs.sync_second_brain,
    ))
}

#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn sparky_projects_list_briefs()
-> Result<Vec<crate::sparky_memory::SparkyProjectBrief>, String> {
    Ok(crate::sparky_memory::list_project_briefs_at(
        &default_sparky_persona_dir(),
    ))
}

#[tauri::command]
pub async fn mobile_relay_status(
    state: State<'_, TauriState>,
) -> Result<MobileRelayStatus, String> {
    Ok(state.mobile_relay.status().await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mobile_relay_configure(
    state: State<'_, TauriState>,
    relay_url: String,
    enabled: bool,
) -> Result<MobileRelayStatus, String> {
    state.mobile_relay.configure(relay_url, enabled).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mobile_relay_create_pairing(
    state: State<'_, TauriState>,
    auto_renew: Option<bool>,
) -> Result<PairingTicket, String> {
    state
        .mobile_relay
        .create_pairing(auto_renew.unwrap_or(false))
        .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mobile_relay_revoke_device(
    state: State<'_, TauriState>,
    device_id: String,
) -> Result<MobileRelayStatus, String> {
    state.mobile_relay.revoke_device(&device_id).await
}

#[tauri::command]
pub async fn mobile_relay_rotate_keys(
    state: State<'_, TauriState>,
) -> Result<MobileRelayStatus, String> {
    state.mobile_relay.rotate_keys().await
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::unused_async)]
pub async fn mobile_relay_send_sparky_reply(
    state: State<'_, TauriState>,
    text: String,
) -> Result<(), String> {
    state.mobile_relay.send_sparky_reply(text);
    state.mobile_relay.notify_snapshot_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspect_repo_agents_dir_detects_skills_and_mcp() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let empty = inspect_repo_agents_dir_at(dir.path());
        assert_eq!(
            empty,
            RepoAgentsInspection {
                has_skills: false,
                has_mcp: false,
                skill_count: 0,
            }
        );

        let skills = dir.path().join(".agents").join("skills");
        std::fs::create_dir_all(skills.join("alpha"))?;
        std::fs::create_dir_all(skills.join("beta"))?;
        std::fs::write(skills.join("gamma.md"), "# gamma")?;
        std::fs::write(skills.join(".hidden.md"), "ignored")?;
        std::fs::write(dir.path().join(".agents").join("mcp.json"), "{}")?;

        let found = inspect_repo_agents_dir_at(dir.path());
        assert_eq!(
            found,
            RepoAgentsInspection {
                has_skills: true,
                has_mcp: true,
                skill_count: 3,
            }
        );
        Ok(())
    }
}
