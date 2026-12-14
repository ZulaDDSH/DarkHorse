use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_protocol::{
    ControlPlanParams, HarnessEvent, ProjectCreateParams, ProjectId, ScheduleAddParams,
    ScheduleListParams, ScheduleRemoveParams, ScheduleRunNowParams, ScheduleRunNowResult,
    ScheduleSetEnabledParams, ScheduleTarget, ScheduledJob, SessionCreateParams,
    ThreadCreateParams, TurnId,
};
use chrono::{DateTime, Utc};
use tokio::sync::watch;
use tracing::warn;

use super::HarnessRuntime;
use crate::error::HarnessError;

impl HarnessRuntime {
    pub fn schedule_list(
        &self,
        params: &ScheduleListParams,
    ) -> Result<Vec<ScheduledJob>, HarnessError> {
        Ok(self.schedules.list(params.project_id.as_ref())?)
    }

    pub fn schedule_add(&self, params: ScheduleAddParams) -> Result<ScheduledJob, HarnessError> {
        let project_id = params
            .project_id
            .unwrap_or_else(|| ProjectId::new("default"));
        Ok(self.schedules.add(
            params.name,
            project_id,
            params.cron,
            params.prompt,
            params.target,
            params.enabled,
        )?)
    }

    pub fn schedule_remove(&self, params: &ScheduleRemoveParams) -> Result<bool, HarnessError> {
        Ok(self.schedules.remove(&params.id)?)
    }

    pub fn schedule_set_enabled(
        &self,
        params: &ScheduleSetEnabledParams,
    ) -> Result<ScheduledJob, HarnessError> {
        Ok(self.schedules.set_enabled(&params.id, params.enabled)?)
    }

    fn resolve_schedule_workspace(
        &self,
        job: &ScheduledJob,
    ) -> Result<(PathBuf, Option<ProjectId>), HarnessError> {
        if job.project_id.as_str() == "default" {
            if let Some(hierarchy) = &self.hierarchy {
                if let Ok(project) = hierarchy.store().load_project(&job.project_id) {
                    return Ok((PathBuf::from(project.workspace_root), Some(project.id)));
                }
            }
            return Ok((self.config.workspace_dir.clone(), None));
        }

        let Some(hierarchy) = &self.hierarchy else {
            return Err(HarnessError::InvalidState(format!(
                "scheduled job `{}` references unknown project `{}` (hierarchy store unavailable)",
                job.id, job.project_id
            )));
        };
        let project = hierarchy
            .store()
            .load_project(&job.project_id)
            .map_err(|_| {
                HarnessError::InvalidState(format!(
                    "scheduled job `{}` references unknown project `{}`",
                    job.id, job.project_id
                ))
            })?;
        Ok((PathBuf::from(project.workspace_root), Some(project.id)))
    }

    pub async fn schedule_run_now(
        &self,
        params: &ScheduleRunNowParams,
    ) -> Result<ScheduleRunNowResult, HarnessError> {
        let job = self.schedules.get(&params.id)?;
        let (workspace, resolved_project_id) = self.resolve_schedule_workspace(&job)?;

        match job.target {
            ScheduleTarget::Thread => {
                let session_id = if let (Some(hierarchy), Some(project_id)) =
                    (&self.hierarchy, resolved_project_id)
                {
                    let session = hierarchy.create_session(SessionCreateParams {
                        project_id,
                        title: format!("[sparky] Schedule: {}", job.name),
                    })?;
                    Some(session.id)
                } else {
                    None
                };

                let thread = self.create_thread(ThreadCreateParams {
                    title: Some(format!("[sparky] Schedule: {}", job.name)),
                    workspace_dir: Some(workspace.to_string_lossy().into_owned()),
                    model: None,
                    session_id,
                })?;
                let sparky_prompt = format!(
                    "[SPARKY_AUTOMATION] Scheduled job `{}` (cron: `{}`). Execute and report concisely:\n\n{}",
                    job.name, job.cron, job.prompt
                );
                let output = self
                    .run_turn(&thread.thread_id, &TurnId::new_v4(), sparky_prompt, None)
                    .await?;
                let updated = self.schedules.mark_ran(&job.id, Utc::now())?;
                Ok(ScheduleRunNowResult {
                    job: updated,
                    thread_id: Some(thread.thread_id),
                    output,
                })
            }
            ScheduleTarget::AutoKanban => {
                let Some(hierarchy) = &self.hierarchy else {
                    return Err(HarnessError::InvalidState(
                        "hierarchy store is required for auto_kanban schedule target".to_owned(),
                    ));
                };
                let project_id = if let Some(pid) = resolved_project_id {
                    pid
                } else {
                    let wanted = workspace.to_string_lossy().into_owned();
                    let existing = hierarchy
                        .store()
                        .list_projects(None)?
                        .into_iter()
                        .find(|p| p.workspace_root == wanted);
                    if let Some(proj) = existing {
                        proj.id
                    } else {
                        let created = hierarchy.create_project(ProjectCreateParams {
                            name: "default".to_owned(),
                            workspace_root: wanted,
                            rules_files: Vec::new(),
                        })?;
                        created.id
                    }
                };
                let session = hierarchy.create_session(SessionCreateParams {
                    project_id,
                    title: format!("[auto-kanban] {}", job.name),
                })?;
                let planned = hierarchy.plan_session(ControlPlanParams {
                    session_id: session.id.clone(),
                    prompt: job.prompt.clone(),
                    max_tasks: None,
                })?;
                let _ = self.event_tx.send(HarnessEvent::SessionUpdated {
                    project_id: session.project_id.clone(),
                    session_id: planned.session_id.clone(),
                    status: agent_protocol::SessionStatus::Planning,
                    task_dag: planned.task_dag.clone(),
                });
                let updated = self.schedules.mark_ran(&job.id, Utc::now())?;
                let output = format!(
                    "Queued Auto Kanban session `{}` with {} tasks",
                    planned.session_id,
                    planned.task_dag.nodes.len()
                );
                Ok(ScheduleRunNowResult {
                    job: updated,
                    thread_id: None,
                    output,
                })
            }
            _ => Err(HarnessError::InvalidState(
                "unsupported schedule target".to_owned(),
            )),
        }
    }

    pub async fn run_due_schedules(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<ScheduledJob>, HarnessError> {
        let due = self.schedules.due_jobs(now)?;
        let mut ran = Vec::new();
        for job in due {
            match self
                .schedule_run_now(&ScheduleRunNowParams { id: job.id.clone() })
                .await
            {
                Ok(res) => ran.push(res.job),
                Err(err) => {
                    warn!(job_id = %job.id, error = %err, "scheduled job execution failed");
                }
            }
        }
        Ok(ran)
    }

    pub fn spawn_schedule_loop(
        self: &Arc<Self>,
        poll_interval_ms: u64,
    ) -> (watch::Sender<bool>, tokio::task::JoinHandle<()>) {
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        let runtime = Arc::clone(self);
        let interval = Duration::from_millis(poll_interval_ms.max(500));
        let handle = tokio::spawn(async move {
            loop {
                if *cancel_rx.borrow() {
                    break;
                }
                if let Err(err) = runtime.run_due_schedules(Utc::now()).await {
                    warn!(error = %err, "scheduled job poll failed");
                }
                tokio::select! {
                    () = tokio::time::sleep(interval) => {}
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            break;
                        }
                    }
                }
            }
        });
        (cancel_tx, handle)
    }
}
