use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, HarnessEvent, ItemId, SubAgentId,
    ThreadId, ToolOutputEnvelope, TurnId,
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
fn harness_events_all_variants_round_trip() -> TestResult {
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let item_id = ItemId::new_v4();
    let approval_id = ApprovalId::new_v4();
    let sub_agent_id = SubAgentId::new_v4();

    let envelope =
        ToolOutputEnvelope::from_output(Some(0), 42, "line 1\nline 2\n".to_owned(), String::new());
    assert_eq!(envelope.total_lines, 2);
    assert_eq!(envelope.total_bytes, "line 1\nline 2\n".len());
    assert!(!envelope.truncated);

    let events = vec![
        HarnessEvent::ThreadCreated {
            thread_id: thread_id.clone(),
            title: Some("First thread".to_owned()),
            created_at: now,
        },
        HarnessEvent::TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            started_at: now,
        },
        HarnessEvent::TextDelta {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            delta: "Hello, world!".to_owned(),
        },
        HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: "shell".to_owned(),
            arguments: json!({ "cmd": "cargo test" }),
        },
        HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id,
            tool_name: "shell".to_owned(),
            output: envelope,
            is_error: false,
        },
        HarnessEvent::ApprovalRequested {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            request: ApprovalRequest {
                id: approval_id.clone(),
                kind: ApprovalKind::ShellCommand,
                summary: "Run cargo test".to_owned(),
                details: json!({ "command": "cargo test" }),
                created_at: now,
            },
        },
        HarnessEvent::ApprovalResolved {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            approval_id,
            decision: ApprovalDecision::Deny {
                reason: Some("not now".to_owned()),
            },
        },
        HarnessEvent::ContextCompacted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            before_tokens: 120_000,
            after_tokens: 35_000,
            summary: Some("Summarized earlier tool outputs".to_owned()),
        },
        HarnessEvent::SwarmProgress {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            sub_agent_id,
            role: "verifier".to_owned(),
            status: "running".to_owned(),
            message: Some("Running clippy".to_owned()),
        },
        HarnessEvent::TurnCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            completed_at: now,
        },
        HarnessEvent::TurnFailed {
            thread_id,
            turn_id,
            error: "provider timeout".to_owned(),
            failed_at: now,
        },
    ];

    for event in &events {
        round_trip(event)?;
    }

    Ok(())
}
