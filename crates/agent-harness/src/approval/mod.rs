use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::Duration;

use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, HarnessEvent, ThreadId, TurnId,
};
use chrono::Utc;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::{broadcast, oneshot};

use crate::error::HarnessError;

#[derive(Debug)]
pub struct ApprovalBroker {
    pending: Mutex<HashMap<ApprovalId, PendingApproval>>,
    session_approved: Mutex<HashSet<String>>,
    approved_once: Mutex<HashMap<String, usize>>,
    default_timeout: Duration,
}

#[derive(Debug)]
struct PendingApproval {
    tx: oneshot::Sender<ApprovalDecision>,
    full_access_covers: bool,
    replay: Option<HarnessEvent>,
}

/// Approvals that switching to full access must not answer: project hooks consent and explorer subagents.
fn full_access_covers(summary: &str, details: &Value) -> bool {
    details.get("hooks_file").is_none() && !summary.starts_with("[explorer]")
}

/// A session approval must cover only the exact action the user saw, never a whole approval kind.
pub fn approval_scope_key(kind: ApprovalKind, details: &Value) -> String {
    let text = |key: &str| {
        details
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    match kind {
        ApprovalKind::ShellCommand => match details.get("env") {
            Some(env) => format!("shell_env:{}:{}", value_digest(Some(env)), text("command")),
            None => format!("shell:{}", text("command")),
        },
        ApprovalKind::FileWrite if details.get("memory_tool").is_some() => format!(
            "memory_write:{}:{}",
            text("memory_tool"),
            value_digest(Some(details))
        ),
        ApprovalKind::FileWrite => format!("file_write:{}", text("path")),
        ApprovalKind::NetworkAccess => format!("network:{}", text("url")),
        ApprovalKind::McpTool => format!(
            "mcp:{}:{}:{}",
            text("server"),
            text("tool"),
            value_digest(details.get("arguments"))
        ),
        _ => format!("kind:{kind:?}"),
    }
}

fn value_digest(value: Option<&Value>) -> String {
    let serialized = value.map(Value::to_string).unwrap_or_default();
    Sha256::digest(serialized.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

struct AbandonedApproval<'a> {
    broker: &'a ApprovalBroker,
    thread_id: &'a ThreadId,
    turn_id: &'a TurnId,
    approval_id: Option<ApprovalId>,
    event_tx: &'a broadcast::Sender<HarnessEvent>,
}

impl AbandonedApproval<'_> {
    fn disarm(&mut self) {
        self.approval_id = None;
    }
}

impl Drop for AbandonedApproval<'_> {
    fn drop(&mut self) {
        let Some(approval_id) = self.approval_id.take() else {
            return;
        };
        self.broker.cancel_pending(&approval_id);
        let _ = self.event_tx.send(HarnessEvent::ApprovalResolved {
            thread_id: self.thread_id.clone(),
            turn_id: self.turn_id.clone(),
            approval_id,
            decision: ApprovalDecision::Deny {
                reason: Some("turn cancelled".to_owned()),
            },
        });
    }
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
            approved_once: Mutex::new(HashMap::new()),
            default_timeout,
        }
    }

    pub fn create_pending(
        &self,
        kind: ApprovalKind,
        summary: String,
        details: Value,
    ) -> Result<Option<(ApprovalRequest, oneshot::Receiver<ApprovalDecision>)>, HarnessError> {
        let scope = approval_scope_key(kind, &details);
        let already_approved = self
            .session_approved
            .lock()
            .is_ok_and(|guard| guard.contains(&scope));

        if already_approved || self.take_approved_once(&scope) {
            return Ok(None);
        }

        let approval_id = ApprovalId::new_v4();
        let (tx, rx) = oneshot::channel();

        {
            let mut guard = self.pending.lock().map_err(|_| {
                HarnessError::InvalidState("approval broker lock poisoned".to_owned())
            })?;
            guard.insert(
                approval_id.clone(),
                PendingApproval {
                    tx,
                    full_access_covers: full_access_covers(&summary, &details),
                    replay: None,
                },
            );
        }

        let request = ApprovalRequest {
            id: approval_id,
            kind,
            summary,
            details,
            created_at: Utc::now(),
        };

        Ok(Some((request, rx)))
    }

    /// Lets the next request for exactly this action through once (an approval given before a restart).
    pub fn grant_once(&self, kind: ApprovalKind, details: &Value) {
        if let Ok(mut guard) = self.approved_once.lock() {
            *guard.entry(approval_scope_key(kind, details)).or_insert(0) += 1;
        }
    }

    pub fn revoke_once(&self, kind: ApprovalKind, details: &Value) {
        if let Ok(mut guard) = self.approved_once.lock() {
            guard.remove(&approval_scope_key(kind, details));
        }
    }

    fn take_approved_once(&self, scope: &str) -> bool {
        let Ok(mut guard) = self.approved_once.lock() else {
            return false;
        };
        let Some(count) = guard.get_mut(scope) else {
            return false;
        };
        *count = count.saturating_sub(1);
        if *count == 0 {
            guard.remove(scope);
        }
        true
    }

    /// Re-hydrates an unresolved approval from the execution journal into the broker
    /// so the user can approve or deny it after a restart.
    /// Approves and unblocks the pending tool approvals that full access covers (used when the
    /// user switches the session to `AccessMode::FullAccess` mid-turn).
    pub fn approve_all_pending(&self) -> usize {
        let drained: Vec<oneshot::Sender<ApprovalDecision>> = {
            let Ok(mut guard) = self.pending.lock() else {
                return 0;
            };
            let ids: Vec<ApprovalId> = guard
                .iter()
                .filter(|(_, entry)| entry.full_access_covers)
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter()
                .filter_map(|id| guard.remove(id))
                .map(|entry| entry.tx)
                .collect()
        };
        let mut count = 0;
        for tx in drained {
            if tx.send(ApprovalDecision::ApproveOnce).is_ok() {
                count += 1;
            }
        }
        count
    }

    pub fn rehydrate_pending(
        &self,
        request: &ApprovalRequest,
    ) -> Result<oneshot::Receiver<ApprovalDecision>, HarnessError> {
        self.rehydrate_pending_with_replay(request, None)
    }

    /// Like `rehydrate_pending`, keeping the request event so clients that connect later can be shown it.
    pub fn rehydrate_pending_for(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        request: &ApprovalRequest,
    ) -> Result<oneshot::Receiver<ApprovalDecision>, HarnessError> {
        let replay = HarnessEvent::ApprovalRequested {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            request: request.clone(),
        };
        self.rehydrate_pending_with_replay(request, Some(replay))
    }

    /// `ApprovalRequested` events for rehydrated approvals that are still waiting on the user.
    pub fn pending_replay_events(&self) -> Vec<HarnessEvent> {
        self.pending
            .lock()
            .map(|guard| {
                guard
                    .values()
                    .filter_map(|entry| entry.replay.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn rehydrate_pending_with_replay(
        &self,
        request: &ApprovalRequest,
        replay: Option<HarnessEvent>,
    ) -> Result<oneshot::Receiver<ApprovalDecision>, HarnessError> {
        let (tx, rx) = oneshot::channel();
        let mut guard = self
            .pending
            .lock()
            .map_err(|_| HarnessError::InvalidState("approval broker lock poisoned".to_owned()))?;
        guard.insert(
            request.id.clone(),
            PendingApproval {
                tx,
                full_access_covers: full_access_covers(&request.summary, &request.details),
                replay,
            },
        );
        Ok(rx)
    }

    /// Dropping the returned future before a decision removes the approval and reports it denied.
    pub fn await_pending<'a>(
        &'a self,
        thread_id: &'a ThreadId,
        turn_id: &'a TurnId,
        request: ApprovalRequest,
        rx: oneshot::Receiver<ApprovalDecision>,
        event_tx: &'a broadcast::Sender<HarnessEvent>,
    ) -> impl Future<Output = Result<ApprovalDecision, HarnessError>> {
        let ApprovalRequest {
            id: approval_id,
            kind,
            details,
            ..
        } = request;
        let scope = approval_scope_key(kind, &details);
        // Built before the first poll: a biased select can drop the future unpolled.
        let mut abandoned = AbandonedApproval {
            broker: self,
            thread_id,
            turn_id,
            approval_id: Some(approval_id.clone()),
            event_tx,
        };

        async move {
            let waited = tokio::time::timeout(self.default_timeout, rx).await;
            abandoned.disarm();

            let decision = match waited {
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
                guard.insert(scope);
            }

            let _ = event_tx.send(HarnessEvent::ApprovalResolved {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                approval_id,
                decision: decision.clone(),
            });

            Ok(decision)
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
        let Some((request, rx)) = self.create_pending(kind, summary, details)? else {
            return Ok(ApprovalDecision::ApproveForSession);
        };

        let _ = event_tx.send(HarnessEvent::ApprovalRequested {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            request: request.clone(),
        });

        self.await_pending(thread_id, turn_id, request, rx, event_tx)
            .await
    }

    pub fn resolve(&self, approval_id: &ApprovalId, decision: ApprovalDecision) -> bool {
        let sender = self
            .pending
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(approval_id));
        match sender {
            Some(entry) => entry.tx.send(decision).is_ok(),
            None => false,
        }
    }

    /// Drops a pending approval whose waiter is gone, so it can no longer be resolved.
    pub fn cancel_pending(&self, approval_id: &ApprovalId) -> bool {
        self.pending
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(approval_id))
            .is_some()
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

#[cfg(test)]
mod tests {
    use agent_protocol::{ApprovalDecision, ApprovalKind, HarnessEvent, ThreadId, TurnId};
    use serde_json::json;

    use super::approval_scope_key;

    #[test]
    fn full_access_switch_leaves_hooks_and_explorer_approvals_pending()
    -> Result<(), Box<dyn std::error::Error>> {
        let broker = super::ApprovalBroker::default();
        let tool = broker
            .create_pending(
                ApprovalKind::ShellCommand,
                "Run shell command: ls".to_owned(),
                json!({"command": "ls"}),
            )?
            .ok_or("tool approval was not created")?;
        let hooks = broker
            .create_pending(
                ApprovalKind::ShellCommand,
                "Approve project lifecycle hooks".to_owned(),
                json!({"command": "hooks:x:1", "hooks_file": "x", "digest": "1"}),
            )?
            .ok_or("hooks approval was not created")?;
        let explorer = broker
            .create_pending(
                ApprovalKind::FileWrite,
                "[explorer] Write file a.txt".to_owned(),
                json!({"path": "a.txt"}),
            )?
            .ok_or("explorer approval was not created")?;

        assert_eq!(broker.approve_all_pending(), 1);
        let pending = broker.pending_ids();
        assert_eq!(pending.len(), 2);
        assert!(!pending.contains(&tool.0.id));
        assert!(pending.contains(&hooks.0.id));
        assert!(pending.contains(&explorer.0.id));
        Ok(())
    }

    #[tokio::test]
    async fn dropping_the_waiter_removes_and_resolves_the_approval()
    -> Result<(), Box<dyn std::error::Error>> {
        let broker = super::ApprovalBroker::default();
        let (events, mut received) = tokio::sync::broadcast::channel(8);
        let thread_id = ThreadId::new("thread");
        let turn_id = TurnId::new("turn");

        {
            let waiter = broker.request_approval(
                &thread_id,
                &turn_id,
                ApprovalKind::ShellCommand,
                "Run shell command: ls".to_owned(),
                json!({"command": "ls"}),
                &events,
            );
            tokio::select! {
                biased;
                _ = waiter => return Err("approval resolved without a decision".into()),
                () = tokio::task::yield_now() => {}
            }
        }

        assert_eq!(broker.pending_ids().len(), 0);
        assert!(matches!(
            received.try_recv()?,
            HarnessEvent::ApprovalRequested { .. }
        ));
        assert!(matches!(
            received.try_recv()?,
            HarnessEvent::ApprovalResolved {
                decision: ApprovalDecision::Deny { .. },
                ..
            }
        ));
        Ok(())
    }

    #[test]
    fn shell_keys_cover_the_env_overrides() {
        let key =
            |details: serde_json::Value| approval_scope_key(ApprovalKind::ShellCommand, &details);
        let plain = key(json!({"command": "git status"}));
        let env_a = key(json!({"command": "git status", "env": {"GIT_PAGER": "a"}}));
        let env_b = key(json!({"command": "git status", "env": {"GIT_PAGER": "b"}}));
        assert_ne!(plain, env_a);
        assert_ne!(env_a, env_b);
        assert_eq!(
            env_a,
            key(json!({"command": "git status", "env": {"GIT_PAGER": "a"}}))
        );
    }

    #[test]
    fn session_keys_cover_only_the_exact_action() {
        let mcp_a = json!({"server": "gh", "tool": "create_issue", "arguments": {"title": "a"}});
        let mcp_b = json!({"server": "gh", "tool": "create_issue", "arguments": {"title": "b"}});
        assert_ne!(
            approval_scope_key(ApprovalKind::McpTool, &mcp_a),
            approval_scope_key(ApprovalKind::McpTool, &mcp_b)
        );
        assert_eq!(
            approval_scope_key(ApprovalKind::McpTool, &mcp_a),
            approval_scope_key(ApprovalKind::McpTool, &mcp_a.clone())
        );

        let mem_a = json!({"memory_tool": "memory_save", "scope": "global", "content": "a"});
        let mem_b = json!({"memory_tool": "memory_delete", "scope": "global", "id": "x"});
        let file_no_path = json!({});
        let mem_a_key = approval_scope_key(ApprovalKind::FileWrite, &mem_a);
        assert_ne!(
            mem_a_key,
            approval_scope_key(ApprovalKind::FileWrite, &mem_b)
        );
        assert_ne!(
            mem_a_key,
            approval_scope_key(ApprovalKind::FileWrite, &file_no_path)
        );
        assert!(mem_a_key.starts_with("memory_write:memory_save:"));
    }
}
