use std::process::Command;

use agent_core::DEFAULT_BOARD_PROJECT_ID;
use agent_protocol::{
    BoardCard, BoardCardApproveMergeParams, BoardCardApproveMergeResult, BoardCardCreateParams,
    BoardCardMoveParams, BoardCardRejectParams, BoardColumn, BoardListParams, HarnessEvent,
    ProjectId,
};
use chrono::Utc;

use super::HarnessRuntime;
use crate::error::HarnessError;

impl HarnessRuntime {
    pub fn board_list(&self, params: &BoardListParams) -> Result<Vec<BoardCard>, HarnessError> {
        Ok(self
            .board
            .list_cards(params.project_id.as_ref(), params.column)?)
    }

    pub fn board_card_create(
        &self,
        params: BoardCardCreateParams,
    ) -> Result<BoardCard, HarnessError> {
        let mut created = if let Some(parent_id) = params.parent_card_id {
            self.board.create_subtask(
                params.project_id.as_ref(),
                &parent_id,
                params.title,
                params.description,
            )?
        } else {
            let project_id = params
                .project_id
                .unwrap_or_else(|| self.default_board_project_id());
            let mut card = BoardCard::new(project_id, params.title, params.description);
            if let Some(column) = params.column {
                card.column = column;
            }
            self.board.create_card(card)?
        };
        if let Some(column) = params.column
            && created.column != column
        {
            created = self
                .board
                .move_card(Some(&created.project_id), &created.id, column)?;
        }
        self.emit_board_updated(&created);
        Ok(created)
    }

    pub fn board_card_move(&self, params: &BoardCardMoveParams) -> Result<BoardCard, HarnessError> {
        let updated =
            self.board
                .move_card(params.project_id.as_ref(), &params.card_id, params.column)?;
        self.emit_board_updated(&updated);
        Ok(updated)
    }

    pub fn board_card_approve_merge(
        &self,
        params: &BoardCardApproveMergeParams,
    ) -> Result<BoardCardApproveMergeResult, HarnessError> {
        let existing = match params.project_id.as_ref() {
            Some(pid) => self.board.get_card(pid, &params.card_id)?,
            None => self.board.find_card(&params.card_id)?,
        };
        if existing.column != BoardColumn::InTesting {
            return Err(agent_core::CoreError::InvalidCardTransition {
                card_id: params.card_id.clone(),
                from: existing.column.to_string(),
                to: BoardColumn::Completed.to_string(),
            }
            .into());
        }

        let (merged, merge_output) = if let Some(branch) = existing.worktree_branch.as_deref() {
            let trimmed = branch.trim();
            if trimmed.is_empty() {
                (false, None)
            } else {
                let merge_dir = self.resolve_project_workspace(&existing.project_id);
                let merge_was_in_progress = Command::new("git")
                    .current_dir(&merge_dir)
                    .args(["rev-parse", "-q", "--verify", "MERGE_HEAD"])
                    .output()
                    .is_ok_and(|out| out.status.success());
                let output = Command::new("git")
                    .current_dir(&merge_dir)
                    .args(["merge", "--no-ff", "--no-edit", trimmed])
                    .output()
                    .map_err(|err| {
                        HarnessError::InvalidState(format!(
                            "failed to invoke git merge for branch `{trimmed}`: {err}"
                        ))
                    })?;
                let combined = format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                )
                .trim()
                .to_owned();
                if !output.status.success() {
                    if !merge_was_in_progress {
                        let _ = Command::new("git")
                            .current_dir(&merge_dir)
                            .args(["merge", "--abort"])
                            .output();
                    }
                    return Err(HarnessError::InvalidState(format!(
                        "git merge failed for `{trimmed}`: {combined}"
                    )));
                }
                (true, Some(combined))
            }
        } else {
            (false, None)
        };

        let updated = self
            .board
            .approve_merge(params.project_id.as_ref(), &params.card_id)?;
        self.emit_board_updated(&updated);
        Ok(BoardCardApproveMergeResult {
            card: updated,
            merged,
            merge_output,
        })
    }

    pub fn board_card_reject(
        &self,
        params: &BoardCardRejectParams,
    ) -> Result<BoardCard, HarnessError> {
        let updated = self.board.reject_card(
            params.project_id.as_ref(),
            &params.card_id,
            params.reason.clone(),
            params.target_column,
        )?;
        self.emit_board_updated(&updated);
        Ok(updated)
    }

    pub(crate) fn emit_board_updated(&self, card: &BoardCard) {
        let _ = self.event_tx.send(HarnessEvent::BoardUpdated {
            project_id: card.project_id.clone(),
            card: Box::new(card.clone()),
            updated_at: Utc::now(),
        });
    }

    pub(crate) fn emit_board_update_from_tool_output(&self, tool_name: &str, stdout: &str) {
        if !matches!(
            tool_name,
            "task_claim" | "task_set_plan" | "task_create_subtask" | "task_submit_for_review"
        ) {
            return;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(stdout) {
            if let Some(card_val) = val.get("card") {
                if let Ok(card) = serde_json::from_value::<BoardCard>(card_val.clone()) {
                    self.emit_board_updated(&card);
                }
            }
        }
    }

    fn resolve_project_workspace(&self, project_id: &ProjectId) -> std::path::PathBuf {
        if let Some(hierarchy) = &self.hierarchy
            && let Ok(project) = hierarchy.store().load_project(project_id)
        {
            let path = std::path::PathBuf::from(&project.workspace_root);
            if path.is_dir() {
                return path;
            }
        }
        self.config.workspace_dir.clone()
    }

    fn default_board_project_id(&self) -> ProjectId {
        if let Some(hierarchy) = &self.hierarchy {
            if let Ok(projects) = hierarchy.store().list_projects(Some(1)) {
                if let Some(first) = projects.into_iter().next() {
                    return first.id;
                }
            }
        }
        ProjectId::new(DEFAULT_BOARD_PROJECT_ID)
    }
}
