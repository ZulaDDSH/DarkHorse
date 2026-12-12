#![forbid(unsafe_code)]

pub mod bridge;
pub mod error;
pub mod server;
pub mod state;

pub use bridge::{DesktopApp, HARNESS_DISCONNECTED_CODE, UPSTREAM_TIMEOUT_CODE};
pub use error::DesktopError;
pub use server::{STUDIO_HTML, build_router, serve_with_shutdown};
pub use state::{
    BoardMessage, DesktopConfig, DiffEntry, GoalSummary, HarnessConnectionState, HealthResponse,
    MAX_BOARD_MESSAGES, MAX_CLIENT_WS_BYTES, PendingApproval, StudioSnapshot, StudioStore,
    SwarmTaskItem, TaskStatus, TeamMember, ThreadItem, ThreadView,
};
