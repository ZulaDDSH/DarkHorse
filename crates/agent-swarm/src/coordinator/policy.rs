use std::fs;
use std::path::PathBuf;

use agent_harness::{PolicyDecision, PolicyEngine, SandboxPolicy};
use agent_protocol::ApprovalKind;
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

pub(crate) fn evaluate_tool_decision(
    policy: &PolicyEngine,
    approval_kind: Option<ApprovalKind>,
    tool_name: &str,
    arguments: &Value,
) -> PolicyDecision {
    match tool_name {
        "memory_search" => return policy.evaluate_memory_read(),
        "memory_save" | "memory_delete" | "memory_pin" => {
            let scope = arguments.get("scope").and_then(Value::as_str).map_or(
                agent_protocol::MemoryScope::Project,
                |s| match s {
                    "global" => agent_protocol::MemoryScope::Global,
                    _ => agent_protocol::MemoryScope::Project,
                },
            );
            return policy.evaluate_memory_write(tool_name, scope, arguments);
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
                Some(p) => policy.evaluate_file_write(&p),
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
            policy.evaluate_shell(cmd)
        }
        Some(ApprovalKind::NetworkAccess) => {
            let url = arguments
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            policy.evaluate_network(url)
        }
        Some(ApprovalKind::McpTool) => {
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
        _ => PolicyDecision::RequireApproval {
            kind: ApprovalKind::McpTool,
            summary: format!("Invoke tool `{tool_name}`"),
            details: json!({ "tool": tool_name, "arguments": arguments }),
        },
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
