#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;

use agent_cli::commands::execute_thread;
use agent_cli::{Cli, CliPaths, Commands, ThreadCommands, ThreadForkArgs, ThreadRewindArgs};
use agent_core::{ChatMessage, CheckpointStore, JsonlSessionStore, SessionRecord};
use agent_protocol::{
    HarnessEvent, Project, Session, ThreadId, ThreadInfo, ThreadRole, ThreadSummary, TurnId,
};
use chrono::Utc;
use clap::Parser;
use tempfile::TempDir;

fn run_thread(thread: &ThreadCommands, paths: &CliPaths) -> String {
    let mut out = Vec::new();
    execute_thread(thread, paths, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn run_thread_err(thread: &ThreadCommands, paths: &CliPaths) -> String {
    let mut out = Vec::new();
    execute_thread(thread, paths, &mut out)
        .unwrap_err()
        .to_string()
}

fn seed_flat_thread(
    paths: &CliPaths,
    workspace: &std::path::Path,
) -> (ThreadId, JsonlSessionStore) {
    let sessions = paths.session_store(workspace);
    let thread_id = ThreadId::new("thread-flat-1");
    let now = Utc::now();
    sessions
        .create_thread(ThreadSummary {
            thread_id: thread_id.clone(),
            title: Some("Flat parent title".to_owned()),
            workspace_dir: Some(workspace.to_string_lossy().into_owned()),
            created_at: now,
            updated_at: now,
            turn_count: 0,
        })
        .unwrap();
    sessions
        .append(
            &thread_id,
            &SessionRecord::Message(ChatMessage::user("first prompt")),
        )
        .unwrap();
    sessions
        .append(
            &thread_id,
            &SessionRecord::Message(ChatMessage::assistant("first reply")),
        )
        .unwrap();
    sessions
        .append(
            &thread_id,
            &SessionRecord::Message(ChatMessage::user("second prompt")),
        )
        .unwrap();
    sessions
        .append(
            &thread_id,
            &SessionRecord::Message(ChatMessage::assistant("second reply")),
        )
        .unwrap();
    (thread_id, sessions)
}

fn parse_child_id(output: &str) -> ThreadId {
    let capture = output
        .split(" -> ")
        .nth(1)
        .unwrap_or_else(|| panic!("missing fork arrow in output: {output}"));
    let child = capture
        .split_whitespace()
        .next()
        .unwrap_or_else(|| panic!("missing child id in output: {output}"));
    ThreadId::new(
        child
            .trim_matches(|c: char| c == ' ' || c == '(')
            .to_owned(),
    )
}

#[test]
fn thread_fork_flat_store_through_frame() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();
    let (parent_id, sessions) = seed_flat_thread(&paths, &workspace);
    assert_eq!(sessions.load(&parent_id).unwrap().len(), 5);

    let output = run_thread(
        &ThreadCommands::Fork(ThreadForkArgs {
            thread_id: parent_id.to_string(),
            from_frame: Some("frame-2".to_owned()),
            title: Some("Forked at two".to_owned()),
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(output.contains("Forked thread"), "{output}");
    assert!(output.contains(&parent_id.to_string()), "{output}");
    assert!(output.contains("from frame frame-2"), "{output}");
    assert!(output.contains("Forked at two"), "{output}");

    let child_id = parse_child_id(&output);
    assert_ne!(child_id, parent_id);
    let child_records = sessions.load(&child_id).unwrap();
    assert_eq!(child_records.len(), 3);
    match &child_records[0] {
        SessionRecord::Header(summary) => {
            assert_eq!(summary.thread_id, child_id);
            assert_eq!(summary.title.as_deref(), Some("Forked at two"));
        }
        other => panic!("expected header record, got {other:?}"),
    }
    match &child_records[2] {
        SessionRecord::Message(message) => assert_eq!(message.content, "first reply"),
        other => panic!("expected message record, got {other:?}"),
    }
    assert_eq!(sessions.load(&parent_id).unwrap().len(), 5);

    let full_output = run_thread(
        &ThreadCommands::Fork(ThreadForkArgs {
            thread_id: parent_id.to_string(),
            from_frame: None,
            title: None,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(full_output.contains("from frame end"), "{full_output}");
    let full_child = parse_child_id(&full_output);
    assert_eq!(sessions.load(&full_child).unwrap().len(), 5);
}

#[test]
fn thread_fork_hierarchy_store_through_frame_index() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();
    let store = paths.hierarchy_store();

    let project = Project::new("demo", workspace.to_string_lossy().into_owned());
    store.create_project(&project).unwrap();
    let session = Session::new(project.id.clone(), "workstream");
    store.create_session(&session).unwrap();

    let parent = ThreadInfo::new(
        project.id.clone(),
        session.id.clone(),
        ThreadRole::Master,
        "Hierarchy parent",
    );
    let parent_id = parent.id.clone();
    store.create_thread(&parent).unwrap();
    store
        .append(
            &parent,
            &agent_core::ThreadRecord::Message(ChatMessage::user("alpha prompt")),
        )
        .unwrap();
    store
        .append(
            &parent,
            &agent_core::ThreadRecord::Message(ChatMessage::assistant("alpha reply")),
        )
        .unwrap();
    store
        .append(
            &parent,
            &agent_core::ThreadRecord::Message(ChatMessage::user("beta prompt")),
        )
        .unwrap();
    assert_eq!(store.load_thread(&parent).unwrap().len(), 4);

    let output = run_thread(
        &ThreadCommands::Fork(ThreadForkArgs {
            thread_id: parent_id.to_string(),
            from_frame: Some("1".to_owned()),
            title: Some("Hierarchy fork".to_owned()),
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(output.contains("Forked thread"), "{output}");
    assert!(output.contains("Hierarchy fork"), "{output}");

    let child_id = parse_child_id(&output);
    assert_ne!(child_id, parent_id);
    let threads = store.list_threads(&project.id, &session.id, None).unwrap();
    assert_eq!(threads.len(), 2);
    let child = threads
        .iter()
        .find(|thread| thread.id == child_id)
        .unwrap_or_else(|| panic!("child thread not listed: {threads:?}"));
    assert_eq!(child.parent_thread_id.as_ref(), Some(&parent_id));
    assert_eq!(child.fork_from_frame_id.as_deref(), Some("1"));
    assert_eq!(child.title, "Hierarchy fork");

    let child_records = store.load_thread(child).unwrap();
    assert_eq!(child_records.len(), 3);
    match &child_records[2] {
        agent_core::ThreadRecord::Header(info) => assert_eq!(info.id, child_id),
        other => panic!("expected trailing child header record, got {other:?}"),
    }
    assert_eq!(store.load_thread(&parent).unwrap().len(), 4);
}

#[test]
fn thread_rewind_flat_store_truncates_without_checkpoint() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();
    let (parent_id, sessions) = seed_flat_thread(&paths, &workspace);

    let output = run_thread(
        &ThreadCommands::Rewind(ThreadRewindArgs {
            thread_id: parent_id.to_string(),
            to_frame: "frame-1".to_owned(),
            force: false,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(output.contains("Rewound thread"), "{output}");
    assert!(output.contains(&parent_id.to_string()), "{output}");
    assert!(output.contains("to frame 1"), "{output}");
    assert!(output.contains("restored 0 file(s)"), "{output}");
    assert!(output.contains("truncated 3 frame(s)"), "{output}");
    assert_eq!(sessions.load(&parent_id).unwrap().len(), 2);
}

#[test]
fn thread_rewind_flat_store_with_checkpoint_restores_files() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    fs::write(workspace.join("notes.txt"), "v1").unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();
    let (parent_id, sessions) = seed_flat_thread(&paths, &workspace);

    let canonical = workspace.canonicalize().unwrap();
    CheckpointStore::from_sessions_dir(sessions.root_dir())
        .record(&parent_id, 0, &canonical)
        .unwrap();
    fs::write(workspace.join("notes.txt"), "v2").unwrap();
    fs::write(workspace.join("draft.txt"), "draft").unwrap();

    let output = run_thread(
        &ThreadCommands::Rewind(ThreadRewindArgs {
            thread_id: parent_id.to_string(),
            to_frame: "0".to_owned(),
            force: true,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(output.contains("Rewound thread"), "{output}");
    assert!(output.contains("to frame 0"), "{output}");
    assert!(!output.contains("restored 0 file(s)"), "{output}");
    assert_eq!(
        fs::read_to_string(workspace.join("notes.txt")).unwrap(),
        "v1"
    );
    assert!(!workspace.join("draft.txt").exists());
    assert_eq!(sessions.load(&parent_id).unwrap().len(), 1);
}

#[test]
fn thread_rewind_rejects_active_turn_without_force_and_succeeds_with_force() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();
    let (parent_id, sessions) = seed_flat_thread(&paths, &workspace);
    sessions
        .append(
            &parent_id,
            &SessionRecord::Event(HarnessEvent::TurnStarted {
                thread_id: parent_id.clone(),
                turn_id: TurnId::new_v4(),
                started_at: Utc::now(),
            }),
        )
        .unwrap();
    let before = sessions.load(&parent_id).unwrap().len();
    let err = run_thread_err(
        &ThreadCommands::Rewind(ThreadRewindArgs {
            thread_id: parent_id.to_string(),
            to_frame: "frame-1".to_owned(),
            force: false,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(err.contains("active/incomplete turn"), "{err}");
    assert!(err.contains("--force"), "{err}");
    assert_eq!(sessions.load(&parent_id).unwrap().len(), before);
    let output = run_thread(
        &ThreadCommands::Rewind(ThreadRewindArgs {
            thread_id: parent_id.to_string(),
            to_frame: "frame-1".to_owned(),
            force: true,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(output.contains("Rewound thread"), "{output}");
    assert_eq!(sessions.load(&parent_id).unwrap().len(), 2);
}

#[test]
fn thread_fork_and_rewind_report_missing_thread_and_bad_frame() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();
    let (parent_id, sessions) = seed_flat_thread(&paths, &workspace);

    let fork_err = run_thread_err(
        &ThreadCommands::Fork(ThreadForkArgs {
            thread_id: "missing-thread".to_owned(),
            from_frame: None,
            title: None,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(fork_err.contains("missing-thread"), "{fork_err}");

    let bad_from_frame = run_thread_err(
        &ThreadCommands::Fork(ThreadForkArgs {
            thread_id: parent_id.to_string(),
            from_frame: Some("frame-99".to_owned()),
            title: None,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(bad_from_frame.contains("frame-99"), "{bad_from_frame}");

    let rewind_err = run_thread_err(
        &ThreadCommands::Rewind(ThreadRewindArgs {
            thread_id: "missing-thread".to_owned(),
            to_frame: "0".to_owned(),
            force: false,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(rewind_err.contains("missing-thread"), "{rewind_err}");

    let bad_to_frame = run_thread_err(
        &ThreadCommands::Rewind(ThreadRewindArgs {
            thread_id: parent_id.to_string(),
            to_frame: "not-a-frame".to_owned(),
            force: false,
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(bad_to_frame.contains("not-a-frame"), "{bad_to_frame}");
    assert_eq!(sessions.load(&parent_id).unwrap().len(), 5);
}

#[test]
fn clap_parses_thread_fork_and_rewind() {
    let ws = "/tmp/darkhorse-thread-ws";

    let fork = Cli::try_parse_from([
        "darkhorse",
        "thread",
        "fork",
        "thread-123",
        "--from-frame",
        "frame-2",
        "--title",
        "Fork title",
        "--workspace",
        ws,
    ])
    .unwrap();
    match fork.command {
        Commands::Thread {
            command: ThreadCommands::Fork(args),
        } => {
            assert_eq!(args.thread_id, "thread-123");
            assert_eq!(args.from_frame.as_deref(), Some("frame-2"));
            assert_eq!(args.title.as_deref(), Some("Fork title"));
            assert_eq!(args.workspace, PathBuf::from(ws));
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let rewind = Cli::try_parse_from([
        "darkhorse",
        "thread",
        "rewind",
        "thread-123",
        "--to-frame",
        "3",
        "--force",
        "--workspace",
        ws,
    ])
    .unwrap();
    match rewind.command {
        Commands::Thread {
            command: ThreadCommands::Rewind(args),
        } => {
            assert_eq!(args.thread_id, "thread-123");
            assert_eq!(args.to_frame, "3");
            assert!(args.force);
            assert_eq!(args.workspace, PathBuf::from(ws));
        }
        other => panic!("unexpected command: {other:?}"),
    }
}
