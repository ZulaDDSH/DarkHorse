use std::sync::Arc;
use std::time::Duration;

use agent_core::ScheduleStore;
use agent_protocol::{ScheduleTarget, ScheduledJob};
use chrono::{DateTime, Utc};
use tokio::sync::watch;
use tracing::warn;

use crate::control::MasterController;
use crate::error::ControlError;

pub struct ScheduleRunner {
    controller: Arc<MasterController>,
    store: Arc<ScheduleStore>,
}

impl std::fmt::Debug for ScheduleRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScheduleRunner")
            .field("store", &self.store)
            .finish_non_exhaustive()
    }
}

impl ScheduleRunner {
    pub fn new(controller: Arc<MasterController>, store: Arc<ScheduleStore>) -> Self {
        Self { controller, store }
    }

    /// Runs every due job. A job that fails is logged and still marked as
    /// ran, so it waits for its next cron slot instead of blocking the jobs
    /// after it or being retried on every poll. Only jobs that succeeded are
    /// returned.
    pub async fn run_due_once(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<ScheduledJob>, ControlError> {
        let due = self.store.due_jobs(now)?;
        let mut ran = Vec::new();
        for job in due {
            let result = self.run_job(&job).await;
            if let Err(err) = &result {
                warn!(job = %job.id, error = %err, "scheduled job failed");
            }
            match self.store.mark_ran(&job.id, now) {
                Ok(updated) => {
                    if result.is_ok() {
                        ran.push(updated);
                    }
                }
                Err(err) => {
                    warn!(job = %job.id, error = %err, "failed to record scheduled job run");
                }
            }
        }
        Ok(ran)
    }

    async fn run_job(&self, job: &ScheduledJob) -> Result<(), ControlError> {
        let workspace = self.controller.workspace_root().to_path_buf();
        let title = match job.target {
            ScheduleTarget::AutoKanban => format!("[auto-kanban] {}", job.name),
            _ => format!("[sparky] Schedule: {}", job.name),
        };
        let mut session = match self.controller.create_session(&job.project_id, &title) {
            Ok(s) => s,
            Err(ControlError::ProjectNotFound(_)) if job.project_id.as_str() == "default" => {
                let project = self
                    .controller
                    .ensure_project(job.project_id.as_str(), &workspace)?;
                self.controller.create_session(&project.id, &title)?
            }
            Err(err) => return Err(err),
        };
        match job.target {
            ScheduleTarget::AutoKanban => {
                let _ = self.controller.plan_session(&mut session, &job.prompt)?;
            }
            ScheduleTarget::Thread => {
                let sparky_prompt = format!(
                    "[SPARKY_AUTOMATION] Scheduled job `{}` (cron: `{}`). Execute and report concisely:\n\n{}",
                    job.name, job.cron, job.prompt
                );
                let _outcome = self
                    .controller
                    .run(session, Some(&sparky_prompt), None)
                    .await?;
            }
            _ => {
                return Err(ControlError::Core(agent_core::CoreError::InvalidConfig(
                    "unsupported schedule target".to_owned(),
                )));
            }
        }
        Ok(())
    }

    pub async fn run_loop(&self, poll_interval_ms: u64, mut cancel: watch::Receiver<bool>) {
        let interval = Duration::from_millis(poll_interval_ms.max(500));
        loop {
            if *cancel.borrow() {
                break;
            }
            if let Err(err) = self.run_due_once(Utc::now()).await {
                warn!(error = %err, "scheduled job poll failed");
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

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::control::ControlConfig;
    use agent_core::{HierarchyStore, MockProvider, ToolRegistry};
    use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
    use agent_protocol::ProjectId;
    use agent_swarm::SwarmCoordinator;
    use tokio::sync::broadcast;

    #[tokio::test]
    async fn failing_job_does_not_block_later_jobs_and_waits_for_next_slot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = dir.path().join("ws");
        std::fs::create_dir_all(&workspace).expect("ws");
        let policy =
            PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone())).expect("policy");
        let (event_tx, _rx) = broadcast::channel(64);
        let coordinator = SwarmCoordinator::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(ToolRegistry::new()),
            Arc::new(policy),
            Arc::new(ApprovalBroker::default()),
            event_tx.clone(),
            "mock",
        );
        let controller = Arc::new(MasterController::new(
            HierarchyStore::new(dir.path().join("hierarchy")),
            coordinator,
            event_tx,
            workspace.clone(),
            ControlConfig::new("mock", &workspace).without_gate(),
        ));
        let store = Arc::new(ScheduleStore::new(dir.path().join("schedules.toml")));
        let broken = store
            .add(
                "broken".to_owned(),
                ProjectId::new("missing-project"),
                "* * * * *".to_owned(),
                "noop".to_owned(),
                ScheduleTarget::AutoKanban,
                true,
            )
            .expect("add broken");
        let healthy = store
            .add(
                "healthy".to_owned(),
                ProjectId::new("default"),
                "* * * * *".to_owned(),
                "plan something".to_owned(),
                ScheduleTarget::AutoKanban,
                true,
            )
            .expect("add healthy");

        let runner = ScheduleRunner::new(controller, Arc::clone(&store));
        let now = Utc::now() + chrono::Duration::minutes(2);
        let ran = runner.run_due_once(now).await.expect("poll");

        assert_eq!(ran.len(), 1);
        assert_eq!(ran[0].id, healthy.id);
        let broken_after = store.get(&broken.id).expect("broken job");
        assert_eq!(broken_after.last_run_at, Some(now));
        assert!(broken_after.next_run_at.is_some_and(|next| next > now));
        assert_eq!(runner.run_due_once(now).await.expect("poll").len(), 0);
    }
}
