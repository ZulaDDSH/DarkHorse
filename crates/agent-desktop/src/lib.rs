#![forbid(unsafe_code)]

pub mod bridge;
pub mod browser;
pub mod commands;
pub mod error;
pub mod harness;
pub mod state;

pub use agent_protocol::WorkspaceDiffFile;
pub use bridge::{DesktopApp, EmbeddedHarness, HARNESS_DISCONNECTED_CODE, UPSTREAM_TIMEOUT_CODE};
pub use browser::{
    BrowserError, BrowserTab, BrowserTabList, BrowserTabManager, BrowserViewportBounds,
    MAX_BROWSER_TABS, MAX_PERSIST_BYTES, MAX_TITLE_BYTES, MAX_URL_BYTES, MEDIA_HOOK_INIT_SCRIPT,
    PersistedBrowserState,
};
pub use commands::{
    HARNESS_EVENT_CHANNEL, TauriState, browser_close_tab, browser_dock_active_tab,
    browser_focus_tab, browser_list_tabs, browser_navigate_tab, browser_open_tab,
    browser_reload_tab, browser_set_muted, get_config, get_health, get_snapshot, git_accept_file,
    git_revert_file, git_workspace_diff, git_workspace_diffs, git_workspace_status, memory_delete,
    memory_list, memory_pin, memory_save, memory_search, open_external_url, pick_folder,
    plugin_install, plugin_list_available, plugin_list_installed, plugin_registry_sync,
    plugin_set_enabled, plugin_uninstall, send_rpc, spawn_event_forwarder,
    spawn_tauri_event_bridge, thread_fork, thread_rewind, thread_set_model,
};
pub use error::DesktopError;
pub use harness::LocalHarness;
pub use state::{
    BoardMessage, DesktopConfig, DiffEntry, EMBEDDED_HARNESS_URL, GoalSummary,
    HarnessConnectionState, HealthResponse, MAX_BOARD_MESSAGES, MAX_DIFF_ENTRIES,
    MAX_ITEMS_PER_THREAD, PendingApproval, StudioSnapshot, StudioStore, SwarmTaskItem, TaskStatus,
    TeamMember, ThreadItem, ThreadTelemetry, ThreadView,
};
