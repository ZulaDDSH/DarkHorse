use std::io::Write;
use std::path::PathBuf;

use agent_core::{
    CheckpointStore, JsonlSessionStore, SessionRecord, scan_records_for_incomplete_turn,
};
use agent_harness::HierarchyService;
use agent_protocol::{SessionId, ThreadId, ThreadInfo};
use anyhow::{Result, bail};

use crate::cli::{ThreadCommands, ThreadForkArgs, ThreadRewindArgs};
use crate::config::CliPaths;

pub fn execute_thread<W: Write>(cmd: &ThreadCommands, paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = paths.hierarchy_store();
    match cmd {
        ThreadCommands::List { session_id, limit } => {
            let session = find_session(paths, &SessionId::new(session_id.clone()))?;
            let threads = store.list_threads(&session.project_id, &session.id, *limit)?;
            if threads.is_empty() {
                writeln!(out, "No threads in session {}.", session.id)?;
                return Ok(());
            }
            writeln!(
                out,
                "{:<38} {:<8} {:<8} TITLE",
                "THREAD_ID", "ROLE", "TURNS"
            )?;
            for thread in threads {
                writeln!(
                    out,
                    "{:<38} {:<8} {:<8} {}",
                    thread.id,
                    thread.role.as_str(),
                    thread.turn_count,
                    thread.title
                )?;
            }
            Ok(())
        }
        ThreadCommands::Fork(args) => execute_fork(args, paths, out),
        ThreadCommands::Rewind(args) => execute_rewind(args, paths, out),
    }
}

fn execute_fork<W: Write>(args: &ThreadForkArgs, paths: &CliPaths, out: &mut W) -> Result<()> {
    let parent_id = ThreadId::new(args.thread_id.clone());
    let service = HierarchyService::new(paths.hierarchy_store());
    if service.thread_info(&parent_id).is_ok() {
        let (child, copied) = service.fork_thread(
            &parent_id,
            ThreadId::new_v4(),
            args.from_frame.clone(),
            args.title.clone(),
        )?;
        writeln!(
            out,
            "Forked thread {} -> {} (copied {} frame(s) from frame {}): {}",
            parent_id,
            child.id,
            copied,
            child.fork_from_frame_id.as_deref().unwrap_or("end"),
            child.title
        )?;
        return Ok(());
    }
    let workspace = canonical_workspace(&args.workspace);
    let sessions = paths.session_store(&workspace);
    let result = sessions.fork_thread(
        &parent_id,
        ThreadId::new_v4(),
        args.from_frame.as_deref(),
        args.title.clone(),
    )?;
    writeln!(
        out,
        "Forked thread {} -> {} (copied {} frame(s) from frame {}): {}",
        parent_id,
        result.summary.thread_id,
        result.copied_frames,
        args.from_frame.as_deref().unwrap_or("end"),
        result.summary.title.as_deref().unwrap_or("<untitled>")
    )?;
    Ok(())
}

fn execute_rewind<W: Write>(args: &ThreadRewindArgs, paths: &CliPaths, out: &mut W) -> Result<()> {
    let thread_id = ThreadId::new(args.thread_id.clone());
    let frame_id = parse_frame(&args.to_frame)?;
    let workspace = canonical_workspace(&args.workspace);
    let flat_sessions = paths.session_store(&workspace);
    if let Ok(info) = find_thread(paths, &thread_id) {
        let file = paths.hierarchy_store().thread_path(&info);
        let parent = file
            .parent()
            .ok_or_else(|| anyhow::anyhow!("thread file has no parent directory"))?
            .to_path_buf();
        let sessions = JsonlSessionStore::new(parent);
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        return rewind_with(
            &checkpoints,
            &sessions,
            &thread_id,
            frame_id,
            args.force,
            out,
        );
    }
    let checkpoints = CheckpointStore::from_sessions_dir(flat_sessions.root_dir());
    if flat_sessions.thread_path(&thread_id).is_file() {
        return rewind_with(
            &checkpoints,
            &flat_sessions,
            &thread_id,
            frame_id,
            args.force,
            out,
        );
    }
    bail!("thread `{thread_id}` not found")
}

fn rewind_with<W: Write>(
    checkpoints: &CheckpointStore,
    sessions: &JsonlSessionStore,
    thread_id: &ThreadId,
    frame_id: u64,
    force: bool,
    out: &mut W,
) -> Result<()> {
    ensure_no_active_turn_before_rewind(sessions, thread_id, force)?;
    if checkpoints.get(thread_id, frame_id)?.is_some() {
        let outcome = checkpoints.rewind(sessions, thread_id, frame_id, force)?;
        writeln!(
            out,
            "Rewound thread {} to frame {}: restored {} file(s), truncated {} frame(s).",
            outcome.thread_id, outcome.frame_id, outcome.restored_files, outcome.truncated_frames
        )?;
    } else {
        let truncated = sessions.truncate_after_frame(thread_id, frame_id)?;
        writeln!(
            out,
            "Rewound thread {thread_id} to frame {frame_id}: restored 0 file(s), truncated {truncated} frame(s)."
        )?;
    }
    Ok(())
}

fn ensure_no_active_turn_before_rewind(
    sessions: &JsonlSessionStore,
    thread_id: &ThreadId,
    force: bool,
) -> Result<()> {
    if force {
        return Ok(());
    }
    let records = load_records_for_rewind(sessions, thread_id)?;
    if let Some(scan) = scan_records_for_incomplete_turn(thread_id, &records) {
        bail!(
            "refusing to rewind thread `{thread_id}`: thread has an active/incomplete turn `{}`; stop the live harness or pass `--force` to rewind anyway",
            scan.turn_id
        );
    }
    Ok(())
}

fn load_records_for_rewind(
    sessions: &JsonlSessionStore,
    thread_id: &ThreadId,
) -> Result<Vec<SessionRecord>> {
    if let Ok(records) = sessions.load(thread_id) {
        return Ok(records);
    }
    let path = sessions.thread_path(thread_id);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path)?;
    let mut records = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<SessionRecord>(trimmed) {
            Ok(record) => records.push(record),
            Err(_) => {
                if let Ok(thread_records) =
                    agent_core::HierarchyStore::new(path.parent().map_or_else(
                        || std::path::PathBuf::from("."),
                        std::path::Path::to_path_buf,
                    ))
                    .load_thread_from_path_pub(&path)
                {
                    for rec in thread_records {
                        match rec {
                            agent_core::ThreadRecord::Header(info) => {
                                records.push(SessionRecord::Header(
                                    agent_protocol::ThreadSummary {
                                        thread_id: info.id.clone(),
                                        title: Some(info.title.clone()),
                                        workspace_dir: None,
                                        created_at: info.created_at,
                                        updated_at: info.updated_at,
                                        turn_count: info.turn_count,
                                    },
                                ));
                            }
                            agent_core::ThreadRecord::Message(msg) => {
                                records.push(SessionRecord::Message(msg));
                            }
                            agent_core::ThreadRecord::Event(ev) => {
                                records.push(SessionRecord::Event(ev));
                            }
                            _ => {}
                        }
                    }
                    break;
                }
            }
        }
    }
    Ok(records)
}

fn parse_frame(raw: &str) -> Result<u64> {
    let trimmed = raw.trim();
    let numeric = trimmed.strip_prefix("frame-").unwrap_or(trimmed);
    numeric.parse::<u64>().map_err(|_| {
        anyhow::anyhow!("invalid frame id `{raw}`; expected a frame index or `frame-<index>`")
    })
}

fn canonical_workspace(workspace: &std::path::Path) -> PathBuf {
    workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf())
}

fn find_thread(paths: &CliPaths, thread_id: &ThreadId) -> Result<ThreadInfo> {
    let store = paths.hierarchy_store();
    for project in store.list_projects(None)? {
        for session in store.list_sessions(&project.id, None)? {
            let threads = store.list_threads(&project.id, &session.id, None)?;
            if let Some(found) = threads.into_iter().find(|t| &t.id == thread_id) {
                return Ok(found);
            }
        }
    }
    bail!("thread `{thread_id}` not found in hierarchy store")
}

fn find_session(paths: &CliPaths, session_id: &SessionId) -> Result<agent_protocol::Session> {
    let store = paths.hierarchy_store();
    for project in store.list_projects(None)? {
        if let Ok(session) = store.load_session(&project.id, session_id) {
            return Ok(session);
        }
    }
    bail!("session {session_id} not found; run `darkhorse session create` first")
}
