#![forbid(unsafe_code)]

pub mod control;
pub mod error;
mod lock;
pub mod plan;
pub mod verification;
pub mod worktree;

pub use control::{
    AutoQueueConfig, AutoQueueWorker, ControlConfig, ControlOutcome, MasterController,
    ScheduleRunner, cancel_stored_session,
};
pub use error::ControlError;
pub use plan::{DEFAULT_MAX_TASKS, HeuristicPlanner, TaskPlanner};
pub use verification::{GateCheck, GateCommand, GateReport, VerificationGate};
pub use worktree::WorktreeManager;
