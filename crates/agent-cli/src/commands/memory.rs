use std::io::Write;
use std::path::Path;
use std::str::FromStr;

use agent_core::{MemoryStore, project_memory_dir};
use agent_protocol::{CommitmentAction, MemoryAskParams, ProjectId};
use anyhow::{Result, bail};

use crate::cli::MemoryCommands;
use crate::commands::runtime::build_runtime;
use crate::config::CliPaths;

#[allow(clippy::too_many_lines)]
pub async fn execute_memory<W: Write>(
    cmd: &MemoryCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    match cmd {
        MemoryCommands::Ask {
            question,
            project,
            limit,
            flags,
        } => {
            let project_id = parse_project_id(project.as_deref())?;
            let runtime = build_runtime(flags, paths, 1).await?;
            let result = runtime
                .memory_ask(&MemoryAskParams {
                    question: question.clone(),
                    project_id,
                    limit: *limit,
                })
                .await?;
            writeln!(out, "{}", result.answer)?;
            if !result.citations.is_empty() {
                writeln!(out, "\nCitations:")?;
                for c in result.citations {
                    let date = c.created_at.format("%Y-%m-%d");
                    let proj = c.project_name.as_deref().unwrap_or("global");
                    writeln!(out, "  - [{} | {} | {}] ({proj})", c.note_id, c.title, date)?;
                }
            }
            Ok(())
        }
        MemoryCommands::Organize {
            apply,
            undo,
            project,
            workspace,
        } => {
            let project_id = parse_project_id(project.as_deref())?;
            let store = resolve_cli_memory_store(workspace, project_id.as_ref(), paths)?;
            if let Some(snapshot_id) = undo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let restored = store.organize_undo(snapshot_id)?;
                writeln!(
                    out,
                    "Reverted {restored} note(s) from snapshot `{snapshot_id}`."
                )?;
                return Ok(());
            }
            let hierarchy = paths.hierarchy_store();
            let suggestions = store.organize_plan(Some(&hierarchy), project_id.as_ref())?;
            if suggestions.is_empty() {
                writeln!(out, "All notes are already organized.")?;
                return Ok(());
            }
            for s in &suggestions {
                writeln!(out, "- {} ({}): {}", s.note_id, s.title, s.reason)?;
            }
            if *apply {
                let snap = store.organize_apply(&suggestions)?;
                writeln!(
                    out,
                    "Applied {} update(s). Undo snapshot: {}",
                    snap.affected_notes, snap.snapshot_id
                )?;
            } else {
                writeln!(
                    out,
                    "\nDry-run only ({} suggestion(s)). Re-run with --apply to write changes.",
                    suggestions.len()
                )?;
            }
            Ok(())
        }
        MemoryCommands::Commitments {
            project,
            done,
            snooze,
            snooze_days,
            include_snoozed,
            workspace,
        } => {
            if done.is_some() && snooze.is_some() {
                bail!("pass either --done <id> or --snooze <id>, not both");
            }
            let project_id = parse_project_id(project.as_deref())?;
            let store = resolve_cli_memory_store(workspace, project_id.as_ref(), paths)?;

            if let Some(id) = done.as_deref() {
                let updated = store.commitments_update(id, CommitmentAction::Done, *snooze_days)?;
                writeln!(
                    out,
                    "Marked commitment `{}` as done: {}",
                    updated.id, updated.text
                )?;
                return Ok(());
            }
            if let Some(id) = snooze.as_deref() {
                let updated =
                    store.commitments_update(id, CommitmentAction::Snooze, *snooze_days)?;
                writeln!(
                    out,
                    "Snoozed commitment `{}` for {} day(s): {}",
                    updated.id, snooze_days, updated.text
                )?;
                return Ok(());
            }

            let list = store.commitments_list(project_id.as_ref(), None, *include_snoozed)?;
            if list.is_empty() {
                writeln!(out, "No open commitments.")?;
                return Ok(());
            }
            writeln!(out, "{:<18} {:<10} {:<16} TEXT", "ID", "STATUS", "NOTE")?;
            for item in list {
                writeln!(
                    out,
                    "{:<18} {:<10} {:<16} {}",
                    item.id,
                    item.status.as_str(),
                    item.note_id,
                    item.text
                )?;
            }
            Ok(())
        }
    }
}

fn parse_project_id(raw: Option<&str>) -> Result<Option<ProjectId>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(value) => Ok(Some(ProjectId::from_str(value)?)),
        None => Ok(None),
    }
}

fn resolve_cli_memory_store(
    workspace: &Path,
    project_id: Option<&ProjectId>,
    paths: &CliPaths,
) -> Result<MemoryStore> {
    let global = agent_core::default_global_memory_dir();
    if let Some(pid) = project_id {
        let project = paths.hierarchy_store().load_project(pid)?;
        return Ok(MemoryStore::new(
            global,
            Some(project_memory_dir(Path::new(&project.workspace_root))),
        ));
    }
    let resolved_ws = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf());
    Ok(MemoryStore::new(
        global,
        Some(project_memory_dir(&resolved_ws)),
    ))
}
