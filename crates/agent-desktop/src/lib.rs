#![forbid(unsafe_code)]

pub mod bridge;
pub mod commands;
pub mod error;
pub mod git;
pub mod harness;
pub mod state;

pub use bridge::{DesktopApp, EmbeddedHarness, HARNESS_DISCONNECTED_CODE, UPSTREAM_TIMEOUT_CODE};
pub use commands::{
    HARNESS_EVENT_CHANNEL, TauriState, get_config, get_health, get_snapshot, git_accept_file,
    git_revert_file, git_workspace_diffs, open_external_url, pick_folder, send_rpc,
    spawn_event_forwarder, spawn_tauri_event_bridge, thread_fork, thread_rewind, thread_set_model,
};
pub use error::DesktopError;
pub use git::WorkspaceDiffFile;
pub use harness::LocalHarness;
pub use state::{
    BoardMessage, DesktopConfig, DiffEntry, EMBEDDED_HARNESS_URL, GoalSummary,
    HarnessConnectionState, HealthResponse, MAX_BOARD_MESSAGES, MAX_DIFF_ENTRIES,
    MAX_ITEMS_PER_THREAD, PendingApproval, StudioSnapshot, StudioStore, SwarmTaskItem, TaskStatus,
    TeamMember, ThreadItem, ThreadTelemetry, ThreadView,
};
