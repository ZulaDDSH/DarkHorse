use std::fs::{self, OpenOptions};
use std::io::Write as _;

use agent_core::{ChatMessage, CoreError, JsonlSessionStore, SessionRecord};
use agent_protocol::{HarnessEvent, ThreadId, ThreadSummary, TurnId};
use chrono::Utc;
use tempfile::tempdir;

use crate::common::TestResult;

#[test]
fn jsonl_session_store_recovers_partial_tail_and_errors_mid_file() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let summary = ThreadSummary {
        thread_id: thread_id.clone(),
        title: Some("Crash test".to_owned()),
        workspace_dir: None,
        created_at: now,
        updated_at: now,
        turn_count: 1,
    };

    store.create_thread(summary.clone())?;
    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("hello")),
    )?;
    store.append(
        &thread_id,
        &SessionRecord::Event(HarnessEvent::TurnCompleted {
            thread_id: thread_id.clone(),
            turn_id: TurnId::new_v4(),
            completed_at: now,
        }),
    )?;

    let path = store.thread_path(&thread_id);
    let mut file = OpenOptions::new().append(true).open(&path)?;
    file.write_all(b"{\"record\":\"message\",\"role\":\"user\",\"content\":\"trun")?;
    file.flush()?;

    let (resumed_header, records) = store.resume_thread(&thread_id)?;
    assert_eq!(resumed_header, summary);
    assert_eq!(records.len(), 3);
    assert_eq!(store.list_threads()?.len(), 1);

    let corrupt_id = ThreadId::new_v4();
    let corrupt_path = store.thread_path(&corrupt_id);
    let header_line = serde_json::to_string(&SessionRecord::Header(summary))?;
    let msg_line = serde_json::to_string(&SessionRecord::Message(ChatMessage::user("after")))?;
    fs::write(
        &corrupt_path,
        format!("{header_line}\n{{broken mid-file json\n{msg_line}\n"),
    )?;
    assert!(matches!(
        store.load(&corrupt_id),
        Err(CoreError::SessionCorrupted { line: 2, .. })
    ));

    Ok(())
}
