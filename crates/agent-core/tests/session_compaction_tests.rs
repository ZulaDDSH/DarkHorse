#![forbid(unsafe_code)]

use std::fs::{self, OpenOptions};
use std::io::Write as _;

use agent_core::session::{CheckpointStore, CompactionRecord};
use agent_core::{ChatMessage, CoreError, JsonlSessionStore, SessionRecord};
use agent_protocol::{HarnessEvent, ThreadId, ThreadSummary, TurnId};
use chrono::Utc;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn summary_for(thread_id: &ThreadId) -> ThreadSummary {
    let now = Utc::now();
    ThreadSummary {
        thread_id: thread_id.clone(),
        title: Some("Compaction".to_owned()),
        workspace_dir: None,
        created_at: now,
        updated_at: now,
        turn_count: 0,
    }
}

fn seed_thread(
    store: &JsonlSessionStore,
    thread_id: &ThreadId,
    pairs: usize,
) -> Result<(), CoreError> {
    store.create_thread(summary_for(thread_id))?;
    for idx in 0..pairs {
        let question = ChatMessage::user(format!("question {idx}"));
        let answer = ChatMessage::assistant(format!("answer {idx}"));
        store.append(thread_id, &SessionRecord::Message(question))?;
        store.append(thread_id, &SessionRecord::Message(answer))?;
    }
    Ok(())
}

fn texts(records: &[SessionRecord]) -> Vec<&str> {
    records
        .iter()
        .filter_map(|rec| {
            let SessionRecord::Message(msg) = rec else {
                return None;
            };
            Some(msg.content.as_str())
        })
        .collect()
}

fn turn_completed(thread_id: &ThreadId) -> SessionRecord {
    SessionRecord::Event(HarnessEvent::TurnCompleted {
        thread_id: thread_id.clone(),
        turn_id: TurnId::new_v4(),
        completed_at: Utc::now(),
    })
}

#[test]
fn compaction_replays_compacted_view_and_keeps_history() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 2)?;
    store.append(&thread_id, &turn_completed(&thread_id))?;
    let before = store.load_full_history(&thread_id)?;

    let compacted = [ChatMessage::user("summary"), ChatMessage::assistant("kept")];
    store.append_compaction(&thread_id, &compacted, Some("summary".to_owned()))?;

    let view = store.load(&thread_id)?;
    assert_eq!(texts(&view), ["summary", "kept"]);
    assert_eq!(view.len(), 3);
    assert!(
        view.iter()
            .all(|rec| !matches!(rec, SessionRecord::Event(_)))
    );

    let full = store.load_full_history(&thread_id)?;
    assert_eq!(full.len(), before.len() + 1);
    assert_eq!(&full[..before.len()], before.as_slice());
    Ok(())
}

#[test]
fn records_written_after_compaction_follow_the_compacted_view() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 1)?;

    let compacted = [ChatMessage::user("summary")];
    store.append_compaction(&thread_id, &compacted, None)?;
    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("after")),
    )?;
    store.append(&thread_id, &turn_completed(&thread_id))?;

    let view = store.load(&thread_id)?;
    assert_eq!(texts(&view), ["summary", "after"]);
    assert!(
        view.iter()
            .any(|rec| matches!(rec, SessionRecord::Event(_)))
    );
    Ok(())
}

#[test]
fn repeated_compaction_replays_latest_and_only_appends() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 3)?;
    let path = store.thread_path(&thread_id);

    store.append_compaction(&thread_id, &[ChatMessage::user("first summary")], None)?;
    let after_first = fs::read(&path)?;
    store.append_compaction(&thread_id, &[ChatMessage::user("second summary")], None)?;
    let after_second = fs::read(&path)?;

    assert!(after_second.starts_with(&after_first));
    assert!(after_second.len() > after_first.len());

    let view = store.load(&thread_id)?;
    assert_eq!(texts(&view), ["second summary"]);

    let full = store.load_full_history(&thread_id)?;
    let compactions = full
        .iter()
        .filter(|rec| matches!(rec, SessionRecord::Compaction(_)))
        .count();
    assert_eq!(compactions, 2);
    assert_eq!(texts(&full).len(), 6);
    Ok(())
}

#[test]
fn logs_without_compaction_records_load_unchanged() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let thread_id = ThreadId::new_v4();
    let records = [
        SessionRecord::Header(summary_for(&thread_id)),
        SessionRecord::Message(ChatMessage::user("legacy one")),
        SessionRecord::Message(ChatMessage::assistant("legacy two")),
    ];
    let mut text = String::new();
    for entry in &records {
        text.push_str(&serde_json::to_string(entry)?);
        text.push('\n');
    }
    fs::write(store.thread_path(&thread_id), text)?;

    let loaded = store.load(&thread_id)?;
    assert_eq!(loaded.len(), 3);
    assert_eq!(texts(&loaded), ["legacy one", "legacy two"]);
    let (header, _) = store.resume_thread(&thread_id)?;
    assert_eq!(header.thread_id, thread_id);
    Ok(())
}

#[test]
fn torn_compaction_tail_is_dropped_and_history_survives() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 2)?;
    let before_view = store.load(&thread_id)?;
    let before_full = store.load_full_history(&thread_id)?;

    let record = CompactionRecord {
        messages: vec![ChatMessage::user("cut short")],
        summary: None,
        source_frames: Vec::new(),
    };
    let line = serde_json::to_string(&SessionRecord::Compaction(record))?;
    let path = store.thread_path(&thread_id);
    let mut file = OpenOptions::new().append(true).open(&path)?;
    file.write_all(&line.as_bytes()[..line.len() / 2])?;
    drop(file);

    assert_eq!(store.load(&thread_id)?, before_view);
    assert_eq!(store.load_full_history(&thread_id)?, before_full);

    let next = SessionRecord::Message(ChatMessage::user("after crash"));
    store.append(&thread_id, &next)?;
    let view = store.load(&thread_id)?;
    assert_eq!(
        texts(&view),
        [
            "question 0",
            "answer 0",
            "question 1",
            "answer 1",
            "after crash"
        ]
    );
    let raw = fs::read_to_string(&path)?;
    assert!(!raw.contains("cut short"));
    Ok(())
}

#[test]
fn complete_compaction_without_newline_is_kept_and_appends_cleanly() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 1)?;

    let record = CompactionRecord {
        messages: vec![ChatMessage::user("complete")],
        summary: None,
        source_frames: Vec::new(),
    };
    let line = serde_json::to_string(&SessionRecord::Compaction(record))?;
    let mut file = OpenOptions::new()
        .append(true)
        .open(store.thread_path(&thread_id))?;
    file.write_all(line.as_bytes())?;
    drop(file);

    let view = store.load(&thread_id)?;
    assert_eq!(texts(&view), ["complete"]);

    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("next")),
    )?;
    let view = store.load(&thread_id)?;
    assert_eq!(texts(&view), ["complete", "next"]);
    Ok(())
}

#[test]
fn resume_and_fork_see_the_compacted_view_with_full_history_on_disk() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let parent = ThreadId::new_v4();
    store.create_thread(summary_for(&parent))?;
    store.append(
        &parent,
        &SessionRecord::Message(ChatMessage::user("question")),
    )?;
    store.append(&parent, &turn_completed(&parent))?;
    store.append_compaction(&parent, &[ChatMessage::user("summary")], None)?;
    store.append(&parent, &turn_completed(&parent))?;

    let (header, records) = store.resume_thread(&parent)?;
    assert_eq!(header.thread_id, parent);
    assert_eq!(texts(&records), ["summary"]);

    let child = ThreadId::new_v4();
    let fork = store.fork_thread(&parent, child.clone(), None, None)?;
    assert_eq!(fork.summary.turn_count, 2);

    let child_view = store.load(&child)?;
    assert_eq!(texts(&child_view), ["summary"]);
    let child_full = store.load_full_history(&child)?;
    let parent_full = store.load_full_history(&parent)?;
    assert_eq!(child_full.len(), parent_full.len());
    Ok(())
}

#[test]
fn fork_from_a_frame_uses_raw_frames_after_compaction() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let parent = ThreadId::new_v4();
    seed_thread(&store, &parent, 2)?;
    let summary = ChatMessage::system("Summary of earlier turns");
    let kept = ChatMessage::assistant("answer 1");
    store.append_compaction(&parent, &[summary.clone(), kept.clone()], None)?;
    let after = ChatMessage::user("after");
    store.append(&parent, &SessionRecord::Message(after.clone()))?;

    let framed = store.load_with_frames(&parent)?;
    let frame_of = |wanted: &ChatMessage| {
        framed
            .iter()
            .find(|(_, rec)| matches!(rec, SessionRecord::Message(msg) if msg == wanted))
            .map(|(frame, _)| *frame)
    };
    let kept_frame = frame_of(&kept).ok_or_else(|| std::io::Error::other("kept frame"))?;
    let summary_frame = frame_of(&summary).ok_or_else(|| std::io::Error::other("summary frame"))?;
    let after_frame = frame_of(&after).ok_or_else(|| std::io::Error::other("after frame"))?;
    assert_eq!(kept_frame, 4);
    assert_eq!(summary_frame, 5);
    assert_eq!(after_frame, 6);

    let from_kept = ThreadId::new_v4();
    let fork = store.fork_thread(
        &parent,
        from_kept.clone(),
        Some(&kept_frame.to_string()),
        None,
    )?;
    assert_eq!(fork.copied_frames, 5);
    assert_eq!(
        texts(&store.load(&from_kept)?),
        ["question 0", "answer 0", "question 1", "answer 1"]
    );

    let from_summary = ThreadId::new_v4();
    store.fork_thread(
        &parent,
        from_summary.clone(),
        Some(&format!("frame-{summary_frame}")),
        None,
    )?;
    assert_eq!(
        texts(&store.load(&from_summary)?),
        ["Summary of earlier turns", "answer 1"]
    );

    let from_after = ThreadId::new_v4();
    store.fork_thread(
        &parent,
        from_after.clone(),
        Some(&after_frame.to_string()),
        None,
    )?;
    assert_eq!(
        texts(&store.load(&from_after)?),
        ["Summary of earlier turns", "answer 1", "after"]
    );

    let whole = ThreadId::new_v4();
    store.fork_thread(&parent, whole.clone(), None, None)?;
    assert_eq!(
        texts(&store.load(&whole)?),
        ["Summary of earlier turns", "answer 1", "after"]
    );
    Ok(())
}

#[test]
fn repeated_compaction_keeps_raw_source_frames() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 2)?;
    let kept = ChatMessage::assistant("answer 1");
    store.append_compaction(
        &thread_id,
        &[ChatMessage::system("First summary"), kept.clone()],
        None,
    )?;
    let after = ChatMessage::user("after");
    store.append(&thread_id, &SessionRecord::Message(after.clone()))?;
    store.append_compaction(
        &thread_id,
        &[
            ChatMessage::system("Second summary"),
            kept.clone(),
            after.clone(),
        ],
        None,
    )?;

    let framed = store.load_with_frames(&thread_id)?;
    let message_frames: Vec<u64> = framed
        .iter()
        .filter_map(|(frame, rec)| match rec {
            SessionRecord::Message(_) => Some(*frame),
            _ => None,
        })
        .collect();
    assert_eq!(message_frames, [7, 4, 6]);
    assert_eq!(
        texts(&store.load(&thread_id)?),
        ["Second summary", "answer 1", "after"]
    );

    let child = ThreadId::new_v4();
    store.fork_thread(&thread_id, child.clone(), Some("4"), None)?;
    assert_eq!(
        texts(&store.load(&child)?),
        ["question 0", "answer 0", "question 1", "answer 1"]
    );
    Ok(())
}

#[test]
fn rewind_to_a_preserved_frame_restores_full_history() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().join("sessions"));
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(&workspace)?;
    fs::write(workspace.join("notes.txt"), "v4")?;
    let checkpoints = CheckpointStore::new(dir.path().join("checkpoints"));
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 2)?;
    checkpoints.record(&thread_id, 4, &workspace)?;
    store.append_compaction(
        &thread_id,
        &[
            ChatMessage::system("Summary of earlier turns"),
            ChatMessage::assistant("answer 1"),
        ],
        None,
    )?;
    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("after")),
    )?;
    fs::write(workspace.join("notes.txt"), "v6")?;
    checkpoints.record(&thread_id, 6, &workspace)?;

    let outcome = checkpoints.rewind(&store, &thread_id, 4, false)?;
    assert_eq!(outcome.truncated_frames, 2);
    assert_eq!(fs::read_to_string(workspace.join("notes.txt"))?, "v4");
    let view = store.load(&thread_id)?;
    assert_eq!(
        texts(&view),
        ["question 0", "answer 0", "question 1", "answer 1"]
    );
    assert!(
        view.iter()
            .all(|rec| !matches!(rec, SessionRecord::Compaction(_)))
    );
    Ok(())
}

#[test]
fn rewind_to_a_post_compaction_frame_keeps_the_compaction() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().join("sessions"));
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(&workspace)?;
    let checkpoints = CheckpointStore::new(dir.path().join("checkpoints"));
    let thread_id = ThreadId::new_v4();
    seed_thread(&store, &thread_id, 2)?;
    store.append_compaction(
        &thread_id,
        &[
            ChatMessage::system("Summary of earlier turns"),
            ChatMessage::assistant("answer 1"),
        ],
        None,
    )?;
    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("after")),
    )?;
    fs::write(workspace.join("notes.txt"), "v6")?;
    checkpoints.record(&thread_id, 6, &workspace)?;
    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::assistant("answer after")),
    )?;
    fs::write(workspace.join("notes.txt"), "v7")?;

    let outcome = checkpoints.rewind(&store, &thread_id, 6, false)?;
    assert_eq!(outcome.truncated_frames, 1);
    assert_eq!(fs::read_to_string(workspace.join("notes.txt"))?, "v6");
    let view = store.load(&thread_id)?;
    assert_eq!(
        texts(&view),
        ["Summary of earlier turns", "answer 1", "after"]
    );
    Ok(())
}

#[test]
fn torn_tail_is_not_copied_into_a_fork() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let parent = ThreadId::new_v4();
    seed_thread(&store, &parent, 1)?;
    let line = serde_json::to_string(&SessionRecord::Message(ChatMessage::user("cut short")))?;
    let mut file = OpenOptions::new()
        .append(true)
        .open(store.thread_path(&parent))?;
    file.write_all(&line.as_bytes()[..line.len() / 2])?;
    drop(file);

    let child = ThreadId::new_v4();
    store.fork_thread(&parent, child.clone(), None, None)?;
    store.append(
        &child,
        &SessionRecord::Message(ChatMessage::user("after fork")),
    )?;
    let view = store.load(&child)?;
    assert_eq!(texts(&view), ["question 0", "answer 0", "after fork"]);
    Ok(())
}
