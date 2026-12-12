use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, HarnessEvent, ThreadId, TurnId,
};
use chrono::Utc;
use serde_json::Value;
use tokio::sync::{broadcast, oneshot};

use crate::error::HarnessError;

#[derive(Debug)]
pub struct ApprovalBroker {
    pending: Mutex<HashMap<ApprovalId, oneshot::Sender<ApprovalDecision>>>,
    session_approved: Mutex<HashSet<ApprovalKind>>,
    default_timeout: Duration,
}

impl Default for ApprovalBroker {
    fn default() -> Self {
        Self::new(Duration::from_secs(120))
    }
}

impl ApprovalBroker {
    pub fn new(default_timeout: Duration) -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            session_approved: Mutex::new(HashSet::new()),
            default_timeout,
        }
    }

    pub async fn request_approval(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        kind: ApprovalKind,
        summary: String,
        details: Value,
        event_tx: &broadcast::Sender<HarnessEvent>,
    ) -> Result<ApprovalDecision, HarnessError> {
        let already_approved = self
            .session_approved
            .lock()
            .is_ok_and(|guard| guard.contains(&kind));

        if already_approved {
            return Ok(ApprovalDecision::ApproveForSession);
        }

        let approval_id = ApprovalId::new_v4();
        let (tx, rx) = oneshot::channel();

        {
            let mut guard = self.pending.lock().map_err(|_| {
                HarnessError::InvalidState("approval broker lock poisoned".to_owned())
            })?;
            guard.insert(approval_id.clone(), tx);
        }

        let request = ApprovalRequest {
            id: approval_id.clone(),
            kind,
            summary,
            details,
            created_at: Utc::now(),
        };

        let _ = event_tx.send(HarnessEvent::ApprovalRequested {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            request,
        });

        let decision = match tokio::time::timeout(self.default_timeout, rx).await {
            Ok(Ok(decision)) => decision,
            Ok(Err(_)) => {
                if let Ok(mut guard) = self.pending.lock() {
                    guard.remove(&approval_id);
                }
                return Err(HarnessError::ApprovalChannelClosed { approval_id });
            }
            Err(_) => {
                if let Ok(mut guard) = self.pending.lock() {
                    guard.remove(&approval_id);
                }
                return Err(HarnessError::ApprovalTimedOut { approval_id });
            }
        };

        if matches!(decision, ApprovalDecision::ApproveForSession)
            && let Ok(mut guard) = self.session_approved.lock()
        {
            guard.insert(kind);
        }

        let _ = event_tx.send(HarnessEvent::ApprovalResolved {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            approval_id,
            decision: decision.clone(),
        });

        Ok(decision)
    }

    pub fn resolve(&self, approval_id: &ApprovalId, decision: ApprovalDecision) -> bool {
        let sender = self
            .pending
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(approval_id));
        match sender {
            Some(tx) => tx.send(decision).is_ok(),
            None => false,
        }
    }

    pub fn pending_ids(&self) -> Vec<ApprovalId> {
        self.pending
            .lock()
            .map(|guard| guard.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear_session_approvals(&self) {
        if let Ok(mut guard) = self.session_approved.lock() {
            guard.clear();
        }
    }
}
