#![forbid(unsafe_code)]

pub mod bridge;
pub mod error;
pub mod harness;
pub mod state;
pub mod ui;

pub use bridge::{DesktopApp, HARNESS_DISCONNECTED_CODE, UPSTREAM_TIMEOUT_CODE};
pub use error::DesktopError;
pub use harness::LocalHarness;
pub use state::{
    BoardMessage, DesktopConfig, DiffEntry, GoalSummary, HarnessConnectionState, HealthResponse,
    MAX_BOARD_MESSAGES, MAX_DIFF_ENTRIES, MAX_ITEMS_PER_THREAD, PendingApproval, StudioSnapshot,
    StudioStore, SwarmTaskItem, TaskStatus, TeamMember, ThreadItem, ThreadView,
};
pub use ui::{DarkHorseApp, Selection, SnapshotCache, UiAction};
