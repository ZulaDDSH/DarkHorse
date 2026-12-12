mod heuristic;

pub use heuristic::{DEFAULT_MAX_TASKS, HeuristicPlanner};

use agent_protocol::TaskDag;

pub trait TaskPlanner: Send + Sync + std::fmt::Debug {
    fn plan(&self, prompt: &str, max_tasks: usize) -> TaskDag;
}
