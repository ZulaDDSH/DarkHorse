use std::fs;
use std::path::{Component, Path, PathBuf};

use agent_protocol::{ApprovalKind, MemoryScope};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::HarnessError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxPolicy {
    pub workspace_root: PathBuf,
    pub allow_network: bool,
    #[serde(default)]
    pub allowed_commands: Vec<String>,
    #[serde(default)]
    pub denied_commands: Vec<String>,
    pub read_only: bool,
    #[serde(default)]
    pub allowed_read_paths: Option<Vec<PathBuf>>,
}

impl SandboxPolicy {
    pub fn workspace_default(workspace_root: PathBuf) -> Self {
        Self {
            workspace_root,
            allow_network: false,
            allowed_commands: Vec::new(),
            denied_commands: vec![
                "rm -rf /".to_owned(),
                "mkfs".to_owned(),
                "shutdown".to_owned(),
                "reboot".to_owned(),
            ],
            read_only: false,
            allowed_read_paths: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PolicyDecision {
    Allow,
    RequireApproval {
        kind: ApprovalKind,
        summary: String,
        details: Value,
    },
    Deny {
        reason: String,
    },
}

#[derive(Debug, Clone)]
pub struct PolicyEngine {
    policy: SandboxPolicy,
    canonical_root: PathBuf,
    canonical_read_paths: Vec<PathBuf>,
}

impl PolicyEngine {
    pub fn new(policy: SandboxPolicy) -> Result<Self, HarnessError> {
        let canonical_root = fs::canonicalize(&policy.workspace_root)?;
        let mut canonical_read_paths = Vec::new();
        if let Some(paths) = &policy.allowed_read_paths {
            for p in paths {
                if let Ok(canon) = fs::canonicalize(p) {
                    canonical_read_paths.push(canon);
                }
            }
        }
        Ok(Self {
            policy,
            canonical_root,
            canonical_read_paths,
        })
    }

    pub fn policy(&self) -> &SandboxPolicy {
        &self.policy
    }

    pub fn canonical_root(&self) -> &Path {
        &self.canonical_root
    }

    pub fn canonicalize_target(&self, path: &Path) -> Result<PathBuf, HarnessError> {
        let candidate = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.canonical_root.join(path)
        };

        if candidate.exists() {
            return Ok(fs::canonicalize(&candidate)?);
        }

        let mut existing = candidate.clone();
        let mut suffix_parts = Vec::new();
        while !existing.exists() {
            let Some(file_name) = existing.file_name() else {
                return Err(HarnessError::PolicyDenied {
                    action: "path_resolve".to_owned(),
                    reason: format!("no existing ancestor for path {}", path.display()),
                });
            };
            suffix_parts.push(file_name.to_os_string());
            let Some(parent) = existing.parent() else {
                return Err(HarnessError::PolicyDenied {
                    action: "path_resolve".to_owned(),
                    reason: format!("cannot resolve parent of {}", path.display()),
                });
            };
            existing = parent.to_path_buf();
        }

        let mut resolved = fs::canonicalize(&existing)?;
        for part in suffix_parts.into_iter().rev() {
            let part_path = Path::new(&part);
            for comp in part_path.components() {
                match comp {
                    Component::Normal(seg) => resolved.push(seg),
                    Component::CurDir => {}
                    Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                        return Err(HarnessError::PolicyDenied {
                            action: "path_resolve".to_owned(),
                            reason: format!(
                                "disallowed path component in target {}",
                                path.display()
                            ),
                        });
                    }
                }
            }
        }

        Ok(resolved)
    }

    pub fn evaluate_file_write(&self, path: &Path) -> PolicyDecision {
        if self.policy.read_only {
            return PolicyDecision::Deny {
                reason: "sandbox policy is read-only; file writes are disabled".to_owned(),
            };
        }

        let resolved = match self.canonicalize_target(path) {
            Ok(p) => p,
            Err(err) => {
                return PolicyDecision::Deny {
                    reason: err.to_string(),
                };
            }
        };

        if !resolved.starts_with(&self.canonical_root) {
            return PolicyDecision::Deny {
                reason: format!(
                    "write target `{}` escapes workspace root `{}`",
                    resolved.display(),
                    self.canonical_root.display()
                ),
            };
        }

        PolicyDecision::RequireApproval {
            kind: ApprovalKind::FileWrite,
            summary: format!("Write file {}", resolved.display()),
            details: json!({
                "path": resolved.to_string_lossy(),
            }),
        }
    }

    pub fn evaluate_file_read(&self, path: &Path) -> PolicyDecision {
        let resolved = match self.canonicalize_target(path) {
            Ok(p) => p,
            Err(err) => {
                return PolicyDecision::Deny {
                    reason: err.to_string(),
                };
            }
        };

        if resolved.starts_with(&self.canonical_root) {
            return PolicyDecision::Allow;
        }

        if self
            .canonical_read_paths
            .iter()
            .any(|allowed| resolved.starts_with(allowed))
        {
            return PolicyDecision::Allow;
        }

        PolicyDecision::Deny {
            reason: format!(
                "read target `{}` is outside allowed workspace paths",
                resolved.display()
            ),
        }
    }

    pub fn evaluate_shell(&self, command: &str) -> PolicyDecision {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return PolicyDecision::Deny {
                reason: "empty shell command".to_owned(),
            };
        }

        let lower = trimmed.to_ascii_lowercase();
        let program = trimmed
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();

        for denied in &self.policy.denied_commands {
            let denied_lower = denied.trim().to_ascii_lowercase();
            if !denied_lower.is_empty()
                && (lower.contains(&denied_lower) || program == denied_lower)
            {
                return PolicyDecision::Deny {
                    reason: format!("command matches denied rule `{denied}`"),
                };
            }
        }

        let explicitly_allowed = self.policy.allowed_commands.iter().any(|allowed| {
            let allowed_lower = allowed.trim().to_ascii_lowercase();
            !allowed_lower.is_empty()
                && (program == allowed_lower || lower.starts_with(&allowed_lower))
        });

        if explicitly_allowed {
            return PolicyDecision::Allow;
        }

        if self.policy.read_only {
            return PolicyDecision::Deny {
                reason: "sandbox policy is read-only; shell commands are disabled".to_owned(),
            };
        }

        PolicyDecision::RequireApproval {
            kind: ApprovalKind::ShellCommand,
            summary: format!("Run shell command: {trimmed}"),
            details: json!({ "command": trimmed }),
        }
    }

    pub fn evaluate_network(&self, url: &str) -> PolicyDecision {
        if !self.policy.allow_network {
            return PolicyDecision::Deny {
                reason: "network access is disabled by sandbox policy".to_owned(),
            };
        }

        PolicyDecision::RequireApproval {
            kind: ApprovalKind::NetworkAccess,
            summary: format!("Network request to {url}"),
            details: json!({ "url": url }),
        }
    }

    pub fn evaluate_mcp_tool(
        &self,
        server: &str,
        tool_name: &str,
        arguments: &Value,
    ) -> PolicyDecision {
        PolicyDecision::RequireApproval {
            kind: ApprovalKind::McpTool,
            summary: format!("Invoke MCP tool `{server}/{tool_name}`"),
            details: json!({
                "server": server,
                "tool": tool_name,
                "arguments": arguments,
            }),
        }
    }

    pub fn evaluate_memory_read(&self) -> PolicyDecision {
        PolicyDecision::Allow
    }

    pub fn evaluate_memory_write(
        &self,
        tool_name: &str,
        scope: MemoryScope,
        details: &Value,
    ) -> PolicyDecision {
        if self.policy.read_only {
            return PolicyDecision::Deny {
                reason: format!("sandbox policy is read-only; `{tool_name}` is disabled"),
            };
        }
        if scope == MemoryScope::Global {
            return PolicyDecision::RequireApproval {
                kind: ApprovalKind::FileWrite,
                summary: format!("{tool_name} in global memory scope requires approval"),
                details: details.clone(),
            };
        }
        PolicyDecision::Allow
    }
}
