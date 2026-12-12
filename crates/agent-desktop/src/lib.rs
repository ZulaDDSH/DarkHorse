#![forbid(unsafe_code)]

pub mod bridge;
pub mod commands;
pub mod error;
pub mod harness;
pub mod state;

pub use bridge::{DesktopApp, HARNESS_DISCONNECTED_CODE, UPSTREAM_TIMEOUT_CODE};
pub use commands::{
    HARNESS_EVENT_CHANNEL, TauriState, get_config, get_health, get_snapshot, open_external_url,
    pick_folder, send_rpc, spawn_event_forwarder, spawn_tauri_event_bridge,
};
pub use error::DesktopError;
pub use harness::LocalHarness;
pub use state::{
    BoardMessage, DesktopConfig, DiffEntry, GoalSummary, HarnessConnectionState, HealthResponse,
    MAX_BOARD_MESSAGES, MAX_DIFF_ENTRIES, MAX_ITEMS_PER_THREAD, PendingApproval, StudioSnapshot,
    StudioStore, SwarmTaskItem, TaskStatus, TeamMember, ThreadItem, ThreadView,
};
