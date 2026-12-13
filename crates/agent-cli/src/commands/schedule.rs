use std::io::Write;
use std::sync::Arc;

use agent_core::{ProfileManager, ScheduleStore};
use agent_protocol::{ProjectId, ScheduleRunNowParams, ScheduleTarget};
use anyhow::Result;

use crate::cli::{ScheduleCommands, ScheduleTargetArg};
use crate::commands::runtime::build_runtime;
use crate::config::CliPaths;

pub async fn execute_schedule<W: Write>(
    command: &ScheduleCommands,
    profile_override: Option<&str>,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    let profile_mgr = ProfileManager::new(paths.config_dir().to_path_buf());
    let profile = profile_mgr.resolve_profile(profile_override)?;
    let store = Arc::new(ScheduleStore::new(profile.schedules_toml()));

    match command {
        ScheduleCommands::List { project } => {
            let pid = project.as_ref().map(|p| ProjectId::new(p.clone()));
            let jobs = store.list(pid.as_ref())?;
            if jobs.is_empty() {
                writeln!(out, "No scheduled jobs configured.")?;
            } else {
                for job in jobs {
                    let state = if job.enabled { "enabled" } else { "disabled" };
                    writeln!(
                        out,
                        "{}  {}  [{}]  ({})  next={:?}",
                        job.id, job.name, job.cron, state, job.next_run_at
                    )?;
                }
            }
            Ok(())
        }
        ScheduleCommands::Add {
            name,
            cron,
            prompt,
            project,
            target,
        } => {
            let resolved_target = match target {
                ScheduleTargetArg::Thread => ScheduleTarget::Thread,
                ScheduleTargetArg::AutoKanban => ScheduleTarget::AutoKanban,
            };
            let job = store.add(
                name.clone(),
                ProjectId::new(project.clone().unwrap_or_else(|| "default".to_owned())),
                cron.clone(),
                prompt.clone(),
                resolved_target,
                true,
            )?;
            writeln!(
                out,
                "Added schedule `{}` ({}) next={:?}",
                job.name, job.id, job.next_run_at
            )?;
            Ok(())
        }
        ScheduleCommands::Enable { id } => {
            let job = store.set_enabled(id, true)?;
            writeln!(out, "Enabled schedule `{}` ({})", job.name, job.id)?;
            Ok(())
        }
        ScheduleCommands::Disable { id } => {
            let job = store.set_enabled(id, false)?;
            writeln!(out, "Disabled schedule `{}` ({})", job.name, job.id)?;
            Ok(())
        }
        ScheduleCommands::Remove { id } => {
            if store.remove(id)? {
                writeln!(out, "Removed schedule `{id}`")?;
            } else {
                writeln!(out, "Schedule `{id}` not found")?;
            }
            Ok(())
        }
        ScheduleCommands::Run { id, flags } => {
            let runtime = build_runtime(flags, paths, 1).await?;
            let result = runtime
                .schedule_run_now(&ScheduleRunNowParams { id: id.clone() })
                .await?;
            writeln!(
                out,
                "Ran schedule `{}`:\n{}",
                result.job.name, result.output
            )?;
            Ok(())
        }
    }
}
