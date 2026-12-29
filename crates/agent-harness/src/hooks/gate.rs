use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_core::{load_hooks_toml, parse_hooks_toml_str};
use agent_protocol::{
    ApprovalDecision, ApprovalKind, HarnessEvent, HookDefinition, HookEvent, HookExecutionRecord,
    ItemId, ThreadId, TurnId,
};
use chrono::Utc;
use serde_json::Value;
use tokio::sync::{broadcast, watch};

use crate::approval::ApprovalBroker;
use crate::error::HarnessError;
use crate::hooks::run_lifecycle_hooks;
use crate::runtime::wait_for_optional_cancel;

/// Digest of each project hooks file the user has consented to, keyed by its canonical path.
pub type ProjectHookApprovals = Arc<Mutex<HashMap<PathBuf, String>>>;

/// Called with every event the gate broadcasts, so the caller can persist it.
pub type HookJournal<'a> = &'a (dyn Fn(HarnessEvent) + Send + Sync);

/// One tool call, as the hooks see it.
#[derive(Debug, Clone, Copy)]
pub struct HookCall<'a> {
    pub thread_id: &'a ThreadId,
    pub turn_id: &'a TurnId,
    pub item_id: &'a ItemId,
    pub tool_name: &'a str,
    pub arguments: &'a Value,
    /// Directory whose `.darkhorse/hooks.toml` applies.
    pub project_root: &'a Path,
    /// Directory the tool acts in; hooks run there.
    pub workspace: &'a Path,
}

/// Lifecycle hooks and the project-hook trust prompt, shared by the lead loop and sub-agents.
#[derive(Debug, Clone)]
pub struct HookGate {
    global_dir: PathBuf,
    approvals: Arc<ApprovalBroker>,
    event_tx: broadcast::Sender<HarnessEvent>,
    project_approvals: ProjectHookApprovals,
}

impl HookGate {
    pub fn new(
        global_dir: PathBuf,
        approvals: Arc<ApprovalBroker>,
        event_tx: broadcast::Sender<HarnessEvent>,
    ) -> Self {
        Self {
            global_dir,
            approvals,
            event_tx,
            project_approvals: ProjectHookApprovals::default(),
        }
    }

    pub fn with_project_approvals(mut self, project_approvals: ProjectHookApprovals) -> Self {
        self.project_approvals = project_approvals;
        self
    }

    /// The enabled global hooks plus the project's. A new or changed project
    /// hooks file needs the user's consent before any of it runs.
    pub async fn load(
        &self,
        call: &HookCall<'_>,
        cancel: &mut Option<watch::Receiver<bool>>,
        journal: HookJournal<'_>,
    ) -> Result<Vec<HookDefinition>, HarnessError> {
        let mut hooks = load_hooks_toml(&self.global_dir.join("hooks.toml"))?;
        hooks.retain(|h| h.enabled);
        hooks.sort_by(|a, b| a.name.cmp(&b.name));

        let path = call.project_root.join(".darkhorse").join("hooks.toml");
        if !path.is_file() {
            return Ok(hooks);
        }
        let raw_bytes = std::fs::read(&path).map_err(|err| {
            HarnessError::InvalidState(format!(
                "failed to read project hooks config `{}`: {err}",
                path.display()
            ))
        })?;
        let raw_str = String::from_utf8(raw_bytes.clone()).map_err(|err| {
            HarnessError::InvalidState(format!(
                "project hooks config `{}` is not valid UTF-8: {err}",
                path.display()
            ))
        })?;
        let mut project_hooks = parse_hooks_toml_str(&path, &raw_str)?;
        project_hooks.retain(|h| h.enabled);
        project_hooks.sort_by(|a, b| a.name.cmp(&b.name));
        if project_hooks.is_empty() {
            return Ok(hooks);
        }

        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &raw_bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        let digest = format!("{hash:016x}");
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let already_approved = self
            .project_approvals
            .lock()
            .ok()
            .and_then(|g| g.get(&key).cloned())
            .is_some_and(|prev| prev == digest);
        if !already_approved {
            self.request_consent(call, &key, &digest, cancel, journal)
                .await?;
            if let Ok(mut g) = self.project_approvals.lock() {
                g.insert(key, digest);
            }
        }
        hooks.extend(project_hooks);
        Ok(hooks)
    }

    async fn request_consent(
        &self,
        call: &HookCall<'_>,
        hooks_file: &Path,
        digest: &str,
        cancel: &mut Option<watch::Receiver<bool>>,
        journal: HookJournal<'_>,
    ) -> Result<(), HarnessError> {
        check_cancelled(call, cancel.as_ref())?;
        let summary = format!(
            "Approve project lifecycle hooks in {} (hash {digest})",
            hooks_file.display()
        );
        let details = serde_json::json!({
            "command": format!("hooks:{}:{digest}", hooks_file.display()),
            "hooks_file": hooks_file.display().to_string(),
            "digest": digest,
        });
        let Some((request, rx)) =
            self.approvals
                .create_pending(ApprovalKind::ShellCommand, summary, details)?
        else {
            return Ok(());
        };
        self.publish(
            HarnessEvent::ApprovalRequested {
                thread_id: call.thread_id.clone(),
                turn_id: call.turn_id.clone(),
                request: request.clone(),
            },
            journal,
        );
        let decision = tokio::select! {
            biased;
            () = wait_for_optional_cancel(cancel) => {
                self.approvals.cancel_pending(&request.id);
                self.publish(
                    HarnessEvent::ApprovalResolved {
                        thread_id: call.thread_id.clone(),
                        turn_id: call.turn_id.clone(),
                        approval_id: request.id.clone(),
                        decision: ApprovalDecision::Deny {
                            reason: Some("turn cancelled".to_owned()),
                        },
                    },
                    journal,
                );
                return Err(cancelled(call));
            }
            res = self.approvals.await_pending(
                call.thread_id,
                call.turn_id,
                request.clone(),
                rx,
                &self.event_tx,
            ) => res?,
        };
        // The broker already broadcast this one.
        journal(HarnessEvent::ApprovalResolved {
            thread_id: call.thread_id.clone(),
            turn_id: call.turn_id.clone(),
            approval_id: request.id.clone(),
            decision: decision.clone(),
        });
        if let ApprovalDecision::Deny { reason } = decision {
            return Err(HarnessError::ApprovalDenied {
                approval_id: request.id,
                reason,
            });
        }
        Ok(())
    }

    /// Runs the `PreToolUse` hooks; a denial is [`HarnessError::PolicyDenied`].
    pub async fn pre_tool_use(
        &self,
        hooks: &[HookDefinition],
        call: &HookCall<'_>,
        cancel: &mut Option<watch::Receiver<bool>>,
        journal: HookJournal<'_>,
    ) -> Result<(), HarnessError> {
        if hooks.is_empty() {
            return Ok(());
        }
        check_cancelled(call, cancel.as_ref())?;
        let outcome = tokio::select! {
            biased;
            () = wait_for_optional_cancel(cancel) => {
                return Err(cancelled(call));
            }
            res = run_lifecycle_hooks(
                hooks,
                HookEvent::PreToolUse,
                call.tool_name,
                call.arguments,
                call.workspace,
                None,
            ) => res?,
        };
        self.publish_records(outcome.records, call, journal);
        if let Some(err) = outcome.terminal_error {
            return Err(err);
        }
        if let Some(reason) = outcome.denied_reason {
            return Err(HarnessError::PolicyDenied {
                action: call.tool_name.to_owned(),
                reason,
            });
        }
        Ok(())
    }

    /// Runs the `PostToolUse` hooks for a call that succeeded with `output`.
    pub async fn post_tool_use(
        &self,
        hooks: &[HookDefinition],
        call: &HookCall<'_>,
        output: &str,
        journal: HookJournal<'_>,
    ) -> Result<(), HarnessError> {
        if hooks.is_empty() {
            return Ok(());
        }
        let outcome = run_lifecycle_hooks(
            hooks,
            HookEvent::PostToolUse,
            call.tool_name,
            call.arguments,
            call.workspace,
            Some(output.chars().take(500).collect()),
        )
        .await?;
        self.publish_records(outcome.records, call, journal);
        outcome.terminal_error.map_or(Ok(()), Err)
    }

    fn publish_records(
        &self,
        records: Vec<HookExecutionRecord>,
        call: &HookCall<'_>,
        journal: HookJournal<'_>,
    ) {
        for record in records {
            self.publish(
                HarnessEvent::HookExecuted {
                    thread_id: call.thread_id.clone(),
                    turn_id: call.turn_id.clone(),
                    item_id: call.item_id.clone(),
                    record,
                    timestamp: Utc::now(),
                },
                journal,
            );
        }
    }

    fn publish(&self, event: HarnessEvent, journal: HookJournal<'_>) {
        let _ = self.event_tx.send(event.clone());
        journal(event);
    }
}

fn cancelled(call: &HookCall<'_>) -> HarnessError {
    HarnessError::TurnCancelled {
        turn_id: call.turn_id.clone(),
    }
}

fn check_cancelled(
    call: &HookCall<'_>,
    cancel: Option<&watch::Receiver<bool>>,
) -> Result<(), HarnessError> {
    if cancel.is_some_and(|rx| *rx.borrow()) {
        return Err(cancelled(call));
    }
    Ok(())
}
