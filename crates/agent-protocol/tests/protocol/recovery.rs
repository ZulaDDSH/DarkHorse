use agent_protocol::{
    ApprovalId, FrameStatus, HarnessEvent, InterruptedToolInfo, ItemId, SessionRecoverySummary,
    ThreadId, ThreadRecoveryState, ThreadRecoverySummary, TurnId,
};
use chrono::Utc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn recovery_events_and_statuses_round_trip() -> TestResult {
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let item_id = ItemId::new_v4();
    let approval_id = ApprovalId::new_v4();

    let events = vec![
        HarnessEvent::TurnInterrupted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            status: FrameStatus::Interrupted,
            reason: Some("daemon restart during stream".to_owned()),
            interrupted_at: now,
        },
        HarnessEvent::ToolInterruptedByRestart {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: "shell".to_owned(),
            status: FrameStatus::InterruptedByRestart,
            reason: Some("in-flight mutating tool not re-executed".to_owned()),
            interrupted_at: now,
        },
        HarnessEvent::SessionRecovered {
            summary: SessionRecoverySummary {
                threads: vec![ThreadRecoverySummary {
                    thread_id,
                    state: ThreadRecoveryState::AwaitingApproval,
                    interrupted_turn_id: Some(turn_id),
                    auto_resumed: false,
                    rehydrated_approval_ids: vec![approval_id],
                    interrupted_tools: vec![InterruptedToolInfo {
                        item_id,
                        tool_name: "shell".to_owned(),
                        status: FrameStatus::InterruptedByRestart,
                        reason: Some("verify workspace before retry".to_owned()),
                    }],
                }],
                rehydrated_approvals: 1,
                auto_resumed_turns: 0,
                interrupted_tools: 1,
                recovered_at: now,
            },
        },
    ];

    for event in events {
        let encoded = serde_json::to_value(&event)?;
        assert!(encoded.get("type").is_some());
        let decoded: HarnessEvent = serde_json::from_value(encoded)?;
        assert_eq!(decoded, event);
    }

    Ok(())
}
