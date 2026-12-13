use std::path::PathBuf;

use agent_core::{SessionRecord, ToolContext, truncate_head_tail};
use agent_protocol::{
    ApprovalDecision, ApprovalKind, HarnessEvent, ItemId, ThreadId, ToolOutputEnvelope, TurnId,
};
use serde_json::{Value, json};

use crate::error::HarnessError;
use crate::policy::PolicyDecision;
use crate::runtime::HarnessRuntime;

impl HarnessRuntime {
    #[allow(clippy::too_many_lines)]
    pub async fn execute_tool_with_policy(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        arguments: Value,
    ) -> Result<ToolOutputEnvelope, HarnessError> {
        if self.journal_has_completed_tool_for_item(thread_id, item_id) {
            return Err(HarnessError::InvalidState(format!(
                "tool `{tool_name}` item `{item_id}` already completed; refusing to re-execute on resume"
            )));
        }

        let tool = self
            .tools
            .get(tool_name)
            .ok_or_else(|| agent_core::CoreError::ToolNotFound(tool_name.to_owned()))?;

        let decision = self.evaluate_tool_policy(tool.approval_kind(), tool_name, &arguments);

        match decision {
            PolicyDecision::Allow => {}
            PolicyDecision::Deny { reason } => {
                return Err(HarnessError::PolicyDenied {
                    action: tool_name.to_owned(),
                    reason,
                });
            }
            PolicyDecision::RequireApproval {
                kind,
                summary,
                details,
            } => {
                if let Some((request, rx)) =
                    self.approvals.create_pending(kind, summary, details)?
                {
                    let requested_event = HarnessEvent::ApprovalRequested {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        request: request.clone(),
                    };
                    let _ = self.event_tx.send(requested_event.clone());
                    let _ = self
                        .sessions
                        .append(thread_id, &SessionRecord::Event(requested_event));

                    let approval_decision = self
                        .approvals
                        .await_pending(thread_id, turn_id, request.clone(), rx, &self.event_tx)
                        .await?;

                    let resolved_event = HarnessEvent::ApprovalResolved {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        approval_id: request.id.clone(),
                        decision: approval_decision.clone(),
                    };
                    let _ = self
                        .sessions
                        .append(thread_id, &SessionRecord::Event(resolved_event));

                    if let ApprovalDecision::Deny { reason } = approval_decision {
                        return Err(HarnessError::ApprovalDenied {
                            approval_id: request.id,
                            reason,
                        });
                    }
                }
            }
        }

        let started_event = HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            arguments: arguments.clone(),
        };
        let _ = self.event_tx.send(started_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(started_event));

        if matches!(
            tool.approval_kind(),
            Some(ApprovalKind::FileWrite | ApprovalKind::ShellCommand)
        ) {
            self.record_checkpoint_at_current_frame(thread_id);
        }

        let ctx = ToolContext::new(
            self.config.workspace_dir.clone(),
            thread_id.clone(),
            turn_id.clone(),
        );

        let (envelope, is_error) = match tool.execute(arguments, &ctx).await {
            Ok(raw) => (self.bound_tool_output(raw), false),
            Err(err) => {
                let err_env =
                    ToolOutputEnvelope::from_output(Some(1), 0, String::new(), err.to_string());
                (self.bound_tool_output(err_env), true)
            }
        };

        let completed_event = HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            output: envelope.clone(),
            is_error,
        };
        let _ = self.event_tx.send(completed_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(completed_event));

        Ok(envelope)
    }

    pub(crate) fn evaluate_tool_policy(
        &self,
        approval_kind: Option<ApprovalKind>,
        tool_name: &str,
        arguments: &Value,
    ) -> PolicyDecision {
        match tool_name {
            "memory_search" => return self.policy.evaluate_memory_read(),
            "memory_save" | "memory_delete" | "memory_pin" => {
                let scope = arguments.get("scope").and_then(Value::as_str).map_or(
                    agent_protocol::MemoryScope::Project,
                    |s| match s {
                        "global" => agent_protocol::MemoryScope::Global,
                        _ => agent_protocol::MemoryScope::Project,
                    },
                );
                return self
                    .policy
                    .evaluate_memory_write(tool_name, scope, arguments);
            }
            _ => {}
        }
        match approval_kind {
            Some(ApprovalKind::FileWrite) => {
                let path = arguments
                    .get("path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                match path {
                    Some(p) => self.policy.evaluate_file_write(&p),
                    None => PolicyDecision::Deny {
                        reason: format!("tool `{tool_name}` missing required `path` argument"),
                    },
                }
            }
            Some(ApprovalKind::ShellCommand) => {
                let cmd = arguments
                    .get("command")
                    .or_else(|| arguments.get("cmd"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.policy.evaluate_shell(cmd)
            }
            Some(ApprovalKind::NetworkAccess) => {
                let url = arguments
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.policy.evaluate_network(url)
            }
            Some(ApprovalKind::McpTool) => {
                let server = arguments
                    .get("server")
                    .and_then(Value::as_str)
                    .unwrap_or("mcp");
                self.policy.evaluate_mcp_tool(server, tool_name, arguments)
            }
            None => {
                if let Some(path_str) = arguments.get("path").and_then(Value::as_str) {
                    self.policy.evaluate_file_read(&PathBuf::from(path_str))
                } else {
                    PolicyDecision::Allow
                }
            }
            _ => PolicyDecision::RequireApproval {
                kind: ApprovalKind::McpTool,
                summary: format!("Invoke tool `{tool_name}`"),
                details: json!({ "tool": tool_name, "arguments": arguments }),
            },
        }
    }

    pub(crate) fn bound_tool_output(&self, mut env: ToolOutputEnvelope) -> ToolOutputEnvelope {
        let out_t = truncate_head_tail(
            &env.stdout,
            self.config.max_output_bytes,
            self.config.max_output_lines,
        );
        let err_t = truncate_head_tail(
            &env.stderr,
            self.config.max_output_bytes,
            self.config.max_output_lines,
        );
        env.truncated = env.truncated || out_t.truncated || err_t.truncated;
        env.total_bytes = out_t.total_bytes.saturating_add(err_t.total_bytes);
        env.total_lines = out_t.total_lines.saturating_add(err_t.total_lines);
        env.stdout = out_t.content;
        env.stderr = err_t.content;
        env
    }
}
