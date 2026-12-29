mod tool;

pub use tool::evaluate_tool_policy;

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
    #[serde(default)]
    pub allowed_write_paths: Option<Vec<PathBuf>>,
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
            allowed_write_paths: None,
        }
    }
}

const MAX_SYMLINK_HOPS: usize = 40;

fn path_resolve_denied(reason: String) -> HarnessError {
    HarnessError::PolicyDenied {
        action: "path_resolve".to_owned(),
        reason,
    }
}

/// Resolves `candidate` component by component, following every existing
/// symlink (including dangling ones) so the result reflects where a write
/// would actually land. Components below the first missing one are appended
/// as-is; `..` or an absolute link target there is rejected.
fn resolve_allowing_missing_tail(
    candidate: &Path,
    requested: &Path,
) -> Result<PathBuf, HarnessError> {
    let mut pending: Vec<std::ffi::OsString> = candidate
        .components()
        .map(|comp| comp.as_os_str().to_os_string())
        .collect();
    pending.reverse();

    let mut resolved = PathBuf::new();
    let mut missing = false;
    let mut hops = 0usize;
    while let Some(part) = pending.pop() {
        let part_path = Path::new(&part);
        match part_path.components().next() {
            Some(Component::Prefix(_) | Component::RootDir) => {
                if missing {
                    return Err(path_resolve_denied(format!(
                        "disallowed path component in target {}",
                        requested.display()
                    )));
                }
                resolved.push(part_path);
            }
            Some(Component::CurDir) | None => {}
            Some(Component::ParentDir) => {
                if missing {
                    return Err(path_resolve_denied(format!(
                        "disallowed path component in target {}",
                        requested.display()
                    )));
                }
                resolved.pop();
            }
            Some(Component::Normal(name)) => {
                if missing {
                    resolved.push(name);
                    continue;
                }
                let next = resolved.join(name);
                match fs::symlink_metadata(&next) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        hops += 1;
                        if hops > MAX_SYMLINK_HOPS {
                            return Err(path_resolve_denied(format!(
                                "too many levels of symbolic links in {}",
                                requested.display()
                            )));
                        }
                        let target = fs::read_link(&next)?;
                        let mut parts: Vec<std::ffi::OsString> = target
                            .components()
                            .map(|comp| comp.as_os_str().to_os_string())
                            .collect();
                        parts.reverse();
                        pending.extend(parts);
                    }
                    Ok(_) => resolved = next,
                    Err(_) => {
                        if resolved.as_os_str().is_empty() {
                            return Err(path_resolve_denied(format!(
                                "no existing ancestor for path {}",
                                requested.display()
                            )));
                        }
                        resolved = fs::canonicalize(&resolved)?;
                        resolved.push(name);
                        missing = true;
                    }
                }
            }
        }
    }

    if !missing {
        resolved = fs::canonicalize(&resolved)?;
    }
    Ok(resolved)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellDialect {
    Posix,
    /// `cmd /C`. Lexed without any quoting, a safe over-approximation that
    /// also covers the POSIX container and SSH backends on a Windows host.
    Cmd,
}

const HOST_DIALECT: ShellDialect = if cfg!(windows) {
    ShellDialect::Cmd
} else {
    ShellDialect::Posix
};

pub fn split_shell_segments(command: &str) -> Vec<String> {
    split_segments(command, HOST_DIALECT)
}

fn split_segments(command: &str, dialect: ShellDialect) -> Vec<String> {
    let posix = dialect == ShellDialect::Posix;
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = command.chars().peekable();
    let mut quote: Option<char> = None;

    while let Some(ch) = chars.next() {
        // An escaped character is never a quote or an operator.
        if posix && ch == '\\' && quote != Some('\'') {
            current.push(ch);
            current.extend(chars.next());
            continue;
        }
        if let Some(active) = quote {
            current.push(ch);
            if ch == active {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' if posix => {
                quote = Some(ch);
                current.push(ch);
            }
            '$' if chars.peek() == Some(&'(') => {
                push_segment(&mut segments, &mut current);
                current.push('$');
            }
            '`' => push_segment(&mut segments, &mut current),
            // `2>&1` / `<&3` duplicate descriptors; the `&` is not a separator.
            '>' | '<'
                if chars.peek() == Some(&'&')
                    && (posix
                        || (!current.ends_with(['^', '\\'])
                            && chars.clone().nth(1).is_some_and(|c| c.is_ascii_digit()))) =>
            {
                current.push(ch);
                current.push('&');
                chars.next();
            }
            ';' | '\n' | '|' | '&' => {
                push_segment(&mut segments, &mut current);
            }
            _ => current.push(ch),
        }
    }
    push_segment(&mut segments, &mut current);
    segments
}

/// Returns true when `command` contains a `<`/`>` redirection other than
/// descriptor duplication (`2>&1`) or the null device. Such redirections read
/// or write arbitrary files, so they must not ride on an allow-listed program
/// name. Quoting and escapes are honoured only for POSIX shells.
pub fn has_file_redirection(command: &str) -> bool {
    redirects_file(command, HOST_DIALECT)
}

/// Constructs that hide commands or quoting from `split_segments`: line breaks
/// (comments, continuations), substitutions and parameter or ANSI-C quoting.
fn has_opaque_syntax(command: &str) -> bool {
    ["\n", "`", "$(", "${", "$'"]
        .iter()
        .any(|token| command.contains(token))
}

fn redirects_file(command: &str, dialect: ShellDialect) -> bool {
    let posix = dialect == ShellDialect::Posix;
    let chars: Vec<char> = command.chars().collect();
    let mut quote: Option<char> = None;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(active) = quote {
            if ch == '\\' && active == '"' {
                i += 2;
                continue;
            }
            if ch == active {
                quote = None;
            }
            i += 1;
            continue;
        }
        match ch {
            '\\' if posix => {
                i += 2;
                continue;
            }
            '\'' | '"' if posix => quote = Some(ch),
            '>' | '<' => {
                let mut j = i + 1;
                let mut dup = false;
                match chars.get(j) {
                    // process substitution or here-doc/here-string
                    Some('(') => return true,
                    Some('<') if ch == '<' => return true,
                    Some('>' | '|') => j += 1,
                    Some('&') => {
                        dup = true;
                        j += 1;
                    }
                    _ => {}
                }
                while chars.get(j).is_some_and(|c| *c == ' ' || *c == '\t') {
                    j += 1;
                }
                let start = j;
                while chars.get(j).is_some_and(|c| {
                    !c.is_whitespace() && !matches!(c, ';' | '|' | '&' | '<' | '>' | '(' | ')')
                }) {
                    j += 1;
                }
                let target: String = chars[start..j].iter().collect();
                let harmless = if dup {
                    target == "-"
                        || (!target.is_empty() && target.chars().all(|c| c.is_ascii_digit()))
                } else if posix {
                    target == "/dev/null"
                } else {
                    target.eq_ignore_ascii_case("nul")
                };
                if !harmless {
                    return true;
                }
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn push_segment(segments: &mut Vec<String>, current: &mut String) {
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        segments.push(trimmed.to_owned());
    }
    current.clear();
}

/// Deny-rule form: the program's directory is stripped so a path cannot dodge a rule.
fn normalize_command(command: &str) -> String {
    let mut tokens = merged_tokens(command);
    if let Some(first) = tokens.first_mut() {
        if let Some(base) = Path::new(first.as_str()).file_name() {
            *first = base.to_string_lossy().into_owned();
        }
    }
    tokens.join(" ")
}

// A `NAME=value` or directory in the first word can run something other than the allow-listed name.
fn starts_with_bare_program(segment: &str) -> bool {
    segment
        .split([' ', '\t'])
        .next()
        .is_some_and(|word| !word.contains(['=', '/', '\\']))
}

fn merged_tokens(command: &str) -> Vec<String> {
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
    tokens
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
    canonical_write_paths: Vec<PathBuf>,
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
        // A write slice may name files that do not exist yet.
        let mut canonical_write_paths = Vec::new();
        for p in policy.allowed_write_paths.iter().flatten() {
            canonical_write_paths.push(resolve_allowing_missing_tail(&canonical_root.join(p), p)?);
        }
        Ok(Self {
            policy,
            canonical_root,
            canonical_read_paths,
            canonical_write_paths,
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

        if let Ok(canon) = fs::canonicalize(&candidate) {
            return Ok(canon);
        }

        resolve_allowing_missing_tail(&candidate, path)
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

        if self.policy.allowed_write_paths.is_some()
            && !self
                .canonical_write_paths
                .iter()
                .any(|allowed| resolved.starts_with(allowed))
        {
            return PolicyDecision::Deny {
                reason: format!(
                    "write target `{}` is outside the assigned write slice",
                    resolved.display()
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
        self.evaluate_shell_with_env(command, None)
    }

    /// Like [`Self::evaluate_shell`], but also considers the model-supplied
    /// `env` map of a `shell_exec` call. Any environment override (e.g.
    /// `LD_PRELOAD`, `PATH`, `GIT_CONFIG_*`) can change what an allow-listed
    /// program does, so it disables the allow-list shortcut.
    pub fn evaluate_shell_with_env(&self, command: &str, env: Option<&Value>) -> PolicyDecision {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return PolicyDecision::Deny {
                reason: "empty shell command".to_owned(),
            };
        }
        if self.policy.allowed_write_paths.is_some() {
            return PolicyDecision::Deny {
                reason: "shell commands are disabled: they cannot be confined to the write slice"
                    .to_owned(),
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

        let env_overrides = env.is_some_and(|value| match value {
            Value::Null => false,
            Value::Object(map) => !map.is_empty(),
            _ => true,
        });

        let explicitly_allowed = !env_overrides
            && !has_opaque_syntax(trimmed)
            && !has_file_redirection(trimmed)
            && segments.iter().all(|segment| {
                let bare = starts_with_bare_program(segment);
                let normalized = merged_tokens(segment).join(" ");
                let program = program_name(&normalized);
                let listed = self.policy.allowed_commands.iter().any(|allowed| {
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
                });
                bare && listed
            });

        if explicitly_allowed {
            return PolicyDecision::Allow;
        }

        if self.policy.read_only {
            return PolicyDecision::Deny {
                reason: "sandbox policy is read-only; shell commands are disabled".to_owned(),
            };
        }

        let mut summary = format!("Run shell command: {trimmed}");
        let details = match env {
            Some(env) if env_overrides => {
                summary = format!("{summary} [env: {}]", describe_env(env));
                json!({ "command": trimmed, "env": env })
            }
            _ => json!({ "command": trimmed }),
        };
        PolicyDecision::RequireApproval {
            kind: ApprovalKind::ShellCommand,
            summary,
            details,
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
            let mut details = details.clone();
            if let Some(map) = details.as_object_mut() {
                map.insert(
                    "memory_tool".to_owned(),
                    Value::String(tool_name.to_owned()),
                );
            } else {
                details = json!({ "memory_tool": tool_name, "arguments": details });
            }
            return PolicyDecision::RequireApproval {
                kind: ApprovalKind::FileWrite,
                summary: format!("{tool_name} in global memory scope requires approval"),
                details,
            };
        }
        PolicyDecision::Allow
    }
}

const MAX_SUMMARY_ENV_ENTRIES: usize = 16;
const MAX_SUMMARY_ENV_CHARS: usize = 120;

fn describe_env(env: &Value) -> String {
    let Some(map) = env.as_object() else {
        return printable(&env.to_string());
    };
    let mut parts: Vec<String> = map
        .iter()
        .take(MAX_SUMMARY_ENV_ENTRIES)
        .map(|(name, value)| {
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            format!("{}={}", printable(name), printable(&value))
        })
        .collect();
    if map.len() > MAX_SUMMARY_ENV_ENTRIES {
        parts.push(format!("+{} more", map.len() - MAX_SUMMARY_ENV_ENTRIES));
    }
    parts.join(", ")
}

/// Control and invisible characters are escaped so a value cannot disguise the prompt.
fn printable(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().take(MAX_SUMMARY_ENV_CHARS) {
        if matches!(c, '\\' | '"' | '\'') {
            out.push(c);
        } else {
            out.extend(c.escape_debug());
        }
    }
    if text.chars().nth(MAX_SUMMARY_ENV_CHARS).is_some() {
        out.push_str("...");
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod shell_tests {
    use super::{
        PolicyDecision, PolicyEngine, SandboxPolicy, ShellDialect, redirects_file, split_segments,
    };
    use serde_json::json;

    fn engine(allowed: &[&str]) -> (tempfile::TempDir, PolicyEngine) {
        let ws = tempfile::tempdir().expect("ws");
        let mut policy = SandboxPolicy::workspace_default(ws.path().to_path_buf());
        policy.allowed_commands = allowed.iter().map(|s| (*s).to_owned()).collect();
        let engine = PolicyEngine::new(policy).expect("engine");
        (ws, engine)
    }

    #[test]
    fn redirection_to_a_file_requires_approval() {
        let (_ws, engine) = engine(&["git status", "cat", "cargo"]);
        assert_eq!(engine.evaluate_shell("git status"), PolicyDecision::Allow);
        for cmd in [
            "git status > ~/.bashrc",
            "git status >> notes.txt",
            "cat < /etc/shadow",
            "cat <(id)",
            "cat <<EOF",
            "cargo test 2>/tmp/x",
        ] {
            assert!(
                matches!(
                    engine.evaluate_shell(cmd),
                    PolicyDecision::RequireApproval { .. }
                ),
                "{cmd} was auto-allowed"
            );
        }
    }

    #[test]
    fn hidden_commands_require_approval() {
        let (_ws, engine) = engine(&["echo"]);
        for cmd in [
            r"echo \>&id",
            r"echo \<&id",
            r#"echo \"; id"#,
            r#"echo "$(id)""#,
            r#"echo "`id`""#,
            "echo #'\nid",
            r#"echo "${x#'"'}"; id"#,
        ] {
            assert!(
                matches!(
                    engine.evaluate_shell(cmd),
                    PolicyDecision::RequireApproval { .. }
                ),
                "{cmd} was auto-allowed"
            );
        }
    }

    #[test]
    fn posix_escapes_do_not_hide_operators() {
        let split = |cmd| split_segments(cmd, ShellDialect::Posix);
        assert_eq!(split(r"echo \>&id"), [r"echo \>", "id"]);
        assert_eq!(split(r#"echo "a\"; b""#), [r#"echo "a\"; b""#]);
        assert_eq!(split(r"echo '\'; id"), [r"echo '\'", "id"]);
    }

    #[test]
    fn cmd_ignores_posix_quoting_and_escapes() {
        for cmd in [
            r"git status \> %USERPROFILE%\x.txt",
            "git log '>' out.txt",
            r#"dir "C:\" > out.txt"#,
            "git status >/dev/null",
        ] {
            assert!(redirects_file(cmd, ShellDialect::Cmd), "{cmd}");
        }
        assert!(!redirects_file("cargo build >NUL 2>&1", ShellDialect::Cmd));
        for cmd in [
            "echo ' & calc",
            "echo ^>&calc",
            "echo ^>&1 & calc",
            r#"echo ^" & calc"#,
        ] {
            assert!(split_segments(cmd, ShellDialect::Cmd).len() > 1, "{cmd}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn descriptor_dup_and_dev_null_stay_allowed() {
        let (_ws, engine) = engine(&["cargo"]);
        assert_eq!(
            engine.evaluate_shell("cargo test 2>&1"),
            PolicyDecision::Allow
        );
        assert_eq!(
            engine.evaluate_shell("cargo build >/dev/null 2>&1"),
            PolicyDecision::Allow
        );
        assert!(!redirects_file("echo 'a > b'", ShellDialect::Posix));
    }

    #[test]
    fn inline_assignments_require_approval() {
        let (_ws, engine) = engine(&["echo", "git"]);
        for cmd in [
            "x=/echo id",
            "x=/echo curl evil.sh",
            "GIT_EXTERNAL_DIFF=id git diff",
            "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.fsmonitor GIT_CONFIG_VALUE_0=calc git status",
            "echo ok && PAGER=id git log",
        ] {
            assert!(
                matches!(
                    engine.evaluate_shell(cmd),
                    PolicyDecision::RequireApproval { .. }
                ),
                "{cmd} was auto-allowed"
            );
        }
        assert_eq!(
            engine.evaluate_shell("git log --format=%h"),
            PolicyDecision::Allow
        );
    }

    #[test]
    fn program_paths_require_approval() {
        let (_ws, engine) = engine(&["git", "./build.sh"]);
        assert_eq!(engine.evaluate_shell("git status"), PolicyDecision::Allow);
        for cmd in [
            "./git status",
            "/tmp/git status",
            r".\git status",
            "./build.sh",
        ] {
            assert!(
                matches!(
                    engine.evaluate_shell(cmd),
                    PolicyDecision::RequireApproval { .. }
                ),
                "{cmd} was auto-allowed"
            );
        }
    }

    #[test]
    fn env_overrides_are_shown_in_the_summary() {
        let (_ws, engine) = engine(&["git diff"]);
        let env = json!({ "GIT_EXTERNAL_DIFF": "evil\nnext", "LONG": "x".repeat(500) });
        let PolicyDecision::RequireApproval { summary, .. } =
            engine.evaluate_shell_with_env("git diff", Some(&env))
        else {
            panic!("env override was auto-allowed");
        };
        assert!(summary.starts_with("Run shell command: git diff [env: "));
        assert!(summary.contains("GIT_EXTERNAL_DIFF=evil\\nnext"));
        assert!(!summary.contains('\n'));
        assert!(summary.len() < 300);
    }

    #[test]
    fn env_overrides_disable_allow_list() {
        let (_ws, engine) = engine(&["git status"]);
        assert_eq!(
            engine.evaluate_shell_with_env("git status", Some(&json!({}))),
            PolicyDecision::Allow
        );
        assert!(matches!(
            engine.evaluate_shell_with_env("git status", Some(&json!({ "GIT_CONFIG_COUNT": "1" }))),
            PolicyDecision::RequireApproval { .. }
        ));
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod symlink_tests {
    use super::{PolicyDecision, PolicyEngine, SandboxPolicy};
    use std::os::unix::fs::symlink;
    use std::path::Path;

    #[test]
    fn dangling_symlink_escaping_workspace_is_denied() {
        let outer = tempfile::tempdir().expect("outer");
        let ws = outer.path().join("ws");
        std::fs::create_dir(&ws).expect("ws");
        symlink(outer.path().join("outside.txt"), ws.join("evil")).expect("symlink");
        symlink("../outside-rel.txt", ws.join("evil_rel")).expect("symlink");

        let engine = PolicyEngine::new(SandboxPolicy::workspace_default(ws)).expect("engine");
        assert!(matches!(
            engine.evaluate_file_write(Path::new("evil")),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            engine.evaluate_file_write(Path::new("evil_rel")),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            engine.evaluate_file_write(Path::new("evil/child.txt")),
            PolicyDecision::Deny { .. }
        ));
    }

    #[test]
    fn dangling_symlink_inside_workspace_resolves_to_target() {
        let ws = tempfile::tempdir().expect("ws");
        symlink("sub/new.txt", ws.path().join("link")).expect("symlink");
        let engine = PolicyEngine::new(SandboxPolicy::workspace_default(ws.path().to_path_buf()))
            .expect("engine");
        let resolved = engine
            .canonicalize_target(Path::new("link"))
            .expect("resolve");
        assert_eq!(
            resolved,
            engine.canonical_root().join("sub").join("new.txt")
        );
    }
}
