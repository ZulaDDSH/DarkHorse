use agent_core::{ChatMessage, ThreadRecord, truncate_head_tail};
use agent_protocol::hierarchy::dag::MAX_TASK_NODES;
use agent_protocol::{
    Session, TaskNodeId, TaskScope, TaskStatus, ThreadInfo, ThreadRole, TurnId, WorkerRole,
};
use tokio::task::JoinSet;
use tracing::warn;

use crate::control::MasterController;
use crate::control::dispatch::{WorkerOutcome, dispatch_node};
use crate::error::ControlError;
use crate::worktree::WorktreeManager;

const MAX_THREAD_SUMMARY_CHARS: usize = 2_000;

impl MasterController {
    #[allow(clippy::too_many_lines)]
    pub(crate) async fn execute_dag(
        &self,
        session: &mut Session,
        master: &ThreadInfo,
        turn_id: &TurnId,
        threads: &mut Vec<ThreadInfo>,
    ) -> Result<(), ControlError> {
        let mut iterations = 0usize;
        let max_iterations = MAX_TASK_NODES.saturating_mul(2);

        while !session.task_dag.is_complete() {
            iterations += 1;
            if iterations > max_iterations {
                session.task_dag.skip_pending();
                break;
            }
            if session.budget.is_exhausted() {
                session.task_dag.skip_pending();
                break;
            }

            let ready = session.task_dag.ready_ids();
            if ready.is_empty() {
                session.task_dag.skip_pending();
                break;
            }

            let concurrency = session.budget.max_concurrency.max(1);
            let batch: Vec<TaskNodeId> = ready.into_iter().take(concurrency).collect();
            let mut dispatched = Vec::with_capacity(batch.len());

            for id in batch {
                let Some(mut node) = session.task_dag.node(&id).cloned() else {
                    continue;
                };

                if self.config().use_worktrees
                    && node.role == WorkerRole::Coder
                    && matches!(node.scope, TaskScope::Workspace { .. })
                {
                    let manager = WorktreeManager::new(
                        self.workspace_root().to_path_buf(),
                        self.config().worktree_root.clone(),
                    );
                    match manager.create(&node.id).await {
                        Ok(mapping) => {
                            node.scope = TaskScope::Worktree {
                                path: mapping.path.clone(),
                                branch: mapping.branch.clone(),
                            };
                            session.add_worker_mapping(mapping);
                        }
                        Err(err) => {
                            warn!(task = %node.id, error = %err, "worktree creation failed; failing the task instead of falling back to the primary workspace");
                            session.task_dag.set_status(&node.id, TaskStatus::Failed);
                            continue;
                        }
                    }
                }

                let worker = ThreadInfo::new(
                    session.project_id.clone(),
                    session.id.clone(),
                    ThreadRole::Worker,
                    format!("{}: {}", node.role.as_str(), node.title),
                )
                .for_task(node.id.clone());
                self.store().create_thread(&worker)?;
                self.store().append(
                    &worker,
                    &ThreadRecord::Message(ChatMessage::user(node.objective.clone())),
                )?;
                threads.push(worker);

                session.task_dag.set_status(&node.id, TaskStatus::Running);
                dispatched.push(node);
            }

            if dispatched.is_empty() {
                session.task_dag.skip_pending();
                break;
            }
            self.emit_session(session);

            let mut join: JoinSet<(TaskNodeId, Result<WorkerOutcome, String>)> = JoinSet::new();
            for node in dispatched {
                let coordinator = self.coordinator_clone();
                let master_id = master.id.clone();
                let turn = turn_id.clone();
                let model = self.config().default_model.clone();
                let steps = self.config().max_steps_per_task;
                let timeout_ms = self.config().task_timeout_ms;
                let retries = self.config().max_retries;

                join.spawn(async move {
                    let mut attempt = 0usize;
                    loop {
                        let outcome = dispatch_node(
                            &coordinator,
                            &node,
                            &master_id,
                            &turn,
                            model.clone(),
                            steps,
                            timeout_ms,
                        )
                        .await;
                        match outcome {
                            Ok(ok) => return (node.id.clone(), Ok(ok)),
                            Err(err) if attempt < retries => {
                                attempt += 1;
                                warn!(task = %node.id, error = %err, "retrying worker task");
                            }
                            Err(err) => return (node.id.clone(), Err(err.to_string())),
                        }
                    }
                });
            }

            while let Some(joined) = join.join_next().await {
                match joined {
                    Ok((id, Ok(outcome))) => {
                        let status = if outcome.succeeded {
                            TaskStatus::Succeeded
                        } else {
                            TaskStatus::Failed
                        };
                        session.task_dag.set_status(&id, status);
                        session.budget.charge(1, outcome.tokens_used);
                        self.commit_worktree(session, &id).await;

                        if let Some(worker) =
                            threads.iter().find(|t| t.task_id.as_ref() == Some(&id))
                        {
                            let reply =
                                truncate_head_tail(&outcome.summary, MAX_THREAD_SUMMARY_CHARS, 40);
                            self.store().append(
                                worker,
                                &ThreadRecord::Message(ChatMessage::assistant(reply.content)),
                            )?;
                            let mut updated = worker.clone();
                            updated.turn_count = updated.turn_count.saturating_add(1);
                            updated.updated_at = chrono::Utc::now();
                            self.store().touch_thread(&updated)?;
                        }
                    }
                    Ok((id, Err(reason))) => {
                        session.task_dag.set_status(&id, TaskStatus::Failed);
                        warn!(task = %id, error = %reason, "worker task failed");
                    }
                    Err(join_err) => {
                        warn!(error = %join_err, "worker task join error");
                        session.task_dag.skip_pending();
                    }
                }
                self.emit_session(session);
            }
        }

        Ok(())
    }
}
