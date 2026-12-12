use agent_protocol::{TaskDag, TaskNode, TaskScope, WorkerRole};

use crate::plan::TaskPlanner;

pub const DEFAULT_MAX_TASKS: usize = 8;

#[derive(Debug, Default, Clone, Copy)]
pub struct HeuristicPlanner;

impl HeuristicPlanner {
    pub const fn new() -> Self {
        Self
    }
}

impl TaskPlanner for HeuristicPlanner {
    fn plan(&self, prompt: &str, max_tasks: usize) -> TaskDag {
        let budget = max_tasks.clamp(1, DEFAULT_MAX_TASKS);
        let objective = prompt.trim();
        let target = infer_target(objective);
        let mut nodes = Vec::with_capacity(budget.min(3));

        if budget >= 1 {
            let scout = TaskNode::new(
                "scout",
                format!("Survey the workspace for: {objective}"),
                WorkerRole::Scout,
            )
            .with_scope(TaskScope::ReadOnly {
                allowed_paths: vec![".".to_owned()],
            })
            .with_target(target.clone())
            .with_token_budget(16_000);
            nodes.push(scout);
        }

        if budget >= 2 {
            let scout_id = nodes.first().map(|node| node.id.clone());
            let mut coder = TaskNode::new(
                "implement",
                format!("Implement the requested change: {objective}"),
                WorkerRole::Coder,
            )
            .with_scope(TaskScope::Workspace {
                root: ".".to_owned(),
            })
            .with_target(target.clone())
            .with_token_budget(48_000);
            if let Some(id) = scout_id {
                coder = coder.depends_on([id]);
            }
            nodes.push(coder);
        }

        if budget >= 3 {
            let coder_id = nodes.last().map(|node| node.id.clone());
            let mut verifier = TaskNode::new(
                "verify",
                format!("Verify the implemented change: {objective}"),
                WorkerRole::Verifier,
            )
            .with_scope(TaskScope::ReadOnly {
                allowed_paths: vec![".".to_owned()],
            })
            .with_target(target)
            .with_token_budget(16_000);
            if let Some(id) = coder_id {
                verifier = verifier.depends_on([id]);
            }
            nodes.push(verifier);
        }

        TaskDag::new(nodes)
    }
}

fn infer_target(prompt: &str) -> String {
    for token in prompt.split_whitespace() {
        let candidate = token.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric() && c != '/' && c != '-' && c != '_' && c != '.'
        });
        if candidate.is_empty() {
            continue;
        }
        let lower = candidate.to_ascii_lowercase();
        let has_rust_extension = std::path::Path::new(&lower)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"));
        let looks_like_path = candidate.contains('/')
            || has_rust_extension
            || lower.starts_with("crates/")
            || lower.starts_with("src/");
        if looks_like_path {
            let trimmed = candidate.trim_end_matches(['/', '.']);
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    ".".to_owned()
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use agent_protocol::TaskStatus;

    #[test]
    fn plan_is_deterministic_and_dependency_ordered() {
        let planner = HeuristicPlanner::new();
        let a = planner.plan("refactor crates/agent-core/src/lib.rs", 4);
        let b = planner.plan("refactor crates/agent-core/src/lib.rs", 4);

        a.validate().expect("valid plan");
        assert_eq!(a.nodes.len(), 3);
        assert_eq!(a.ready_ids().len(), 1);

        let shapes: Vec<_> = a
            .nodes
            .iter()
            .map(|node| (node.role, node.title.clone(), node.depends_on.len()))
            .collect();
        let shapes_b: Vec<_> = b
            .nodes
            .iter()
            .map(|node| (node.role, node.title.clone(), node.depends_on.len()))
            .collect();
        assert_eq!(shapes, shapes_b);
        assert_eq!(a.nodes[0].role, WorkerRole::Scout);
        assert_eq!(a.nodes[1].role, WorkerRole::Coder);
        assert_eq!(a.nodes[2].role, WorkerRole::Verifier);
        assert_eq!(
            a.nodes[1].target.as_deref(),
            Some("crates/agent-core/src/lib.rs")
        );
        assert!(a.nodes.iter().all(|n| n.status == TaskStatus::Pending));
    }

    #[test]
    fn plan_respects_the_task_budget() {
        let planner = HeuristicPlanner::new();
        assert_eq!(planner.plan("do work", 1).nodes.len(), 1);
        assert_eq!(planner.plan("do work", 2).nodes.len(), 2);
        assert_eq!(planner.plan("do work", 64).nodes.len(), 3);
    }

    #[test]
    fn infer_target_falls_back_to_workspace_root() {
        assert_eq!(infer_target("summarize the repository"), ".");
        assert_eq!(infer_target("fix src/main.rs bug"), "src/main.rs");
        assert_eq!(
            infer_target("audit `crates/agent-protocol/`"),
            "crates/agent-protocol"
        );
    }
}
