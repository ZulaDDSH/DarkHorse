use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{BoardStore, ProviderBudgetStore};
use agent_protocol::{
    BoardCard, BoardColumn, HarnessEvent, ImplementationSummary, ProjectId, SessionStatus,
    TaskNodeId, ThreadId, VerificationGateResult,
};
use chrono::Utc;
use tokio::process::Command;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinSet;
use tracing::warn;

use crate::control::MasterController;
use crate::error::ControlError;
use crate::verification::GateReport;
use crate::worktree::WorktreeManager;

const MAX_DIFF_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct AutoQueueConfig {
    pub max_concurrency: usize,
    pub poll_interval_ms: u64,
    pub provider_name: Option<String>,
}

impl Default for AutoQueueConfig {
    fn default() -> Self {
        Self {
            max_concurrency: 2,
            poll_interval_ms: 2_000,
            provider_name: None,
        }
    }
}

pub struct AutoQueueWorker {
    controller: Arc<MasterController>,
    board: Arc<BoardStore>,
    budgets: Option<Arc<ProviderBudgetStore>>,
    event_tx: broadcast::Sender<HarnessEvent>,
    config: AutoQueueConfig,
}

impl std::fmt::Debug for AutoQueueWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutoQueueWorker")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl AutoQueueWorker {
    pub fn new(
        controller: Arc<MasterController>,
        board: Arc<BoardStore>,
        event_tx: broadcast::Sender<HarnessEvent>,
        config: AutoQueueConfig,
    ) -> Self {
        Self {
            controller,
            board,
            budgets: None,
            event_tx,
            config,
        }
    }

    pub fn with_budget_store(mut self, budgets: Arc<ProviderBudgetStore>) -> Self {
        self.budgets = Some(budgets);
        self
    }

    pub fn is_paused(&self) -> bool {
        self.budgets
            .as_ref()
            .is_some_and(|store| store.is_dispatch_paused(self.config.provider_name.as_deref()))
    }

    pub async fn process_once(
        &self,
        project_id: &ProjectId,
    ) -> Result<Vec<BoardCard>, ControlError> {
        self.process_once_for(Some(project_id)).await
    }

    pub async fn process_once_for(
        &self,
        project_id: Option<&ProjectId>,
    ) -> Result<Vec<BoardCard>, ControlError> {
        if self.is_paused() {
            return Ok(Vec::new());
        }

        let candidates = self.board.list_cards(project_id, Some(BoardColumn::Auto))?;
        let limit = self.config.max_concurrency.max(1);
        let batch: Vec<BoardCard> = candidates.into_iter().take(limit).collect();
        if batch.is_empty() {
            return Ok(Vec::new());
        }

        let mut set = JoinSet::new();
        for card in batch {
            let controller = Arc::clone(&self.controller);
            let board = Arc::clone(&self.board);
            let budgets = self.budgets.clone();
            let event_tx = self.event_tx.clone();
            set.spawn(async move {
                execute_auto_card(controller, board, budgets, event_tx, card).await
            });
        }

        let mut finished = Vec::new();
        while let Some(joined) = set.join_next().await {
            match joined {
                Ok(Ok(card)) => finished.push(card),
                Ok(Err(err)) => warn!(error = %err, "auto queue card failed"),
                Err(err) => warn!(error = %err, "auto queue worker task panicked"),
            }
        }
        Ok(finished)
    }

    pub async fn run_loop(&self, project_id: ProjectId, cancel: watch::Receiver<bool>) {
        self.run_loop_for(Some(project_id), cancel).await;
    }

    pub async fn run_loop_all(&self, cancel: watch::Receiver<bool>) {
        self.run_loop_for(None, cancel).await;
    }

    async fn run_loop_for(&self, project_id: Option<ProjectId>, mut cancel: watch::Receiver<bool>) {
        let interval = Duration::from_millis(self.config.poll_interval_ms.max(100));
        loop {
            if *cancel.borrow() {
                break;
            }
            if let Err(err) = self.process_once_for(project_id.as_ref()).await {
                warn!(error = %err, project_id = ?project_id, "auto queue poll failed");
            }
            tokio::select! {
                () = tokio::time::sleep(interval) => {}
                _ = cancel.changed() => {
                    if *cancel.borrow() {
                        break;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn execute_auto_card(
    controller: Arc<MasterController>,
    board: Arc<BoardStore>,
    budgets: Option<Arc<ProviderBudgetStore>>,
    event_tx: broadcast::Sender<HarnessEvent>,
    card: BoardCard,
) -> Result<BoardCard, ControlError> {
    let thread_id = ThreadId::new_v4();
    let claimed = board.claim_card(Some(&card.project_id), &card.id, thread_id)?;
    emit_board_event(&event_tx, &claimed);

    let workspace_root = controller
        .store()
        .load_project(&claimed.project_id)
        .ok()
        .map(|project| PathBuf::from(project.workspace_root))
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| controller.workspace_root().to_path_buf());
    let is_git_repo = workspace_root.join(".git").exists();
    let (exec_dir, worktree_branch, worktree_ctx, base_rev) = if is_git_repo {
        let worktree_root = if workspace_root == controller.workspace_root() {
            controller.config().worktree_root.clone()
        } else {
            workspace_root.join(".darkhorse").join("worktrees")
        };
        let manager = WorktreeManager::new(workspace_root.clone(), worktree_root)
            .with_lock_wait(controller.config().repo_lock_wait);
        let task_node = TaskNodeId::new(format!("card-{}", card.id.as_str()));
        let mapping = match manager.create(&task_node).await {
            Ok(mapping) => mapping,
            Err(err) => {
                recover_failed_card(
                    &board,
                    &event_tx,
                    &claimed,
                    None,
                    None,
                    &format!("Worktree creation failed: {err}"),
                );
                return Err(err);
            }
        };
        let dir = PathBuf::from(&mapping.path);
        let base_rev = git_head_rev(&dir).await;
        let branch = mapping.branch.clone();
        (dir, Some(branch), Some((manager, mapping)), base_rev)
    } else {
        (workspace_root.clone(), None, None, None)
    };

    let card_controller = match controller.scoped_for_worktree(exec_dir.clone(), budgets) {
        Ok(scoped) => scoped.with_hooks_root(workspace_root.clone()),
        Err(err) => {
            recover_failed_card(
                &board,
                &event_tx,
                &claimed,
                worktree_branch,
                None,
                &format!("Worktree scope setup failed: {err}"),
            );
            return Err(err);
        }
    };
    let prompt = build_card_prompt(&claimed);
    let session = match card_controller.create_session(&claimed.project_id, &claimed.title) {
        Ok(session) => session,
        Err(ControlError::ProjectNotFound(_)) => {
            let project =
                match card_controller.ensure_project(claimed.project_id.as_str(), &exec_dir) {
                    Ok(project) => project,
                    Err(err) => {
                        recover_failed_card(
                            &board,
                            &event_tx,
                            &claimed,
                            worktree_branch,
                            None,
                            &format!("Project setup failed: {err}"),
                        );
                        return Err(err);
                    }
                };
            match card_controller.create_session(&project.id, &claimed.title) {
                Ok(session) => session,
                Err(err) => {
                    recover_failed_card(
                        &board,
                        &event_tx,
                        &claimed,
                        worktree_branch,
                        None,
                        &format!("Session creation failed: {err}"),
                    );
                    return Err(err);
                }
            }
        }
        Err(err) => {
            recover_failed_card(
                &board,
                &event_tx,
                &claimed,
                worktree_branch,
                None,
                &format!("Session creation failed: {err}"),
            );
            return Err(err);
        }
    };

    let outcome = match card_controller.run(session, Some(&prompt), None).await {
        Ok(outcome) => outcome,
        Err(err) => {
            let (_, partial_diff) = if is_git_repo {
                capture_git_changes(&exec_dir, base_rev.as_deref()).await
            } else {
                (Vec::new(), None)
            };
            recover_failed_card(
                &board,
                &event_tx,
                &claimed,
                worktree_branch,
                partial_diff,
                &format!("Auto execution failed: {err}"),
            );
            return Err(err);
        }
    };
    if outcome.status == SessionStatus::Cancelled {
        let (_, partial_diff) = if is_git_repo {
            capture_git_changes(&exec_dir, base_rev.as_deref()).await
        } else {
            (Vec::new(), None)
        };
        let err = ControlError::SessionCancelled(outcome.session_id);
        recover_failed_card(
            &board,
            &event_tx,
            &claimed,
            worktree_branch,
            partial_diff,
            &format!("Auto execution stopped: {err}"),
        );
        return Err(err);
    }
    let gate_report = if let Some(report) = outcome.gate {
        report
    } else if !card_controller.config().gate.is_empty() {
        card_controller.config().gate.run(&exec_dir).await
    } else {
        GateReport {
            checks: Vec::new(),
            passed: true,
        }
    };

    if let Some((manager, mapping)) = worktree_ctx.as_ref() {
        let commit_msg = format!("Auto card {}: {}", claimed.id.as_str(), claimed.title);
        if let Err(err) = manager.commit_all(mapping, &commit_msg).await {
            let (_, partial_diff) = capture_git_changes(&exec_dir, base_rev.as_deref()).await;
            recover_failed_card(
                &board,
                &event_tx,
                &claimed,
                worktree_branch,
                partial_diff,
                &format!("Failed to commit worktree changes: {err}"),
            );
            return Err(err);
        }
    }

    let (files_touched, worktree_diff) = if is_git_repo {
        capture_git_changes(&exec_dir, base_rev.as_deref()).await
    } else {
        (Vec::new(), None)
    };

    if worktree_branch.is_some() || worktree_diff.is_some() {
        let _ = board.set_worktree_info(
            &claimed.project_id,
            &claimed.id,
            worktree_branch,
            worktree_diff,
        );
    }

    let verification_results = gate_report_to_protocol(&gate_report);
    let summary_text = format!(
        "Executed card `{}` ({:?}, {} tokens, verification: {}).",
        claimed.title,
        outcome.status,
        outcome.tokens_used,
        if gate_report.passed {
            "passed"
        } else {
            "failed"
        }
    );
    let summary = ImplementationSummary {
        summary: summary_text,
        files_touched,
        verification_results,
    };

    let finished = board.submit_for_review(Some(&claimed.project_id), &claimed.id, summary)?;
    emit_board_event(&event_tx, &finished);
    Ok(finished)
}

fn recover_failed_card(
    board: &BoardStore,
    event_tx: &broadcast::Sender<HarnessEvent>,
    claimed: &BoardCard,
    worktree_branch: Option<String>,
    worktree_diff: Option<String>,
    reason: &str,
) {
    if worktree_branch.is_some() || worktree_diff.is_some() {
        let _ = board.set_worktree_info(
            &claimed.project_id,
            &claimed.id,
            worktree_branch,
            worktree_diff,
        );
    }
    if let Ok(updated) = board.reject_card(
        Some(&claimed.project_id),
        &claimed.id,
        Some(reason.to_owned()),
        Some(BoardColumn::Pending),
    ) {
        emit_board_event(event_tx, &updated);
    }
}

async fn git_head_rev(dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["rev-parse", "HEAD"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let rev = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if rev.is_empty() { None } else { Some(rev) }
}

fn build_card_prompt(card: &BoardCard) -> String {
    let mut prompt = format!("Task: {}", card.title);
    if !card.description.trim().is_empty() {
        prompt.push_str("\n\nDescription:\n");
        prompt.push_str(card.description.trim());
    }
    if let Some(plan) = &card.plan {
        if !plan.trim().is_empty() {
            prompt.push_str("\n\nPlan:\n");
            prompt.push_str(plan.trim());
        }
    }
    if let Some(reason) = &card.rejection_reason {
        if !reason.trim().is_empty() {
            prompt.push_str("\n\nRequested Changes (from previous review):\n");
            prompt.push_str(reason.trim());
        }
    }
    prompt
}

fn gate_report_to_protocol(report: &GateReport) -> Vec<VerificationGateResult> {
    report
        .checks
        .iter()
        .map(|check| VerificationGateResult {
            label: check.label.clone(),
            passed: check.success,
            exit_code: check.exit_code,
            duration_ms: check.duration_ms,
            output: if check.output.trim().is_empty() {
                None
            } else {
                Some(check.output.clone())
            },
        })
        .collect()
}

async fn capture_git_changes(dir: &Path, base_rev: Option<&str>) -> (Vec<String>, Option<String>) {
    let mut files: Vec<String> = Vec::new();
    if let Some(rev) = base_rev {
        let diff_names = Command::new("git")
            .current_dir(dir)
            .args(["diff", "--name-only", rev])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .await;
        if let Ok(out) = diff_names
            && out.status.success()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() && !files.iter().any(|existing| existing == trimmed) {
                    files.push(trimmed.to_owned());
                }
            }
        }
    }

    let status_out = Command::new("git")
        .current_dir(dir)
        .args(["status", "--porcelain"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await;
    if let Ok(out) = status_out
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some(path) = line.get(3..).map(str::trim)
                && !path.is_empty()
                && !files.iter().any(|existing| existing == path)
            {
                files.push(path.to_owned());
            }
        }
    }

    let diff_target = base_rev.unwrap_or("HEAD");
    let diff_out = Command::new("git")
        .current_dir(dir)
        .args(["diff", diff_target])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await;
    let diff = match diff_out {
        Ok(out) if out.status.success() => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            if text.len() > MAX_DIFF_BYTES {
                let mut end = MAX_DIFF_BYTES;
                while !text.is_char_boundary(end) && end > 0 {
                    end -= 1;
                }
                text.truncate(end);
                text.push_str("\n... [diff truncated]");
            }
            if text.trim().is_empty() {
                None
            } else {
                Some(text)
            }
        }
        _ => None,
    };

    (files, diff)
}

fn emit_board_event(event_tx: &broadcast::Sender<HarnessEvent>, card: &BoardCard) {
    let _ = event_tx.send(HarnessEvent::BoardUpdated {
        project_id: card.project_id.clone(),
        card: Box::new(card.clone()),
        updated_at: Utc::now(),
    });
}
