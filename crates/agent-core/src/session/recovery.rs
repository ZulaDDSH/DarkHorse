use std::fs;

use agent_protocol::{ApprovalRequest, HarnessEvent, ItemId, ThreadId, TurnId};

use crate::error::CoreError;
use crate::provider::MessageRole;
use crate::session::{JsonlSessionStore, SessionRecord};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingApprovalRecord {
    pub turn_id: TurnId,
    pub request: ApprovalRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFlightToolRecord {
    pub turn_id: TurnId,
    pub item_id: ItemId,
    pub tool_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IncompleteTurnKind {
    /// Turn was paused waiting on one or more unresolved approval requests.
    WaitingApproval(Vec<PendingApprovalRecord>),
    /// Turn was executing one or more tools when the process stopped.
    /// Must NEVER be blindly re-run; mark `interrupted_by_restart`.
    InFlightTools(Vec<InFlightToolRecord>),
    /// Turn was streaming from the LLM when the process stopped.
    /// Safe to mark partial frame `interrupted` and auto-resume from last committed frame.
    MidLlmStream { last_user_input: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteTurnScan {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub kind: IncompleteTurnKind,
}

/// Scans a single thread's JSONL records for any turn that has `TurnStarted`
/// without a matching terminal event (`TurnCompleted`, `TurnFailed`, or `TurnInterrupted`).
pub fn scan_records_for_incomplete_turn(
    thread_id: &ThreadId,
    records: &[SessionRecord],
) -> Option<IncompleteTurnScan> {
    let mut active_turn: Option<TurnId> = None;
    let mut pending_approvals: Vec<ApprovalRequest> = Vec::new();
    let mut in_flight_tools: Vec<(ItemId, String)> = Vec::new();
    let mut last_user_input: Option<String> = None;

    for record in records {
        match record {
            SessionRecord::Message(msg) => {
                if msg.role == MessageRole::User {
                    last_user_input = Some(msg.content.clone());
                }
            }
            SessionRecord::Event(event) => match event {
                HarnessEvent::TurnStarted { turn_id, .. } => {
                    active_turn = Some(turn_id.clone());
                    pending_approvals.clear();
                    in_flight_tools.clear();
                }
                HarnessEvent::TurnCompleted { turn_id, .. }
                | HarnessEvent::TurnFailed { turn_id, .. }
                | HarnessEvent::TurnInterrupted { turn_id, .. } => {
                    if active_turn.as_ref() == Some(turn_id) {
                        active_turn = None;
                        pending_approvals.clear();
                        in_flight_tools.clear();
                    }
                }
                HarnessEvent::ApprovalRequested {
                    turn_id, request, ..
                } => {
                    if active_turn.as_ref() == Some(turn_id) {
                        pending_approvals.push(request.clone());
                    }
                }
                HarnessEvent::ApprovalResolved { approval_id, .. } => {
                    pending_approvals.retain(|req| &req.id != approval_id);
                }
                HarnessEvent::ToolCallStarted {
                    turn_id,
                    item_id,
                    tool_name,
                    ..
                } => {
                    if active_turn.as_ref() == Some(turn_id) {
                        in_flight_tools.push((item_id.clone(), tool_name.clone()));
                    }
                }
                HarnessEvent::ToolCallCompleted { item_id, .. }
                | HarnessEvent::ToolInterruptedByRestart { item_id, .. } => {
                    in_flight_tools.retain(|(id, _)| id != item_id);
                }
                _ => {}
            },
            SessionRecord::Header(_) | SessionRecord::Compaction(_) => {}
        }
    }

    let turn_id = active_turn?;

    let kind = if !pending_approvals.is_empty() {
        IncompleteTurnKind::WaitingApproval(
            pending_approvals
                .into_iter()
                .map(|request| PendingApprovalRecord {
                    turn_id: turn_id.clone(),
                    request,
                })
                .collect(),
        )
    } else if !in_flight_tools.is_empty() {
        IncompleteTurnKind::InFlightTools(
            in_flight_tools
                .into_iter()
                .map(|(item_id, tool_name)| InFlightToolRecord {
                    turn_id: turn_id.clone(),
                    item_id,
                    tool_name,
                })
                .collect(),
        )
    } else {
        IncompleteTurnKind::MidLlmStream { last_user_input }
    };

    Some(IncompleteTurnScan {
        thread_id: thread_id.clone(),
        turn_id,
        kind,
    })
}

impl JsonlSessionStore {
    /// Scans all thread JSONL logs in this store for turns that started
    /// without completing before a restart or crash.
    pub fn scan_incomplete_turns(&self) -> Result<Vec<IncompleteTurnScan>, CoreError> {
        if !self.root_dir().exists() {
            return Ok(Vec::new());
        }

        let mut paths = Vec::new();
        for entry in fs::read_dir(self.root_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            paths.push(path);
        }

        self.scan_incomplete_turns_in_paths(&paths)
    }

    pub fn scan_incomplete_turns_in_paths(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<Vec<IncompleteTurnScan>, CoreError> {
        let mut scans = Vec::new();
        for path in paths {
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(records) = Self::load_path(path) else {
                match crate::HierarchyStore::new(path.parent().map_or_else(
                    || std::path::PathBuf::from("."),
                    std::path::Path::to_path_buf,
                ))
                .load_thread_from_path_pub(path)
                {
                    Ok(thread_records) => {
                        let converted: Vec<SessionRecord> = thread_records
                            .into_iter()
                            .map(|rec| match rec {
                                crate::hierarchy::ThreadRecord::Header(info) => {
                                    SessionRecord::Header(agent_protocol::ThreadSummary {
                                        thread_id: info.id.clone(),
                                        title: Some(info.title.clone()),
                                        workspace_dir: None,
                                        created_at: info.created_at,
                                        updated_at: info.updated_at,
                                        turn_count: info.turn_count,
                                    })
                                }
                                crate::hierarchy::ThreadRecord::Message(msg) => {
                                    SessionRecord::Message(msg)
                                }
                                crate::hierarchy::ThreadRecord::Event(ev) => {
                                    SessionRecord::Event(ev)
                                }
                            })
                            .collect();
                        let Some(thread_id) = converted.iter().rev().find_map(|rec| match rec {
                            SessionRecord::Header(summary) => Some(summary.thread_id.clone()),
                            _ => None,
                        }) else {
                            continue;
                        };
                        if let Some(scan) = scan_records_for_incomplete_turn(&thread_id, &converted)
                        {
                            scans.push(scan);
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            path = %path.display(),
                            error = %err,
                            "skipping unreadable thread JSONL during recovery scan"
                        );
                    }
                }
                continue;
            };
            let Some(thread_id) = records.iter().rev().find_map(|rec| match rec {
                SessionRecord::Header(summary) => Some(summary.thread_id.clone()),
                _ => None,
            }) else {
                continue;
            };
            if let Some(scan) = scan_records_for_incomplete_turn(&thread_id, &records) {
                scans.push(scan);
            }
        }

        Ok(scans)
    }
}
