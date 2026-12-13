use std::sync::Arc;
use std::time::Duration;

use agent_harness::{ApprovalBroker, HarnessError};
use agent_protocol::{ApprovalDecision, ApprovalKind, HarnessEvent, ThreadId, TurnId};
use serde_json::json;
use tokio::sync::broadcast;

use crate::common::TestResult;

#[tokio::test]
async fn approval_broker_pause_resume_session_cache_deny_and_timeout() -> TestResult {
    let broker = Arc::new(ApprovalBroker::new(Duration::from_secs(5)));
    let (tx, mut rx) = broadcast::channel(32);
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();

    let b1 = Arc::clone(&broker);
    let tx1 = tx.clone();
    let tid1 = thread_id.clone();
    let turn1 = turn_id.clone();
    let waiter = tokio::spawn(async move {
        b1.request_approval(
            &tid1,
            &turn1,
            ApprovalKind::ShellCommand,
            "Run cargo test".to_owned(),
            json!({"command": "cargo test"}),
            &tx1,
        )
        .await
    });

    let requested = rx.recv().await?;
    let approval_id = match requested {
        HarnessEvent::ApprovalRequested { request, .. } => request.id,
        other => return Err(format!("expected ApprovalRequested, got {other:?}").into()),
    };
    assert!(broker.resolve(&approval_id, ApprovalDecision::ApproveForSession));

    let decision = waiter.await??;
    assert_eq!(decision, ApprovalDecision::ApproveForSession);

    let resolved = rx.recv().await?;
    assert!(matches!(resolved, HarnessEvent::ApprovalResolved { .. }));

    let cached = broker
        .request_approval(
            &thread_id,
            &turn_id,
            ApprovalKind::ShellCommand,
            "Second shell cmd".to_owned(),
            json!({}),
            &tx,
        )
        .await?;
    assert_eq!(cached, ApprovalDecision::ApproveForSession);

    let b2 = Arc::clone(&broker);
    let tx2 = tx.clone();
    let tid2 = thread_id.clone();
    let turn2 = turn_id.clone();
    let deny_waiter = tokio::spawn(async move {
        b2.request_approval(
            &tid2,
            &turn2,
            ApprovalKind::FileWrite,
            "Write file".to_owned(),
            json!({}),
            &tx2,
        )
        .await
    });
    let deny_req = rx.recv().await?;
    let deny_id = match deny_req {
        HarnessEvent::ApprovalRequested { request, .. } => request.id,
        other => return Err(format!("expected ApprovalRequested, got {other:?}").into()),
    };
    assert!(broker.resolve(
        &deny_id,
        ApprovalDecision::Deny {
            reason: Some("nope".to_owned())
        }
    ));
    let deny_dec = deny_waiter.await??;
    assert_eq!(
        deny_dec,
        ApprovalDecision::Deny {
            reason: Some("nope".to_owned())
        }
    );

    let fast_broker = ApprovalBroker::new(Duration::from_millis(30));
    let timed_out = fast_broker
        .request_approval(
            &thread_id,
            &turn_id,
            ApprovalKind::NetworkAccess,
            "Fetch URL".to_owned(),
            json!({}),
            &tx,
        )
        .await;
    assert!(matches!(
        timed_out,
        Err(HarnessError::ApprovalTimedOut { .. })
    ));

    Ok(())
}
