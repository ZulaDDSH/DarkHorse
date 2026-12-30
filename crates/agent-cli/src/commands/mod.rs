pub mod auth;
pub mod chat;
pub mod control;
pub mod error_report;
pub mod headless;
pub mod mcp;
pub mod memory;
pub mod profile;
pub mod runtime;
pub mod schedule;
pub mod setup;
pub mod skill;
pub mod sparky;
pub mod swarm;

pub use auth::execute_auth;
pub use chat::execute_chat;
pub use control::{execute_control, execute_project, execute_session, execute_thread};
pub use headless::{
    EXIT_APPROVAL_REQUIRED, EXIT_QUOTA_EXCEEDED, EXIT_RUNTIME_ERROR, EXIT_SUCCESS,
    HeadlessJsonResult, HeadlessOptions, HeadlessUsage, execute_headless,
};
pub use mcp::execute_mcp;
pub use memory::execute_memory;
pub use profile::execute_profile;
pub use runtime::{execute_run, execute_serve};
pub use schedule::execute_schedule;
pub use setup::execute_setup;
pub use skill::execute_skill;
pub use sparky::execute_sparky;
pub use swarm::{execute_swarm, execute_threads};
