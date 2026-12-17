use std::fs;
use std::path::PathBuf;

use agent_harness::{PolicyDecision, PolicyEngine, SandboxPolicy};
use agent_protocol::{AccessMode, ApprovalKind};
use serde_json::{Value, json};

use crate::error::SwarmError;
use crate::types::{AgentRole, AgentScope, SubAgentResult};

pub fn derive_child_policy(
    parent: &SandboxPolicy,
    role: AgentRole,
    scope: &AgentScope,
) -> Result<SandboxPolicy, SwarmError> {
    let parent_root =
        fs::canonicalize(&parent.workspace_root).map_err(|err| SwarmError::PolicyViolation {
            role: role.as_str().to_owned(),
            reason: format!("failed to canonicalize parent workspace: {err}"),
        })?;

    let mut child = parent.clone();
    if role == AgentRole::Explorer {
        child.read_only = true;
        child.allow_network = false;
    } else if role == AgentRole::Verifier {
        child.allow_network = false;
    }

    match scope {
        AgentScope::ReadOnlySlice { allowed_paths } => {
            child.read_only = true;
            child.workspace_root.clone_from(&parent_root);
            let mut narrowed = Vec::new();
            for p in allowed_paths {
                let candidate = if p.is_absolute() {
                    p.clone()
                } else {
                    parent_root.join(p)
                };
                let canon =
                    fs::canonicalize(&candidate).map_err(|err| SwarmError::PolicyViolation {
                        role: role.as_str().to_owned(),
                        reason: format!("invalid read slice path `{}`: {err}", candidate.display()),
                    })?;
                if !canon.starts_with(&parent_root) {
                    return Err(SwarmError::PolicyViolation {
                        role: role.as_str().to_owned(),
                        reason: format!(
                            "scope path `{}` escapes parent workspace `{}`",
                            canon.display(),
                            parent_root.display()
                        ),
                    });
                }
                narrowed.push(canon);
            }
            child.allowed_read_paths = if narrowed.is_empty() {
                None
            } else {
                Some(narrowed)
            };
        }
        AgentScope::WorkspaceScoped { root } => {
            let candidate = if root.is_absolute() {
                root.clone()
            } else {
                parent_root.join(root)
            };
            let canon =
                fs::canonicalize(&candidate).map_err(|err| SwarmError::PolicyViolation {
                    role: role.as_str().to_owned(),
                    reason: format!("invalid workspace scope `{}`: {err}", candidate.display()),
                })?;
            if !canon.starts_with(&parent_root) {
                return Err(SwarmError::PolicyViolation {
                    role: role.as_str().to_owned(),
                    reason: format!(
                        "workspace scope `{}` escapes parent workspace `{}`",
                        canon.display(),
                        parent_root.display()
                    ),
                });
            }
            child.workspace_root = canon;
        }
        AgentScope::GitWorktree { path } => {
            let canon = fs::canonicalize(path).map_err(|err| SwarmError::PolicyViolation {
                role: role.as_str().to_owned(),
                reason: format!("invalid git worktree path `{}`: {err}", path.display()),
            })?;
            child.workspace_root = canon;
        }
    }

    Ok(child)
}

#[allow(clippy::too_many_lines)]
pub(crate) fn evaluate_tool_decision(
    policy: &PolicyEngine,
    approval_kind: Option<ApprovalKind>,
    tool_name: &str,
    arguments: &Value,
    access_mode: AccessMode,
) -> PolicyDecision {
    let read_only_mode = access_mode == AccessMode::ReadOnly;
    match tool_name {
        "memory_search" | "memory_read" | "memory_commitments" => {
            return policy.evaluate_memory_read();
        }
        "memory_save" | "memory_delete" | "memory_pin" => {
            if read_only_mode {
                return PolicyDecision::Deny {
                    reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                };
            }
            let scope = arguments.get("scope").and_then(Value::as_str).map_or(
                agent_protocol::MemoryScope::Project,
                |s| match s {
                    "global" => agent_protocol::MemoryScope::Global,
                    _ => agent_protocol::MemoryScope::Project,
                },
            );
            return policy.evaluate_memory_write(tool_name, scope, arguments);
        }
        "task_claim" | "task_set_plan" | "task_create_subtask" | "task_submit_for_review" => {
            if read_only_mode || policy.policy().read_only {
                return PolicyDecision::Deny {
                    reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                };
            }
            return PolicyDecision::Allow;
        }
        _ => {}
    }
    match approval_kind {
        Some(ApprovalKind::FileWrite) => {
            if read_only_mode {
                return PolicyDecision::Deny {
                    reason: "access mode is read-only; file writes are disabled".to_owned(),
                };
            }
            let path = arguments
                .get("path")
                .and_then(Value::as_str)
                .map(PathBuf::from);
            match path {
                Some(p) => policy.evaluate_file_write(&p),
                None => PolicyDecision::Deny {
                    reason: format!("tool `{tool_name}` missing required `path` argument"),
                },
            }
        }
        Some(ApprovalKind::ShellCommand) => {
            if read_only_mode {
                return PolicyDecision::Deny {
                    reason: "access mode is read-only; shell commands are disabled".to_owned(),
                };
            }
            let cmd = arguments
                .get("command")
                .or_else(|| arguments.get("cmd"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            policy.evaluate_shell(cmd)
        }
        Some(ApprovalKind::NetworkAccess) => {
            if read_only_mode {
                return PolicyDecision::Deny {
                    reason: "access mode is read-only; network access is disabled".to_owned(),
                };
            }
            let url = arguments
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            policy.evaluate_network(url)
        }
        Some(ApprovalKind::McpTool) => {
            if read_only_mode {
                return PolicyDecision::Deny {
                    reason: format!("access mode is read-only; MCP tool `{tool_name}` is disabled"),
                };
            }
            let server = arguments
                .get("server")
                .and_then(Value::as_str)
                .unwrap_or("mcp");
            policy.evaluate_mcp_tool(server, tool_name, arguments)
        }
        None => {
            if let Some(path_str) = arguments.get("path").and_then(Value::as_str) {
                policy.evaluate_file_read(&PathBuf::from(path_str))
            } else {
                PolicyDecision::Allow
            }
        }
        _ => {
            if read_only_mode {
                PolicyDecision::Deny {
                    reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                }
            } else {
                PolicyDecision::RequireApproval {
                    kind: ApprovalKind::McpTool,
                    summary: format!("Invoke tool `{tool_name}`"),
                    details: json!({ "tool": tool_name, "arguments": arguments }),
                }
            }
        }
    }
}

pub(crate) fn synthesize_explorer_findings(objective: &str, results: &[SubAgentResult]) -> String {
    let mut lines = vec![format!("Swarm objective: {objective}")];
    if results.is_empty() {
        lines.push("No explorer findings.".to_owned());
    } else {
        lines.push("Explorer findings:".to_owned());
        for res in results {
            lines.push(format!("- [{}]: {}", res.id, res.summary));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn engine(read_only: bool) -> (tempfile::TempDir, PolicyEngine) {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut cfg = SandboxPolicy::workspace_default(dir.path().to_path_buf());
        cfg.read_only = read_only;
        let engine = PolicyEngine::new(cfg).expect("engine");
        (dir, engine)
    }

    fn is_deny(decision: &PolicyDecision) -> bool {
        matches!(decision, PolicyDecision::Deny { .. })
    }

    #[test]
    fn read_only_access_mode_denies_every_mutating_tool() {
        let (_dir, policy) = engine(false);
        let mode = AccessMode::ReadOnly;
        for name in ["memory_save", "memory_delete", "memory_pin"] {
            let d = evaluate_tool_decision(&policy, None, name, &json!({"content": "x"}), mode);
            assert!(is_deny(&d), "{name} should be denied: {d:?}");
        }
        for name in [
            "task_claim",
            "task_set_plan",
            "task_create_subtask",
            "task_submit_for_review",
        ] {
            let d = evaluate_tool_decision(&policy, None, name, &json!({}), mode);
            assert!(is_deny(&d), "{name} should be denied: {d:?}");
        }
        let cases = [
            (ApprovalKind::FileWrite, json!({"path": "a.txt"})),
            (ApprovalKind::ShellCommand, json!({"command": "ls"})),
            (ApprovalKind::NetworkAccess, json!({"url": "https://x"})),
            (ApprovalKind::McpTool, json!({"server": "s"})),
        ];
        for (kind, args) in cases {
            let d = evaluate_tool_decision(&policy, Some(kind), "t", &args, mode);
            assert!(is_deny(&d), "{kind:?} should be denied: {d:?}");
        }
    }

    #[test]
    fn read_only_access_mode_keeps_reads_allowed() {
        let (_dir, policy) = engine(false);
        let d = evaluate_tool_decision(&policy, None, "list_dir", &json!({}), AccessMode::ReadOnly);
        assert!(matches!(d, PolicyDecision::Allow));
        let d = evaluate_tool_decision(
            &policy,
            None,
            "memory_search",
            &json!({}),
            AccessMode::ReadOnly,
        );
        assert!(!is_deny(&d));
    }

    #[test]
    fn read_only_policy_denies_task_tools_in_writable_mode() {
        let (_dir, policy) = engine(true);
        let d = evaluate_tool_decision(
            &policy,
            None,
            "task_claim",
            &json!({}),
            AccessMode::WorkspaceWrite,
        );
        assert!(is_deny(&d));
        let (_dir, writable) = engine(false);
        let d = evaluate_tool_decision(
            &writable,
            None,
            "task_claim",
            &json!({}),
            AccessMode::WorkspaceWrite,
        );
        assert!(matches!(d, PolicyDecision::Allow));
    }

    #[test]
    fn workspace_write_mode_still_prompts_for_writes() {
        let (_dir, policy) = engine(false);
        let d = evaluate_tool_decision(
            &policy,
            Some(ApprovalKind::FileWrite),
            "write_file",
            &json!({"path": "a.txt"}),
            AccessMode::WorkspaceWrite,
        );
        assert!(!is_deny(&d), "{d:?}");
    }
}
