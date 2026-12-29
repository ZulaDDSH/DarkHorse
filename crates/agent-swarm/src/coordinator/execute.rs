use agent_core::{CoreError, ToolContext, truncate_head_tail};
use agent_harness::{
    HarnessError, HookCall, PolicyDecision, PolicyEngine, SPAWN_SUBAGENT_TOOL_NAME,
    SPAWN_TEAM_TOOL_NAME, evaluate_tool_policy,
};
use agent_protocol::{
    AccessMode, ApprovalDecision, ApprovalId, HarnessEvent, ItemId, ThreadId, ToolOutputEnvelope,
    TurnId,
};
use serde_json::Value;

use crate::coordinator::SwarmCoordinator;
use crate::error::SwarmError;
use crate::types::{AgentRole, SubAgentTask};

impl SwarmCoordinator {
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(super) async fn execute_sub_agent_tool(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: &SubAgentTask,
        child_policy: &PolicyEngine,
        call_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> Result<ToolOutputEnvelope, SwarmError> {
        if matches!(tool_name, SPAWN_SUBAGENT_TOOL_NAME | SPAWN_TEAM_TOOL_NAME) {
            return Err(SwarmError::PolicyViolation {
                role: task.role.as_str().to_owned(),
                reason: "subagents cannot recursively spawn nested subagents".to_owned(),
            });
        }

        let tool = self
            .tools
            .get(tool_name)
            .ok_or_else(|| CoreError::ToolNotFound(tool_name.to_owned()))?;

        let access_mode = self.live_access_mode().unwrap_or_default();
        // Full access lifts the prompt below, never a sub-agent's scope checks.
        let scoped_mode = if access_mode == AccessMode::FullAccess {
            AccessMode::WorkspaceWrite
        } else {
            access_mode
        };
        let decision = evaluate_tool_policy(
            child_policy,
            tool.approval_kind(),
            tool_name,
            &arguments,
            scoped_mode,
            tool.input_schema().pointer("/properties/path").is_some(),
        );
        let auto_approve =
            task.role != AgentRole::Explorer && access_mode == AccessMode::FullAccess;

        match decision {
            PolicyDecision::Allow => {}
            PolicyDecision::Deny { reason } => {
                return Err(SwarmError::PolicyViolation {
                    role: task.role.as_str().to_owned(),
                    reason,
                });
            }
            PolicyDecision::RequireApproval {
                kind,
                summary,
                details,
            } => {
                if !auto_approve {
                    let approval_decision = self
                        .approvals
                        .request_approval(
                            thread_id,
                            turn_id,
                            kind,
                            format!("[{}] {summary}", task.role.as_str()),
                            details,
                            &self.event_tx,
                        )
                        .await?;
                    if let ApprovalDecision::Deny { reason } = approval_decision {
                        return Err(SwarmError::Harness(HarnessError::ApprovalDenied {
                            approval_id: ApprovalId::new_v4(),
                            reason,
                        }));
                    }
                }
            }
            _ => {
                return Err(SwarmError::PolicyViolation {
                    role: task.role.as_str().to_owned(),
                    reason: "unrecognized policy decision".to_owned(),
                });
            }
        }

        let item_id = ItemId::new(call_id);
        let hook_call = HookCall {
            thread_id,
            turn_id,
            item_id: &item_id,
            tool_name,
            arguments: &arguments,
            project_root: self
                .hooks_root
                .as_deref()
                .unwrap_or_else(|| self.parent_policy.canonical_root()),
            workspace: child_policy.canonical_root(),
        };
        // Sub-agent events have no session log of their own; the gate already broadcasts them.
        let journal = |_: HarnessEvent| {};
        let mut cancel = None;
        let hooks = {
            // One load at a time, so parallel agents do not each ask to trust the same file.
            let _loading = self.hook_load.lock().await;
            self.gate.load(&hook_call, &mut cancel, &journal).await?
        };
        self.gate
            .pre_tool_use(&hooks, &hook_call, &mut cancel, &journal)
            .await?;

        self.emit_progress(
            thread_id,
            turn_id,
            task,
            "running",
            Some(format!("Running {tool_name}")),
        );

        let _ = self.event_tx.send(HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            arguments: arguments.clone(),
        });

        let ctx = ToolContext::new(
            child_policy.canonical_root().to_path_buf(),
            thread_id.clone(),
            turn_id.clone(),
        );

        let (mut envelope, is_error) = match tool.execute(arguments.clone(), &ctx).await {
            Ok(out) => (out, false),
            Err(err) => (
                ToolOutputEnvelope::from_output(Some(1), 0, String::new(), err.to_string()),
                true,
            ),
        };

        let out_t = truncate_head_tail(
            &envelope.stdout,
            self.max_output_bytes,
            self.max_output_lines,
        );
        let err_t = truncate_head_tail(
            &envelope.stderr,
            self.max_output_bytes,
            self.max_output_lines,
        );
        envelope.truncated = envelope.truncated || out_t.truncated || err_t.truncated;
        envelope.total_bytes = out_t.total_bytes.saturating_add(err_t.total_bytes);
        envelope.total_lines = out_t.total_lines.saturating_add(err_t.total_lines);
        envelope.stdout = out_t.content;
        envelope.stderr = err_t.content;

        let _ = self.event_tx.send(HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            output: envelope.clone(),
            is_error,
        });

        if !is_error {
            self.gate
                .post_tool_use(&hooks, &hook_call, &envelope.stdout, &journal)
                .await?;
        }

        Ok(envelope)
    }

    pub(super) fn rejected_tool_envelope(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        call_id: &str,
        tool_name: &str,
        err: &SwarmError,
    ) -> ToolOutputEnvelope {
        let stderr = truncate_head_tail(
            &format!("tool `{tool_name}` was not run: {err}"),
            self.max_output_bytes,
            self.max_output_lines,
        );
        let mut envelope =
            ToolOutputEnvelope::from_output(Some(1), 0, String::new(), stderr.content);
        envelope.truncated = envelope.truncated || stderr.truncated;
        let _ = self.event_tx.send(HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: ItemId::new(call_id),
            tool_name: tool_name.to_owned(),
            output: envelope.clone(),
            is_error: true,
        });
        envelope
    }
}
