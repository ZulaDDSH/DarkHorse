use agent_protocol::methods::names;
use agent_protocol::{
    HarnessEvent, ProjectId, SessionId, ThreadForkParams, ThreadForkResult, ThreadId, ThreadInfo,
    ThreadRole, ThreadSetModelParams, ThreadSetModelResult,
};
use chrono::Utc;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn round_trip<T>(value: &T) -> Result<T, Box<dyn std::error::Error>>
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value)?;
    let decoded: T = serde_json::from_str(&json)?;
    assert_eq!(&decoded, value);
    Ok(decoded)
}

#[test]
fn thread_fork_and_model_switch_contracts_and_backcompat() -> TestResult {
    assert_eq!(names::THREAD_FORK, "thread/fork");
    assert_eq!(names::THREAD_SET_MODEL, "thread/set_model");

    let now = Utc::now();
    let project_id = ProjectId::new_v4();
    let session_id = SessionId::new_v4();
    let parent_id = ThreadId::new_v4();

    let legacy_json = json!({
        "id": parent_id.as_str(),
        "project_id": project_id.as_str(),
        "session_id": session_id.as_str(),
        "role": "master",
        "title": "Legacy thread",
        "created_at": now,
        "updated_at": now,
        "turn_count": 3,
    });
    let legacy_decoded: ThreadInfo = serde_json::from_value(legacy_json)?;
    assert_eq!(legacy_decoded.parent_thread_id, None);
    assert_eq!(legacy_decoded.fork_from_frame_id, None);
    assert_eq!(legacy_decoded.active_model, None);
    assert_eq!(legacy_decoded.pending_model, None);

    let forked = ThreadInfo::new(project_id, session_id, ThreadRole::Master, "Forked thread")
        .with_fork(parent_id.clone(), Some("frame-42".to_owned()))
        .with_models(
            Some("claude-sonnet-4".to_owned()),
            Some("gpt-5.2".to_owned()),
        );
    round_trip(&forked)?;

    round_trip(&ThreadForkParams {
        thread_id: parent_id.clone(),
        fork_from_frame_id: Some("frame-42".to_owned()),
        title: Some("Forked thread".to_owned()),
    })?;
    round_trip(&ThreadForkResult {
        thread: forked.clone(),
        copied_frames: 12,
    })?;

    round_trip(&ThreadSetModelParams {
        thread_id: forked.id.clone(),
        model: "gpt-5.2".to_owned(),
    })?;
    round_trip(&ThreadSetModelResult {
        thread_id: forked.id.clone(),
        active_model: Some("claude-sonnet-4".to_owned()),
        pending_model: Some("gpt-5.2".to_owned()),
        applied_immediately: false,
    })?;

    let updated_event = HarnessEvent::ThreadUpdated {
        thread_id: forked.id,
        title: Some(forked.title),
        active_model: forked.active_model,
        pending_model: forked.pending_model,
        parent_thread_id: Some(parent_id),
        fork_from_frame_id: Some("frame-42".to_owned()),
        updated_at: now,
    };
    round_trip(&updated_event)?;

    Ok(())
}
