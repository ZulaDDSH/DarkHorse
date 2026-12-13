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
                "rm -fr /".to_owned(),
                "rm --recursive --force /".to_owned(),
                "mkfs".to_owned(),
                "shutdown".to_owned(),
                "reboot".to_owned(),
            ],
            read_only: false,
            allowed_read_paths: None,
        }
    }
}

pub fn split_shell_segments(command: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = command.chars().peekable();
    let mut quote: Option<char> = None;

    while let Some(ch) = chars.next() {
        if let Some(active) = quote {
            current.push(ch);
            if ch == active {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                current.push(ch);
            }
            '$' if chars.peek() == Some(&'(') => {
                push_segment(&mut segments, &mut current);
                current.push('$');
            }
            '`' => push_segment(&mut segments, &mut current),
            ';' | '\n' | '|' | '&' => {
                push_segment(&mut segments, &mut current);
            }
            _ => current.push(ch),
        }
    }
    push_segment(&mut segments, &mut current);
    segments
}

fn push_segment(segments: &mut Vec<String>, current: &mut String) {
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        segments.push(trimmed.to_owned());
    }
    current.clear();
}

fn normalize_command(command: &str) -> String {
    let lowered = normalize_command_text(command);
    let mut tokens: Vec<String> = Vec::new();
    for raw in lowered.split_whitespace() {
        let token = raw.to_owned();
        let mergeable = token.starts_with('-')
            && !token.starts_with("--")
            && token.len() > 1
            && tokens.last().is_some_and(|last: &String| {
                last.starts_with('-')
                    && !last.starts_with("--")
                    && last.len() > 1
                    && !last.contains(' ')
            });
        if mergeable {
            let last = tokens.last_mut();
            if let Some(last) = last {
                last.push_str(&token);
                continue;
            }
        }
        tokens.push(token);
    }
    if let Some(first) = tokens.first_mut() {
        if let Some(base) = Path::new(first.as_str()).file_name() {
            *first = base.to_string_lossy().into_owned();
        }
    }
    tokens.join(" ")
}

fn normalize_command_text(command: &str) -> String {
    let mut normalized = String::new();
    for token in command.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        normalized.push_str(&token.to_ascii_lowercase());
    }
    normalized
}

fn program_name(normalized: &str) -> String {
    for token in normalized.split_whitespace() {
        if token.contains('=') && !token.starts_with('-') {
            continue;
        }
        return token.to_owned();
    }
    String::new()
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
            if paths.is_empty() {
                return Err(HarnessError::PolicyDenied {
                    action: "policy_load".to_owned(),
                    reason: "allowed_read_paths is empty; the sandbox would deny every read"
                        .to_owned(),
                });
            }
            for p in paths {
                canonical_read_paths.push(fs::canonicalize(p)?);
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

        if self.policy.allowed_read_paths.is_some() {
            return if self
                .canonical_read_paths
                .iter()
                .any(|allowed| resolved.starts_with(allowed))
            {
                PolicyDecision::Allow
            } else {
                PolicyDecision::Deny {
                    reason: format!(
                        "read target `{}` is outside the assigned read slice",
                        resolved.display()
                    ),
                }
            };
        }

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

        let segments = split_shell_segments(trimmed);
        if segments.is_empty() {
            return PolicyDecision::Deny {
                reason: "empty shell command".to_owned(),
            };
        }

        for segment in &segments {
            let normalized = normalize_command(segment);
            for denied in &self.policy.denied_commands {
                let denied_lower = normalize_command_text(denied);
                if !denied_lower.is_empty()
                    && (normalized.contains(&denied_lower)
                        || program_name(&normalized) == denied_lower)
                {
                    return PolicyDecision::Deny {
                        reason: format!("command matches denied rule `{denied}`"),
                    };
                }
            }
        }

        let explicitly_allowed = segments.iter().all(|segment| {
            let normalized = normalize_command(segment);
            let program = program_name(&normalized);
            self.policy.allowed_commands.iter().any(|allowed| {
                let allowed_lower = allowed.trim().to_ascii_lowercase();
                if allowed_lower.is_empty() {
                    return false;
                }
                if allowed_lower.contains(' ') {
                    normalized == allowed_lower
                        || normalized.starts_with(&format!("{allowed_lower} "))
                } else {
                    program == allowed_lower
                }
            })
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
