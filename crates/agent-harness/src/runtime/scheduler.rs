use agent_protocol::{
    ProjectId, ScheduleAddParams, ScheduleListParams, ScheduleRemoveParams, ScheduleRunNowParams,
    ScheduleRunNowResult, ScheduleSetEnabledParams, ScheduledJob, ThreadCreateParams, TurnId,
};
use chrono::Utc;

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

    pub async fn schedule_run_now(
        &self,
        params: &ScheduleRunNowParams,
    ) -> Result<ScheduleRunNowResult, HarnessError> {
        let job = self.schedules.get(&params.id)?;
        let thread = self.create_thread(ThreadCreateParams {
            title: Some(format!("[sparky] Schedule: {}", job.name)),
            workspace_dir: Some(self.config.workspace_dir.to_string_lossy().into_owned()),
            model: None,
            session_id: None,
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
}
