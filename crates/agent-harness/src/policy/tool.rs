use std::path::PathBuf;

use agent_protocol::{AccessMode, ApprovalKind, MemoryScope};
use serde_json::{Value, json};

use crate::policy::{PolicyDecision, PolicyEngine};
use crate::runtime::{SPAWN_SUBAGENT_TOOL_NAME, SPAWN_TEAM_TOOL_NAME};

/// Tools whose effects cannot be confined to paths are off for read-only and write-sliced policies.
fn unscopable_denial(policy: &PolicyEngine, tool_name: &str) -> Option<PolicyDecision> {
    let sandbox = policy.policy();
    let scope = if sandbox.read_only {
        "read-only"
    } else if sandbox.allowed_write_paths.is_some() {
        "write-restricted"
    } else {
        return None;
    };
    Some(PolicyDecision::Deny {
        reason: format!("sandbox policy is {scope}; `{tool_name}` is disabled"),
    })
}

/// The one rule set for every tool call, from the lead loop and from sub-agents.
/// `path_defaults_to_root`: the tool takes an optional `path` and reads the workspace root without one.
#[allow(clippy::too_many_lines)]
pub fn evaluate_tool_policy(
    policy: &PolicyEngine,
    approval_kind: Option<ApprovalKind>,
    tool_name: &str,
    arguments: &Value,
    access_mode: AccessMode,
    path_defaults_to_root: bool,
) -> PolicyDecision {
    match tool_name {
        SPAWN_SUBAGENT_TOOL_NAME | SPAWN_TEAM_TOOL_NAME if access_mode == AccessMode::ReadOnly => {
            return PolicyDecision::Deny {
                reason: format!("access mode is read-only; `{tool_name}` is disabled"),
            };
        }
        "memory_search" | "memory_read" | "memory_commitments" => {
            return policy.evaluate_memory_read();
        }
        "memory_save" | "memory_delete" | "memory_pin" => {
            if access_mode == AccessMode::ReadOnly {
                return PolicyDecision::Deny {
                    reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                };
            }
            if access_mode == AccessMode::FullAccess {
                return PolicyDecision::Allow;
            }
            let scope =
                arguments
                    .get("scope")
                    .and_then(Value::as_str)
                    .map_or(MemoryScope::Project, |s| match s {
                        "global" => MemoryScope::Global,
                        _ => MemoryScope::Project,
                    });
            return policy.evaluate_memory_write(tool_name, scope, arguments);
        }
        "task_claim" | "task_set_plan" | "task_create_subtask" | "task_submit_for_review" => {
            if access_mode == AccessMode::ReadOnly || policy.policy().read_only {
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
            if access_mode == AccessMode::ReadOnly {
                return PolicyDecision::Deny {
                    reason: "access mode is read-only; file writes are disabled".to_owned(),
                };
            }
            let path = arguments
                .get("path")
                .and_then(Value::as_str)
                .map(PathBuf::from);
            match path {
                Some(p) => {
                    let base = policy.evaluate_file_write(&p);
                    if access_mode == AccessMode::FullAccess
                        && matches!(base, PolicyDecision::RequireApproval { .. })
                    {
                        PolicyDecision::Allow
                    } else {
                        base
                    }
                }
                None => PolicyDecision::Deny {
                    reason: format!("tool `{tool_name}` missing required `path` argument"),
                },
            }
        }
        Some(ApprovalKind::ShellCommand) => {
            if access_mode == AccessMode::ReadOnly {
                return PolicyDecision::Deny {
                    reason: "access mode is read-only; shell commands are disabled".to_owned(),
                };
            }
            let cmd = arguments
                .get("command")
                .or_else(|| arguments.get("cmd"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let base = policy.evaluate_shell_with_env(cmd, arguments.get("env"));
            if access_mode == AccessMode::FullAccess
                && matches!(base, PolicyDecision::RequireApproval { .. })
            {
                PolicyDecision::Allow
            } else {
                base
            }
        }
        Some(ApprovalKind::NetworkAccess) => {
            if access_mode == AccessMode::ReadOnly {
                return PolicyDecision::Deny {
                    reason: "access mode is read-only; network access is disabled".to_owned(),
                };
            }
            if access_mode == AccessMode::FullAccess {
                return PolicyDecision::Allow;
            }
            let url = arguments
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            policy.evaluate_network(url)
        }
        Some(ApprovalKind::McpTool) => {
            if access_mode == AccessMode::ReadOnly {
                return PolicyDecision::Deny {
                    reason: format!("access mode is read-only; MCP tool `{tool_name}` is disabled"),
                };
            }
            if let Some(denied) = unscopable_denial(policy, tool_name) {
                return denied;
            }
            if access_mode == AccessMode::FullAccess {
                return PolicyDecision::Allow;
            }
            let server = arguments
                .get("server")
                .and_then(Value::as_str)
                .unwrap_or("mcp");
            policy.evaluate_mcp_tool(server, tool_name, arguments)
        }
        None => {
            if let Some(path_str) = arguments.get("path").and_then(Value::as_str) {
                if access_mode == AccessMode::FullAccess {
                    PolicyDecision::Allow
                } else {
                    policy.evaluate_file_read(&PathBuf::from(path_str))
                }
            } else if path_defaults_to_root && access_mode != AccessMode::FullAccess {
                policy.evaluate_file_read(policy.canonical_root())
            } else {
                PolicyDecision::Allow
            }
        }
        _ => {
            if access_mode == AccessMode::ReadOnly {
                PolicyDecision::Deny {
                    reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                }
            } else if let Some(denied) = unscopable_denial(policy, tool_name) {
                denied
            } else if access_mode == AccessMode::FullAccess {
                PolicyDecision::Allow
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

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::policy::SandboxPolicy;

    fn engine(read_only: bool) -> (tempfile::TempDir, PolicyEngine) {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut cfg = SandboxPolicy::workspace_default(dir.path().to_path_buf());
        cfg.read_only = read_only;
        let engine = PolicyEngine::new(cfg).expect("engine");
        (dir, engine)
    }

    fn eval(
        policy: &PolicyEngine,
        kind: Option<ApprovalKind>,
        name: &str,
        arguments: &Value,
        mode: AccessMode,
    ) -> PolicyDecision {
        evaluate_tool_policy(policy, kind, name, arguments, mode, false)
    }

    fn is_deny(decision: &PolicyDecision) -> bool {
        matches!(decision, PolicyDecision::Deny { .. })
    }

    #[test]
    fn read_only_access_mode_denies_every_mutating_tool() {
        let (_dir, policy) = engine(false);
        let mode = AccessMode::ReadOnly;
        for name in ["memory_save", "memory_delete", "memory_pin"] {
            let d = eval(&policy, None, name, &json!({"content": "x"}), mode);
            assert!(is_deny(&d), "{name} should be denied: {d:?}");
        }
        for name in [
            "task_claim",
            "task_set_plan",
            "task_create_subtask",
            "task_submit_for_review",
        ] {
            let d = eval(&policy, None, name, &json!({}), mode);
            assert!(is_deny(&d), "{name} should be denied: {d:?}");
        }
        let cases = [
            (ApprovalKind::FileWrite, json!({"path": "a.txt"})),
            (ApprovalKind::ShellCommand, json!({"command": "ls"})),
            (ApprovalKind::NetworkAccess, json!({"url": "https://x"})),
            (ApprovalKind::McpTool, json!({"server": "s"})),
        ];
        for (kind, args) in cases {
            let d = eval(&policy, Some(kind), "t", &args, mode);
            assert!(is_deny(&d), "{kind:?} should be denied: {d:?}");
        }
    }

    #[test]
    fn read_only_access_mode_keeps_reads_allowed() {
        let (_dir, policy) = engine(false);
        let mode = AccessMode::ReadOnly;
        let d = eval(&policy, None, "list_dir", &json!({}), mode);
        assert!(matches!(d, PolicyDecision::Allow));
        let d = eval(&policy, None, "memory_search", &json!({}), mode);
        assert!(!is_deny(&d));
    }

    #[test]
    fn read_only_policy_denies_task_and_mcp_tools_in_writable_modes() {
        let (_dir, policy) = engine(true);
        let (_other, writable) = engine(false);
        let mode = AccessMode::WorkspaceWrite;
        assert!(is_deny(&eval(
            &policy,
            None,
            "task_claim",
            &json!({}),
            mode
        )));
        assert!(matches!(
            eval(&writable, None, "task_claim", &json!({}), mode),
            PolicyDecision::Allow
        ));
        for mode in [AccessMode::WorkspaceWrite, AccessMode::FullAccess] {
            let d = eval(
                &policy,
                Some(ApprovalKind::McpTool),
                "mcp_tool",
                &json!({}),
                mode,
            );
            assert!(is_deny(&d), "{mode:?}: {d:?}");
        }
        let d = eval(
            &writable,
            Some(ApprovalKind::McpTool),
            "mcp_tool",
            &json!({}),
            mode,
        );
        assert!(matches!(d, PolicyDecision::RequireApproval { .. }), "{d:?}");
    }

    #[test]
    fn workspace_write_mode_still_prompts_for_writes() {
        let (_dir, policy) = engine(false);
        let d = eval(
            &policy,
            Some(ApprovalKind::FileWrite),
            "write_file",
            &json!({"path": "a.txt"}),
            AccessMode::WorkspaceWrite,
        );
        assert!(!is_deny(&d), "{d:?}");
    }

    #[test]
    fn write_slice_confines_writes_and_disables_unscopable_tools() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        let mut cfg = SandboxPolicy::workspace_default(dir.path().to_path_buf());
        cfg.allowed_write_paths = Some(vec![PathBuf::from("src"), PathBuf::from("new/file.rs")]);
        cfg.allowed_commands = vec!["git".to_owned()];
        let policy = PolicyEngine::new(cfg).expect("engine");

        for mode in [AccessMode::WorkspaceWrite, AccessMode::FullAccess] {
            for path in ["src/a.rs", "new/file.rs"] {
                let d = eval(
                    &policy,
                    Some(ApprovalKind::FileWrite),
                    "write_file",
                    &json!({"path": path}),
                    mode,
                );
                assert!(!is_deny(&d), "{path}: {d:?}");
            }
            for path in ["other.rs", "src/../other.rs", "new/sibling.rs"] {
                let d = eval(
                    &policy,
                    Some(ApprovalKind::FileWrite),
                    "write_file",
                    &json!({"path": path}),
                    mode,
                );
                assert!(is_deny(&d), "{path}: {d:?}");
            }
            let shell = eval(
                &policy,
                Some(ApprovalKind::ShellCommand),
                "shell_exec",
                &json!({"command": "git status"}),
                mode,
            );
            assert!(is_deny(&shell), "{shell:?}");
            let mcp = eval(
                &policy,
                Some(ApprovalKind::McpTool),
                "mcp_tool",
                &json!({}),
                mode,
            );
            assert!(is_deny(&mcp), "{mcp:?}");
        }
    }

    #[test]
    fn shell_env_overrides_disable_the_allow_list() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut cfg = SandboxPolicy::workspace_default(dir.path().to_path_buf());
        cfg.allowed_commands = vec!["git".to_owned()];
        let policy = PolicyEngine::new(cfg).expect("engine");
        let mode = AccessMode::WorkspaceWrite;
        let plain = eval(
            &policy,
            Some(ApprovalKind::ShellCommand),
            "shell_exec",
            &json!({"command": "git status"}),
            mode,
        );
        assert!(matches!(plain, PolicyDecision::Allow), "{plain:?}");
        let with_env = eval(
            &policy,
            Some(ApprovalKind::ShellCommand),
            "shell_exec",
            &json!({"command": "git status", "env": {"GIT_CONFIG_COUNT": "1"}}),
            mode,
        );
        assert!(
            matches!(with_env, PolicyDecision::RequireApproval { .. }),
            "{with_env:?}"
        );
    }
}
