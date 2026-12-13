use std::io::Write;
use std::path::Path;

use agent_core::{DEFAULT_MAX_SEARCH_RESULTS, MemoryStore, SaveMemoryRequest};
use agent_protocol::{MemoryEntry, MemoryScope};
use anyhow::{Result, bail};

use crate::cli::{
    MemoryAddArgs, MemoryCommands, MemoryDeleteArgs, MemoryListArgs, MemoryPinArgs,
    MemorySearchArgs,
};
use crate::config::CliPaths;

fn build_store(paths: &CliPaths, workspace: &Path) -> MemoryStore {
    let ws = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf());
    paths.memory_store(&ws)
}

fn scope_label(scope: MemoryScope) -> &'static str {
    scope.as_str()
}

pub fn execute_memory<W: Write>(cmd: &MemoryCommands, paths: &CliPaths, out: &mut W) -> Result<()> {
    match cmd {
        MemoryCommands::List(args) => execute_list(args, paths, out),
        MemoryCommands::Search(args) => execute_search(args, paths, out),
        MemoryCommands::Add(args) => execute_add(args, paths, out),
        MemoryCommands::Pin(args) => execute_pin(args, paths, out, true),
        MemoryCommands::Unpin(args) => execute_pin(args, paths, out, false),
        MemoryCommands::Delete(args) => execute_delete(args, paths, out),
    }
}

fn execute_list<W: Write>(args: &MemoryListArgs, paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = build_store(paths, &args.workspace);
    let entries = store.list_filtered(
        args.scope.map(Into::into),
        args.tag.as_deref(),
        args.pinned_only,
        args.limit,
    )?;
    if entries.is_empty() {
        writeln!(out, "No memory entries.")?;
        return Ok(());
    }
    write_entry_header(out)?;
    for entry in entries {
        write_entry_row(out, &entry)?;
    }
    Ok(())
}

fn execute_search<W: Write>(args: &MemorySearchArgs, paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = build_store(paths, &args.workspace);
    let limit = args.limit.unwrap_or(DEFAULT_MAX_SEARCH_RESULTS);
    let hits = store.search(&args.query, args.scope.map(Into::into), limit)?;
    if hits.is_empty() {
        writeln!(out, "No memory entries matching `{}`.", args.query)?;
        return Ok(());
    }
    writeln!(
        out,
        "{:<38} {:<10} {:<8} TITLE",
        "MEMORY_ID", "SCOPE", "SCORE"
    )?;
    for hit in hits {
        writeln!(
            out,
            "{:<38} {:<10} {:<8.2} {}",
            hit.entry.id,
            scope_label(hit.entry.scope),
            hit.score,
            hit.entry.title
        )?;
    }
    Ok(())
}

fn execute_add<W: Write>(args: &MemoryAddArgs, paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = build_store(paths, &args.workspace);
    let scope: MemoryScope = args.scope.into();
    let mut req = SaveMemoryRequest::new(scope, args.title.clone(), args.content.clone())
        .with_tags(args.tags.clone())
        .with_pinned(args.pinned);
    if let Some(ref id) = args.id {
        req = req.with_id(id.clone());
    }
    let entry = store.save(req)?;
    writeln!(
        out,
        "Saved memory `{}` ({}) in {} scope: {}",
        entry.id,
        entry.title,
        scope_label(entry.scope),
        if entry.pinned { "pinned" } else { "unpinned" }
    )?;
    Ok(())
}

fn execute_pin<W: Write>(
    args: &MemoryPinArgs,
    paths: &CliPaths,
    out: &mut W,
    pinned: bool,
) -> Result<()> {
    let store = build_store(paths, &args.workspace);
    let entry = store.set_pinned(args.scope.map(Into::into), &args.id, pinned)?;
    writeln!(
        out,
        "Set memory `{}` pinned={pinned} in {} scope.",
        entry.id,
        scope_label(entry.scope)
    )?;
    Ok(())
}

fn execute_delete<W: Write>(args: &MemoryDeleteArgs, paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = build_store(paths, &args.workspace);
    let deleted = store.delete(args.scope.map(Into::into), &args.id)?;
    if deleted {
        writeln!(out, "Deleted memory `{}`.", args.id)?;
        Ok(())
    } else {
        bail!("memory entry `{}` not found", args.id)
    }
}

fn write_entry_header<W: Write>(out: &mut W) -> Result<()> {
    writeln!(
        out,
        "{:<38} {:<10} {:<8} TITLE",
        "MEMORY_ID", "SCOPE", "PINNED"
    )?;
    Ok(())
}

fn write_entry_row<W: Write>(out: &mut W, entry: &MemoryEntry) -> Result<()> {
    writeln!(
        out,
        "{:<38} {:<10} {:<8} {}",
        entry.id,
        scope_label(entry.scope),
        if entry.pinned { "yes" } else { "no" },
        entry.title
    )?;
    Ok(())
}
