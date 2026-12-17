use std::sync::Arc;
use std::sync::atomic::Ordering;

use agent_core::SessionRecord;
use agent_core::session::IncompleteTurnKind;
use agent_protocol::{
    ApprovalDecision, FrameStatus, HarnessEvent, InterruptedToolInfo, SessionRecoverySummary,
    ThreadRecoveryState, ThreadRecoverySummary, TurnId,
};
use chrono::Utc;
use tracing::warn;

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

fn hierarchy_thread_jsonl_paths(
    hierarchy: &crate::hierarchy::HierarchyService,
) -> Vec<std::path::PathBuf> {
    let root = hierarchy.store().root_dir();
    let mut paths = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
}

impl HarnessRuntime {
    pub fn recover_incomplete_turns(
        self: &Arc<Self>,
    ) -> Result<SessionRecoverySummary, HarnessError> {
        if self.startup_recovered.load(Ordering::SeqCst) {
            return Ok(SessionRecoverySummary::empty());
        }
        let summary = self.recover_sessions()?;
        self.startup_recovered.store(true, Ordering::SeqCst);
        Ok(summary)
    }

    #[allow(clippy::too_many_lines)]
    pub fn recover_sessions(self: &Arc<Self>) -> Result<SessionRecoverySummary, HarnessError> {
        self.rehydrate_thread_models_from_hierarchy();
        let scans = self.sessions.scan_incomplete_turns()?;
        let mut scans = scans;
        if let Some(hierarchy) = self.hierarchy() {
            match self
                .sessions
                .scan_incomplete_turns_in_paths(&hierarchy_thread_jsonl_paths(hierarchy))
            {
                Ok(extra) => {
                    let known: std::collections::HashSet<_> =
                        scans.iter().map(|s| s.thread_id.clone()).collect();
                    for scan in extra {
                        if !known.contains(&scan.thread_id) {
                            scans.push(scan);
                        }
                    }
                }
                Err(err) => {
                    warn!(error = %err, "hierarchy incomplete-turn scan failed");
                }
            }
        }
        let mut summary = SessionRecoverySummary::empty();

        for scan in scans {
            let thread_id = scan.thread_id;
            let turn_id = scan.turn_id;

            match scan.kind {
                IncompleteTurnKind::WaitingApproval(pending) => {
                    let mut rehydrated_ids = Vec::with_capacity(pending.len());
                    for item in pending {
                        let rx = self.approvals.rehydrate_pending_for(
                            &thread_id,
                            &item.turn_id,
                            &item.request,
                        )?;
                        rehydrated_ids.push(item.request.id.clone());
                        summary.rehydrated_approvals =
                            summary.rehydrated_approvals.saturating_add(1);

                        let _ = self.event_tx.send(HarnessEvent::ApprovalRequested {
                            thread_id: thread_id.clone(),
                            turn_id: item.turn_id.clone(),
                            request: item.request.clone(),
                        });

                        if let Ok(handle) = tokio::runtime::Handle::try_current() {
                            let rt = Arc::clone(self);
                            let tid = thread_id.clone();
                            let tid_turn = item.turn_id.clone();
                            let req = item.request.clone();
                            handle.spawn(async move {
                                match rt
                                    .approvals
                                    .await_pending(&tid, &tid_turn, req.clone(), rx, &rt.event_tx)
                                    .await
                                {
                                    Ok(decision) => {
                                        let is_approved = matches!(
                                            decision,
                                            ApprovalDecision::ApproveOnce
                                                | ApprovalDecision::ApproveForSession
                                        );
                                        let resolved = HarnessEvent::ApprovalResolved {
                                            thread_id: tid.clone(),
                                            turn_id: tid_turn.clone(),
                                            approval_id: req.id.clone(),
                                            decision: decision.clone(),
                                        };
                                        let _ = rt
                                            .sessions
                                            .append(&tid, &SessionRecord::Event(resolved));
                                        if is_approved {
                                            if rt
                                                .journal_has_completed_or_mutating_inflight_tool_for_turn(
                                                    &tid, &tid_turn,
                                                )
                                            {
                                                warn!(
                                                    thread_id = %tid,
                                                    turn_id = %tid_turn,
                                                    "approved rehydrated turn has completed/mutating in-flight tools; not auto-replaying tool execution"
                                                );
                                            }
                                            if matches!(decision, ApprovalDecision::ApproveOnce) {
                                                rt.approvals.grant_once(req.kind, &req.details);
                                            }
                                            let resumed_turn_id = TurnId::new_v4();
                                            if let Err(err) = rt
                                                .resume_turn_from_journal(&tid, &resumed_turn_id)
                                                .await
                                            {
                                                warn!(error = %err, "approved rehydrated turn resume failed");
                                            }
                                            rt.approvals.revoke_once(req.kind, &req.details);
                                        }
                                    }
                                    Err(err) => {
                                        warn!(error = %err, "rehydrated approval waiter ended");
                                        // Close it in the journal so the next start does not rehydrate it again.
                                        let resolved = HarnessEvent::ApprovalResolved {
                                            thread_id: tid.clone(),
                                            turn_id: tid_turn.clone(),
                                            approval_id: req.id.clone(),
                                            decision: ApprovalDecision::Deny {
                                                reason: Some(format!(
                                                    "approval was not answered after restart: {err}"
                                                )),
                                            },
                                        };
                                        let _ = rt.event_tx.send(resolved.clone());
                                        let _ = rt
                                            .sessions
                                            .append(&tid, &SessionRecord::Event(resolved));
                                        let interrupted = HarnessEvent::TurnInterrupted {
                                            thread_id: tid.clone(),
                                            turn_id: tid_turn.clone(),
                                            status: FrameStatus::Interrupted,
                                            reason: Some(
                                                "pending approval expired after restart".to_owned(),
                                            ),
                                            interrupted_at: Utc::now(),
                                        };
                                        let _ = rt.event_tx.send(interrupted.clone());
                                        let _ = rt
                                            .sessions
                                            .append(&tid, &SessionRecord::Event(interrupted));
                                    }
                                }
                            });
                        }
                    }

                    summary.threads.push(ThreadRecoverySummary {
                        thread_id,
                        state: ThreadRecoveryState::AwaitingApproval,
                        interrupted_turn_id: Some(turn_id),
                        auto_resumed: false,
                        rehydrated_approval_ids: rehydrated_ids,
                        interrupted_tools: Vec::new(),
                    });
                }
                IncompleteTurnKind::InFlightTools(tools) => {
                    let now = Utc::now();
                    let mut interrupted_tools = Vec::with_capacity(tools.len());

                    for tool in tools {
                        let reason = Some(
                            "tool execution interrupted by restart; verify workspace state before retrying"
                                .to_owned(),
                        );
                        let event = HarnessEvent::ToolInterruptedByRestart {
                            thread_id: thread_id.clone(),
                            turn_id: tool.turn_id.clone(),
                            item_id: tool.item_id.clone(),
                            tool_name: tool.tool_name.clone(),
                            status: FrameStatus::InterruptedByRestart,
                            reason: reason.clone(),
                            interrupted_at: now,
                        };
                        let _ = self.event_tx.send(event.clone());
                        self.sessions
                            .append(&thread_id, &SessionRecord::Event(event))?;

                        interrupted_tools.push(InterruptedToolInfo {
                            item_id: tool.item_id,
                            tool_name: tool.tool_name,
                            status: FrameStatus::InterruptedByRestart,
                            reason,
                        });
                        summary.interrupted_tools = summary.interrupted_tools.saturating_add(1);
                    }

                    let turn_interrupted = HarnessEvent::TurnInterrupted {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        status: FrameStatus::InterruptedByRestart,
                        reason: Some(
                            "turn interrupted while in-flight tool was executing; not auto-retrying mutating tools"
                                .to_owned(),
                        ),
                        interrupted_at: now,
                    };
                    let _ = self.event_tx.send(turn_interrupted.clone());
                    self.sessions
                        .append(&thread_id, &SessionRecord::Event(turn_interrupted))?;

                    summary.threads.push(ThreadRecoverySummary {
                        thread_id,
                        state: ThreadRecoveryState::Interrupted,
                        interrupted_turn_id: Some(turn_id),
                        auto_resumed: false,
                        rehydrated_approval_ids: Vec::new(),
                        interrupted_tools,
                    });
                }
                IncompleteTurnKind::MidLlmStream { .. } => {
                    let now = Utc::now();
                    let turn_interrupted = HarnessEvent::TurnInterrupted {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        status: FrameStatus::Interrupted,
                        reason: Some(
                            "LLM stream interrupted by restart; send a new message or resume the thread to continue"
                                .to_owned(),
                        ),
                        interrupted_at: now,
                    };
                    let _ = self.event_tx.send(turn_interrupted.clone());
                    self.sessions
                        .append(&thread_id, &SessionRecord::Event(turn_interrupted))?;

                    summary.threads.push(ThreadRecoverySummary {
                        thread_id,
                        state: ThreadRecoveryState::Interrupted,
                        interrupted_turn_id: Some(turn_id),
                        auto_resumed: false,
                        rehydrated_approval_ids: Vec::new(),
                        interrupted_tools: Vec::new(),
                    });
                }
                _ => {
                    summary.threads.push(ThreadRecoverySummary {
                        thread_id,
                        state: ThreadRecoveryState::Interrupted,
                        interrupted_turn_id: Some(turn_id),
                        auto_resumed: false,
                        rehydrated_approval_ids: Vec::new(),
                        interrupted_tools: Vec::new(),
                    });
                }
            }
        }

        summary.recovered_at = Utc::now();
        let _ = self.event_tx.send(HarnessEvent::SessionRecovered {
            summary: summary.clone(),
        });

        Ok(summary)
    }
}
