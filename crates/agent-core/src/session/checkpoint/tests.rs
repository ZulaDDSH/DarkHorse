use std::fs;
use std::path::Path;
use std::process::Command;

use agent_protocol::{CheckpointStorageKind, ThreadId, ThreadSummary};
use chrono::Utc;
use tempfile::tempdir;

use crate::error::CoreError;
use crate::provider::ChatMessage;
use crate::session::JsonlSessionStore;
use crate::session::SessionRecord;
use crate::session::checkpoint::CheckpointStore;

fn seed_thread(sessions: &JsonlSessionStore, workspace: &Path) -> ThreadId {
    let tid = ThreadId::new_v4();
    let now = Utc::now();
    sessions
        .create_thread(ThreadSummary {
            thread_id: tid.clone(),
            title: Some("checkpoint-test".to_owned()),
            workspace_dir: Some(workspace.to_string_lossy().into_owned()),
            created_at: now,
            updated_at: now,
            turn_count: 0,
        })
        .expect("create thread");
    tid
}

#[test]
fn non_git_checkpoint_records_rewinds_and_enforces_force_flag() {
    let dir = tempdir().expect("tempdir");
    let ws = dir.path().join("workspace");
    fs::create_dir_all(&ws).expect("create ws");
    fs::write(ws.join("main.txt"), "v1").expect("write v1");

    let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
    let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
    let tid = seed_thread(&sessions, &ws);

    let info = checkpoints.record(&tid, 0, &ws).expect("record checkpoint");
    assert_eq!(info.storage_kind, CheckpointStorageKind::FileBackup);
    assert_eq!(info.file_count, 1);

    sessions
        .append(&tid, &SessionRecord::Message(ChatMessage::user("edit")))
        .expect("append user");
    sessions
        .append(
            &tid,
            &SessionRecord::Message(ChatMessage::assistant("done")),
        )
        .expect("append assistant");
    fs::write(ws.join("main.txt"), "v2").expect("mutate file");
    fs::write(ws.join("untracked.txt"), "local draft").expect("create untracked");

    let err = checkpoints
        .rewind(&sessions, &tid, 0, false)
        .expect_err("must refuse dirty untracked conflict");
    assert!(matches!(err, CoreError::DirtyWorkspaceConflict { .. }));
    assert_eq!(fs::read_to_string(ws.join("main.txt")).expect("read"), "v2");

    let outcome = checkpoints
        .rewind(&sessions, &tid, 0, true)
        .expect("force rewind");
    assert_eq!(outcome.frame_id, 0);
    assert_eq!(outcome.truncated_frames, 2);
    assert!(outcome.restored_files >= 1);
    assert_eq!(fs::read_to_string(ws.join("main.txt")).expect("read"), "v1");
    assert!(!ws.join("untracked.txt").exists());
    assert_eq!(sessions.load(&tid).expect("load").len(), 1);
}

#[test]
fn git_checkpoint_records_rewinds_and_refuses_untracked_without_force() {
    let dir = tempdir().expect("tempdir");
    let ws = dir.path().join("repo");
    fs::create_dir_all(&ws).expect("create repo dir");

    let init = Command::new("git")
        .arg("-C")
        .arg(&ws)
        .arg("init")
        .output()
        .expect("git init");
    assert!(init.status.success());

    fs::write(ws.join("app.rs"), "fn main() { println!(\"v1\"); }\n").expect("write v1");
    let add = Command::new("git")
        .arg("-C")
        .arg(&ws)
        .args(["add", "app.rs"])
        .output()
        .expect("git add");
    assert!(add.status.success());

    let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
    let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
    let tid = seed_thread(&sessions, &ws);

    let info = checkpoints
        .record(&tid, 0, &ws)
        .expect("record git checkpoint");
    assert_eq!(info.storage_kind, CheckpointStorageKind::GitTree);
    assert_eq!(info.file_count, 1);

    sessions
        .append(&tid, &SessionRecord::Message(ChatMessage::user("change")))
        .expect("append user");
    fs::write(ws.join("app.rs"), "fn main() { println!(\"v2\"); }\n").expect("write v2");
    fs::write(ws.join("scratch.txt"), "untracked").expect("write scratch");

    let conflict = checkpoints
        .rewind(&sessions, &tid, 0, false)
        .expect_err("must reject untracked file when force=false");
    assert!(matches!(conflict, CoreError::DirtyWorkspaceConflict { .. }));

    let outcome = checkpoints
        .rewind(&sessions, &tid, 0, true)
        .expect("force rewind git");
    assert_eq!(outcome.truncated_frames, 1);
    assert_eq!(
        fs::read_to_string(ws.join("app.rs")).expect("read app.rs"),
        "fn main() { println!(\"v1\"); }\n"
    );
    assert!(!ws.join("scratch.txt").exists());
    assert_eq!(sessions.load(&tid).expect("load").len(), 1);
}
