use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::TaskNodeId;

use super::{TaskNode, TaskStatus};

pub const MAX_TASK_NODES: usize = 256;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum HierarchyError {
    #[error("task plan exceeds maximum of {max} nodes (observed {observed})")]
    TooManyNodes { max: usize, observed: usize },

    #[error("duplicate task node id `{id}`")]
    DuplicateNode { id: TaskNodeId },

    #[error("task node `{id}` depends on itself")]
    SelfDependency { id: TaskNodeId },

    #[error("task node `{id}` depends on unknown node `{dependency}`")]
    UnknownDependency {
        id: TaskNodeId,
        dependency: TaskNodeId,
    },

    #[error("task plan contains a dependency cycle involving `{id}`")]
    Cycle { id: TaskNodeId },

    #[error("session already tracks the maximum of {max} worker worktrees")]
    TooManyWorktrees { max: usize },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskDag {
    #[serde(default)]
    pub nodes: Vec<TaskNode>,
}

impl TaskDag {
    pub fn new(nodes: Vec<TaskNode>) -> Self {
        Self { nodes }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn node(&self, id: &TaskNodeId) -> Option<&TaskNode> {
        self.nodes.iter().find(|node| &node.id == id)
    }

    pub fn node_mut(&mut self, id: &TaskNodeId) -> Option<&mut TaskNode> {
        self.nodes.iter_mut().find(|node| &node.id == id)
    }

    pub fn set_status(&mut self, id: &TaskNodeId, status: TaskStatus) -> bool {
        match self.node_mut(id) {
            Some(node) => {
                node.status = status;
                true
            }
            None => false,
        }
    }

    pub fn validate(&self) -> Result<(), HierarchyError> {
        if self.nodes.len() > MAX_TASK_NODES {
            return Err(HierarchyError::TooManyNodes {
                max: MAX_TASK_NODES,
                observed: self.nodes.len(),
            });
        }

        let mut ids = BTreeSet::new();
        for node in &self.nodes {
            if !ids.insert(node.id.as_str()) {
                return Err(HierarchyError::DuplicateNode {
                    id: node.id.clone(),
                });
            }
        }

        for node in &self.nodes {
            for dep in &node.depends_on {
                if dep == &node.id {
                    return Err(HierarchyError::SelfDependency {
                        id: node.id.clone(),
                    });
                }
                if !ids.contains(dep.as_str()) {
                    return Err(HierarchyError::UnknownDependency {
                        id: node.id.clone(),
                        dependency: dep.clone(),
                    });
                }
            }
        }

        self.topological_order().map(|_| ())
    }

    pub fn topological_order(&self) -> Result<Vec<TaskNodeId>, HierarchyError> {
        let mut in_degree: BTreeMap<&str, usize> = BTreeMap::new();
        let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();

        for node in &self.nodes {
            in_degree.entry(node.id.as_str()).or_insert(0);
            for dep in &node.depends_on {
                *in_degree.entry(node.id.as_str()).or_insert(0) += 1;
                dependents
                    .entry(dep.as_str())
                    .or_default()
                    .push(node.id.as_str());
            }
        }

        let mut ready: Vec<&str> = in_degree
            .iter()
            .filter_map(|(id, degree)| (*degree == 0).then_some(*id))
            .collect();
        ready.sort_unstable();

        let mut ordered = Vec::with_capacity(self.nodes.len());
        while let Some(id) = ready.pop() {
            ordered.push(id);
            let mut unlocked = Vec::new();
            for dependent in dependents.get(id).map_or(&[][..], Vec::as_slice) {
                if let Some(degree) = in_degree.get_mut(dependent) {
                    *degree = degree.saturating_sub(1);
                    if *degree == 0 {
                        unlocked.push(*dependent);
                    }
                }
            }
            unlocked.sort_unstable();
            ready.extend(unlocked);
        }

        if ordered.len() != self.nodes.len() {
            let stuck = self
                .nodes
                .iter()
                .find(|node| !ordered.contains(&node.id.as_str()))
                .map(|node| node.id.clone());
            return Err(HierarchyError::Cycle {
                id: stuck.unwrap_or_else(|| TaskNodeId::new("unknown")),
            });
        }

        let by_id: BTreeMap<&str, &TaskNode> = self
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect();
        Ok(ordered
            .into_iter()
            .filter_map(|id| by_id.get(id).map(|node| node.id.clone()))
            .collect())
    }

    pub fn ready_ids(&self) -> Vec<TaskNodeId> {
        let succeeded: BTreeSet<&str> = self
            .nodes
            .iter()
            .filter(|node| node.status == TaskStatus::Succeeded)
            .map(|node| node.id.as_str())
            .collect();

        self.nodes
            .iter()
            .filter(|node| node.status == TaskStatus::Pending)
            .filter(|node| {
                node.depends_on
                    .iter()
                    .all(|dep| succeeded.contains(dep.as_str()))
            })
            .map(|node| node.id.clone())
            .collect()
    }

    pub fn is_complete(&self) -> bool {
        self.nodes.iter().all(|node| node.status.is_terminal())
    }

    pub fn all_succeeded(&self) -> bool {
        !self.nodes.is_empty()
            && self
                .nodes
                .iter()
                .all(|node| node.status == TaskStatus::Succeeded)
    }

    /// Returns nodes left `Running` by an interrupted run to `Pending`.
    pub fn reset_interrupted(&mut self) -> Vec<TaskNodeId> {
        let mut reset = Vec::new();
        for node in &mut self.nodes {
            if node.status == TaskStatus::Running {
                node.status = TaskStatus::Pending;
                reset.push(node.id.clone());
            }
        }
        reset
    }

    pub fn skip_pending(&mut self) {
        for node in &mut self.nodes {
            if !node.status.is_terminal() {
                node.status = TaskStatus::Skipped;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::hierarchy::WorkerRole;

    fn node(title: &str) -> TaskNode {
        TaskNode::new(title, title, WorkerRole::Coder)
    }

    #[test]
    fn orders_dependencies_before_dependents() {
        let scout = node("scout");
        let scout_id = scout.id.clone();
        let coder = node("coder").depends_on([scout_id.clone()]);
        let coder_id = coder.id.clone();
        let verifier = node("verifier").depends_on([coder_id.clone()]);
        let dag = TaskDag::new(vec![verifier, coder, scout]);

        dag.validate().expect("valid dag");
        let order = dag.topological_order().expect("order");
        let scout_pos = order.iter().position(|id| id == &scout_id).expect("scout");
        let coder_pos = order.iter().position(|id| id == &coder_id).expect("coder");
        assert!(scout_pos < coder_pos);
    }

    #[test]
    fn detects_cycles_unknown_deps_and_self_deps() {
        let a = node("a");
        let a_id = a.id.clone();
        let b = node("b").depends_on([a_id.clone()]);
        let b_id = b.id.clone();
        let mut cyclic_a = a.clone();
        cyclic_a.depends_on = vec![b_id];
        assert!(matches!(
            TaskDag::new(vec![cyclic_a, b]).validate(),
            Err(HierarchyError::Cycle { .. })
        ));

        let dangling = node("c").depends_on([TaskNodeId::new("missing")]);
        assert!(matches!(
            TaskDag::new(vec![dangling]).validate(),
            Err(HierarchyError::UnknownDependency { .. })
        ));

        let mut self_dep = node("d");
        let self_id = self_dep.id.clone();
        self_dep.depends_on = vec![self_id];
        assert!(matches!(
            TaskDag::new(vec![self_dep]).validate(),
            Err(HierarchyError::SelfDependency { .. })
        ));
    }

    #[test]
    fn readiness_follows_dependency_completion() {
        let scout = node("scout");
        let scout_id = scout.id.clone();
        let coder = node("coder").depends_on([scout_id.clone()]);
        let coder_id = coder.id.clone();
        let mut dag = TaskDag::new(vec![scout, coder]);

        assert_eq!(dag.ready_ids(), vec![scout_id.clone()]);
        dag.set_status(&scout_id, TaskStatus::Succeeded);
        assert_eq!(dag.ready_ids(), vec![coder_id.clone()]);
        dag.set_status(&coder_id, TaskStatus::Succeeded);
        assert_eq!(dag.ready_ids().len(), 0);
        assert!(dag.is_complete());
        assert!(dag.all_succeeded());
    }

    #[test]
    fn rejects_plans_over_the_node_bound() {
        let nodes = (0..=MAX_TASK_NODES)
            .map(|idx| node(&format!("n{idx}")))
            .collect();
        let dag = TaskDag::new(nodes);
        assert!(matches!(
            dag.validate(),
            Err(HierarchyError::TooManyNodes { .. })
        ));
    }

    #[test]
    fn reset_interrupted_requeues_only_running_nodes() {
        let done = node("done");
        let interrupted = node("interrupted");
        let (done_id, interrupted_id) = (done.id.clone(), interrupted.id.clone());
        let mut dag = TaskDag::new(vec![done, interrupted]);
        dag.set_status(&done_id, TaskStatus::Succeeded);
        dag.set_status(&interrupted_id, TaskStatus::Running);

        assert_eq!(dag.reset_interrupted(), vec![interrupted_id.clone()]);
        assert_eq!(dag.ready_ids(), vec![interrupted_id]);
        assert_eq!(
            dag.node(&done_id).map(|n| n.status),
            Some(TaskStatus::Succeeded)
        );
    }

    #[test]
    fn skip_pending_marks_unfinished_nodes() {
        let mut dag = TaskDag::new(vec![node("a"), node("b")]);
        dag.skip_pending();
        assert!(dag.is_complete());
        assert!(!dag.all_succeeded());
    }
}
