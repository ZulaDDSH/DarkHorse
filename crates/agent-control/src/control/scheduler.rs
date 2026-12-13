use std::sync::Arc;
use std::time::Duration;

use agent_core::ScheduleStore;
use agent_protocol::ScheduledJob;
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

    pub async fn run_due_once(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<ScheduledJob>, ControlError> {
        let due = self.store.due_jobs(now)?;
        let mut ran = Vec::new();
        for job in due {
            let workspace = self.controller.workspace_root().to_path_buf();
            let session = match self.controller.create_session(&job.project_id, &job.name) {
                Ok(s) => s,
                Err(ControlError::ProjectNotFound(_)) => {
                    let project = self
                        .controller
                        .ensure_project(job.project_id.as_str(), &workspace)?;
                    self.controller.create_session(&project.id, &job.name)?
                }
                Err(err) => return Err(err),
            };
            let _outcome = self
                .controller
                .run(session, Some(&job.prompt), None)
                .await?;
            let updated = self.store.mark_ran(&job.id, now)?;
            ran.push(updated);
        }
        Ok(ran)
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
