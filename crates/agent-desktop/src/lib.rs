#![forbid(unsafe_code)]

pub mod antigravity;
pub mod bridge;
pub mod browser;
pub mod commands;
pub mod computer_use;
pub mod error;
pub mod git;
pub mod harness;
pub mod hooks;
pub mod importer;
pub mod instructions;
pub mod logs;
pub mod mobile_relay;
pub mod notifications;
pub mod sparky_memory;
pub mod sparky_persona;
pub mod state;
pub mod terminal;
pub mod updater;
pub mod voice;

pub use antigravity::{
    ANTIGRAVITY_ALERT_EVENT, ANTIGRAVITY_SESSIONS_EVENT, AntigravitySessionAlert,
    AntigravitySessionStatus, AntigravitySessionSummary, AntigravitySessionTracker,
    AntigravityWatcher,
};
pub use bridge::{DesktopApp, EmbeddedHarness, HARNESS_DISCONNECTED_CODE, UPSTREAM_TIMEOUT_CODE};
pub use browser::{
    BrowserError, BrowserTab, BrowserTabList, BrowserTabManager, BrowserViewportBounds,
    MAX_BROWSER_TABS, MAX_PERSIST_BYTES, MAX_TITLE_BYTES, MAX_URL_BYTES, MEDIA_HOOK_INIT_SCRIPT,
    PersistedBrowserState,
};
pub use commands::{
    HARNESS_EVENT_CHANNEL, ProfileStatusSummary, RepoAgentsInspection, TauriState,
    agent_instructions_delete, agent_instructions_list, agent_instructions_save,
    antigravity_list_sessions, board_card_approve_merge, board_card_create, board_card_move,
    board_card_reject, board_list, browser_close_tab, browser_dock_active_tab, browser_focus_tab,
    browser_hide_all_tabs, browser_list_tabs, browser_navigate_tab, browser_open_tab,
    browser_reload_tab, browser_set_muted, budget_acknowledge, budget_reset, budget_set_limit,
    budget_status, clear_app_logs, computer_use_focus_window, computer_use_input,
    computer_use_list_windows, computer_use_screenshot, computer_use_set_settings,
    computer_use_status, discover_external_chats, get_app_logs, get_config, get_health,
    get_notification_prefs, get_snapshot, git_accept_file, git_revert_file, git_workspace_diffs,
    git_worktree_cleanup_merged, git_worktree_list, git_worktree_prune, git_worktree_remove,
    hooks_delete, hooks_discover, hooks_import, hooks_list, hooks_save, hooks_toggle,
    inspect_repo_agents_dir, inspect_repo_agents_dir_at, memory_ask, memory_commitments_list,
    memory_commitments_update, memory_delete, memory_graph, memory_list, memory_organize,
    memory_pin, memory_save, memory_search, memory_voice_ingest, mobile_relay_configure,
    mobile_relay_create_pairing, mobile_relay_revoke_device, mobile_relay_rotate_keys,
    mobile_relay_send_sparky_reply, mobile_relay_status, open_external_url, pick_folder,
    plugin_install, plugin_list_available, plugin_list_installed, plugin_registry_sync,
    plugin_set_enabled, plugin_uninstall, profile_set_execution_backend, profile_status,
    profile_use, read_external_chat, schedule_add, schedule_list, schedule_remove,
    schedule_run_now, schedule_set_enabled, send_native_notification, send_rpc,
    set_notification_prefs, skill_draft_from_thread, skill_list, skill_read, skill_save,
    skill_set_enabled, sparky_history_append, sparky_history_clear, sparky_history_load,
    sparky_learning_delete, sparky_learning_get_prefs, sparky_learning_list,
    sparky_learning_reflect_now, sparky_learning_set_prefs, sparky_persona_context,
    sparky_persona_list, sparky_persona_reset, sparky_persona_save, sparky_projects_list_briefs,
    sparky_projects_scan, sparky_voice_clean_text, sparky_voice_get_prefs,
    sparky_voice_install_pack, sparky_voice_install_piper, sparky_voice_list_voices,
    sparky_voice_set_prefs, sparky_voice_status, sparky_voice_synthesize, sparky_voice_transcribe,
    spawn_event_forwarder, spawn_tauri_event_bridge, terminal_kill, terminal_resize,
    terminal_spawn, terminal_write, thread_fork, thread_rewind, thread_session_path,
    thread_set_model, updater_check, updater_download_and_install, updater_get_state,
    updater_set_preferences, upload_logs_github_issue, window_ready_show, workspace_list_files,
};
pub use computer_use::{
    ComputerInputAction, ComputerScreenshotResult, ComputerUseSettings, ComputerUseStatus,
    OsWindowInfo,
};
pub use error::DesktopError;
pub use git::{WorkspaceDiffFile, WorktreeCleanupResult, WorktreeInfo};
pub use harness::LocalHarness;
pub use hooks::HookConfig;
pub use instructions::AgentInstructionFile;
pub use logs::{AppLogEntry, AppLogLayer, AppLogStore};
pub use mobile_relay::{MobileRelayManager, MobileRelayStatus, PairedDeviceView, PairingTicket};
pub use notifications::NotificationPreferences;
pub use sparky_memory::{
    SparkyAskMessage, SparkyLearningEntry, SparkyLearningPrefs, SparkyProjectBrief,
    SparkyProjectTarget, SparkyReflectResult,
};
pub use sparky_persona::SparkyPersonaFile;
pub use state::{
    BoardMessage, DesktopConfig, DiffEntry, EMBEDDED_HARNESS_URL, GoalSummary,
    HarnessConnectionState, HealthResponse, MAX_BOARD_MESSAGES, MAX_DIFF_ENTRIES,
    MAX_ITEMS_PER_THREAD, PendingApproval, StudioSnapshot, StudioStore, SwarmTaskItem, TaskStatus,
    TeamMember, ThreadItem, ThreadTelemetry, ThreadView,
};
pub use terminal::{
    DEFAULT_IDLE_EVICT_SECS, TERMINAL_EXIT_EVENT, TERMINAL_OUTPUT_EVENT, TerminalExitEvent,
    TerminalManager, TerminalOutputEvent, TerminalSpawnResult,
};
pub use updater::{
    UPDATER_PROGRESS_EVENT, UpdateChannel, UpdateCheckResult, UpdatePreferences,
    UpdateProgressEvent, UpdateStateSnapshot, UpdaterManager,
};
pub use voice::{
    SPARKY_INBOX_EVENT, SparkyCleanedSpeech, SparkySynthesizedAudio, SparkyTranscribedSpeech,
    SparkyVoiceManager, SparkyVoicePreferences, SparkyVoiceStatus,
};
