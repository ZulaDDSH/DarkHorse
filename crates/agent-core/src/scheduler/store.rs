use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agent_protocol::{ProjectId, ScheduleTarget, ScheduledJob};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;
use crate::scheduler::CronSchedule;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SchedulesFile {
    #[serde(default)]
    jobs: Vec<ScheduledJob>,
}

#[derive(Debug)]
pub struct ScheduleStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl ScheduleStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self, project_id: Option<&ProjectId>) -> Result<Vec<ScheduledJob>, CoreError> {
        let _guard = self.lock_store()?;
        let mut jobs = self.read_jobs()?;
        if let Some(pid) = project_id {
            jobs.retain(|j| &j.project_id == pid);
        }
        jobs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(jobs)
    }

    pub fn get(&self, id: &str) -> Result<ScheduledJob, CoreError> {
        let _guard = self.lock_store()?;
        let jobs = self.read_jobs()?;
        jobs.into_iter()
            .find(|j| j.id == id)
            .ok_or_else(|| CoreError::InvalidConfig(format!("scheduled job `{id}` not found")))
    }

    pub fn add(
        &self,
        name: String,
        project_id: ProjectId,
        cron: String,
        prompt: String,
        target: ScheduleTarget,
        enabled: bool,
    ) -> Result<ScheduledJob, CoreError> {
        let schedule = CronSchedule::parse(&cron)?;
        let now = Utc::now();
        let next_run_at = if enabled {
            schedule.next_fire_after(now)
        } else {
            None
        };
        let job = ScheduledJob {
            id: format!("job-{}", Uuid::new_v4()),
            name,
            project_id,
            cron,
            prompt,
            target,
            enabled,
            last_run_at: None,
            next_run_at,
        };
        let _guard = self.lock_store()?;
        let mut jobs = self.read_jobs()?;
        jobs.push(job.clone());
        self.write_jobs(&jobs)?;
        Ok(job)
    }

    pub fn remove(&self, id: &str) -> Result<bool, CoreError> {
        let _guard = self.lock_store()?;
        let mut jobs = self.read_jobs()?;
        let before = jobs.len();
        jobs.retain(|j| j.id != id);
        if jobs.len() == before {
            return Ok(false);
        }
        self.write_jobs(&jobs)?;
        Ok(true)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<ScheduledJob, CoreError> {
        let _guard = self.lock_store()?;
        let mut jobs = self.read_jobs()?;
        let job = jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or_else(|| CoreError::InvalidConfig(format!("scheduled job `{id}` not found")))?;
        job.enabled = enabled;
        job.next_run_at = if enabled {
            CronSchedule::parse(&job.cron)?.next_fire_after(Utc::now())
        } else {
            None
        };
        let updated = job.clone();
        self.write_jobs(&jobs)?;
        Ok(updated)
    }

    pub fn due_jobs(&self, now: DateTime<Utc>) -> Result<Vec<ScheduledJob>, CoreError> {
        let _guard = self.lock_store()?;
        let jobs = self.read_jobs()?;
        Ok(jobs
            .into_iter()
            .filter(|j| j.enabled && j.next_run_at.is_some_and(|next| next <= now))
            .collect())
    }

    pub fn mark_ran(&self, id: &str, ran_at: DateTime<Utc>) -> Result<ScheduledJob, CoreError> {
        let _guard = self.lock_store()?;
        let mut jobs = self.read_jobs()?;
        let job = jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or_else(|| CoreError::InvalidConfig(format!("scheduled job `{id}` not found")))?;
        job.last_run_at = Some(ran_at);
        job.next_run_at = if job.enabled {
            CronSchedule::parse(&job.cron)?.next_fire_after(ran_at)
        } else {
            None
        };
        let updated = job.clone();
        self.write_jobs(&jobs)?;
        Ok(updated)
    }

    fn lock_store(&self) -> Result<std::sync::MutexGuard<'_, ()>, CoreError> {
        self.lock
            .lock()
            .map_err(|_| CoreError::InvalidConfig("schedule store lock poisoned".to_owned()))
    }

    fn read_jobs(&self) -> Result<Vec<ScheduledJob>, CoreError> {
        if !self.path.is_file() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&self.path)?;
        let parsed: SchedulesFile = toml::from_str(&raw).map_err(|err| {
            CoreError::InvalidConfig(format!("failed to parse `{}`: {err}", self.path.display()))
        })?;
        Ok(parsed.jobs)
    }

    fn write_jobs(&self, jobs: &[ScheduledJob]) -> Result<(), CoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(&SchedulesFile {
            jobs: jobs.to_vec(),
        })
        .map_err(|err| {
            CoreError::InvalidConfig(format!("failed to serialize schedules.toml: {err}"))
        })?;
        let tmp = self.path.with_extension("toml.tmp");
        fs::write(&tmp, body)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}
