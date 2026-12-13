use agent_protocol::{Session, TaskNodeId};
use tracing::warn;

use crate::control::MasterController;
use crate::error::ControlError;
use crate::worktree::WorktreeManager;

impl MasterController {
    pub(crate) async fn commit_worktree(&self, session: &mut Session, task_id: &TaskNodeId) {
        let Some(mapping) = session
            .worktrees
            .iter()
            .find(|mapping| &mapping.task_id == task_id)
            .cloned()
        else {
            return;
        };
        let manager = WorktreeManager::new(
            self.workspace_root().to_path_buf(),
            self.config().worktree_root.clone(),
        );
        let message = format!("darkhorse worker {}", mapping.task_id);
        if let Err(err) = manager.commit_all(&mapping, &message).await {
            warn!(task = %task_id, error = %err, "failed to commit worker worktree");
        }
    }

    pub(crate) async fn merge_worktrees(&self, session: &mut Session) -> Result<(), ControlError> {
        let manager = WorktreeManager::new(
            self.workspace_root().to_path_buf(),
            self.config().worktree_root.clone(),
        );
        for mapping in session.worktrees.clone() {
            manager
                .merge(&mapping)
                .await
                .map_err(|err| ControlError::Git {
                    operation: "merge".to_owned(),
                    cwd: mapping.path.clone(),
                    message: err.to_string(),
                })?;
            if let Err(err) = manager.remove(&mapping).await {
                warn!(worktree = %mapping.path, error = %err, "failed to remove merged worktree");
            }
        }
        Ok(())
    }
}
