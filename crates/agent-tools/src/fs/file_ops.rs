use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use agent_core::truncation::truncate_head_tail;
use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::fs;
use tokio::io::AsyncReadExt;

use crate::error::ToolsError;
use crate::fs::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, elapsed_ms, resolve_workspace_path};

/// Largest prefix of a file that `read_file` loads into memory.
const MAX_READ_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Rejects FIFOs, devices and directories before opening: opening a FIFO
/// blocks until a writer appears, and devices can stream forever.
async fn ensure_regular_file(path: &Path) -> Result<(), ToolsError> {
    let meta = fs::metadata(path).await?;
    if !meta.is_file() {
        return Err(ToolsError::InvalidInput(format!(
            "`{}` is not a regular file",
            path.display()
        )));
    }
    Ok(())
}

/// Reads at most `cap` bytes of a regular UTF-8 file. A larger file is cut
/// at `cap` and a marker line records how much was left unread.
async fn read_text_capped(path: &Path, cap: usize) -> Result<String, ToolsError> {
    ensure_regular_file(path).await?;
    let file = fs::File::open(path).await?;
    let total = file.metadata().await?.len();
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).await?;
    if bytes.len() <= cap {
        return String::from_utf8(bytes).map_err(|err| {
            ToolsError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, err))
        });
    }
    bytes.truncate(cap);
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    let _ = write!(
        text,
        "... [file truncated: read {cap} of {total} bytes] ..."
    );
    Ok(text)
}

#[derive(Debug, Clone, Default)]
pub struct ReadFileTool {
    max_bytes: usize,
    max_lines: usize,
}

impl ReadFileTool {
    pub const fn new() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
        }
    }

    pub const fn with_limits(max_bytes: usize, max_lines: usize) -> Self {
        Self {
            max_bytes,
            max_lines,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ReadFileInput {
    path: String,
    #[serde(default)]
    start_line: Option<usize>,
    #[serde(default)]
    end_line: Option<usize>,
    #[serde(default)]
    max_bytes: Option<usize>,
    #[serde(default)]
    max_lines: Option<usize>,
}

#[async_trait]
impl Tool for ReadFileTool {
    fn name(&self) -> &'static str {
        "read_file"
    }

    fn description(&self) -> &'static str {
        "Read a UTF-8 text file inside the workspace with optional 1-based inclusive line range and bounded output."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Workspace-relative or absolute path inside the workspace." },
                "start_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based inclusive start line." },
                "end_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based inclusive end line." },
                "max_bytes": { "type": "integer", "minimum": 1, "description": "Optional maximum bytes to return." },
                "max_lines": { "type": "integer", "minimum": 1, "description": "Optional maximum lines to return." }
            },
            "required": ["path"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: ReadFileInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        if let Some(start) = params.start_line
            && start == 0
        {
            return Err(
                ToolsError::InvalidInput("start_line must be >= 1".to_owned())
                    .into_core_error(self.name()),
            );
        }
        if let (Some(start), Some(end)) = (params.start_line, params.end_line)
            && end < start
        {
            return Err(
                ToolsError::InvalidInput("end_line must be >= start_line".to_owned())
                    .into_core_error(self.name()),
            );
        }

        let resolved = resolve_workspace_path(&ctx.workspace_dir, &params.path)
            .map_err(|err| err.into_core_error(self.name()))?;

        let content = read_text_capped(&resolved, MAX_READ_FILE_BYTES)
            .await
            .map_err(|err| err.into_core_error(self.name()))?;

        let selected = if params.start_line.is_some() || params.end_line.is_some() {
            let lines: Vec<&str> = content.lines().collect();
            let start_idx = params.start_line.unwrap_or(1).saturating_sub(1);
            let end_idx = params
                .end_line
                .map_or(lines.len(), |end| end.min(lines.len()));
            if start_idx >= lines.len() || start_idx >= end_idx {
                String::new()
            } else {
                lines[start_idx..end_idx].join("\n")
            }
        } else {
            content
        };

        let max_bytes = params.max_bytes.unwrap_or(self.max_bytes).max(1);
        let max_lines = params.max_lines.unwrap_or(self.max_lines).max(1);
        let truncated = truncate_head_tail(&selected, max_bytes, max_lines);

        Ok(ToolOutputEnvelope {
            exit_code: Some(0),
            duration_ms: elapsed_ms(started),
            truncated: truncated.truncated,
            total_bytes: truncated.total_bytes,
            total_lines: truncated.total_lines,
            stdout: truncated.content,
            stderr: String::new(),
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct WriteFileTool;

impl WriteFileTool {
    pub const fn new() -> Self {
        Self
    }
}

#[derive(Debug, Deserialize)]
struct WriteFileInput {
    path: String,
    content: String,
    #[serde(default = "default_true")]
    create_dirs: bool,
}

const fn default_true() -> bool {
    true
}

#[async_trait]
impl Tool for WriteFileTool {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Create or overwrite a UTF-8 file inside the workspace."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Workspace-relative or absolute path inside the workspace." },
                "content": { "type": "string", "description": "Full text content to write to the file." },
                "create_dirs": { "type": "boolean", "default": true, "description": "Create missing parent directories." }
            },
            "required": ["path", "content"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: WriteFileInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        let resolved = resolve_workspace_path(&ctx.workspace_dir, &params.path)
            .map_err(|err| err.into_core_error(self.name()))?;

        if params.create_dirs
            && let Some(parent) = resolved.parent()
        {
            fs::create_dir_all(parent)
                .await
                .map_err(|err| ToolsError::Io(err).into_core_error(self.name()))?;
        }

        let byte_count = params.content.len();
        let line_count = params.content.lines().count();
        fs::write(&resolved, params.content.as_bytes())
            .await
            .map_err(|err| ToolsError::Io(err).into_core_error(self.name()))?;

        let summary = format!(
            "wrote {byte_count} bytes ({line_count} lines) to {}",
            params.path
        );
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            elapsed_ms(started),
            summary,
            String::new(),
        ))
    }
}

#[derive(Debug, Clone, Default)]
pub struct EditFileTool;

impl EditFileTool {
    pub const fn new() -> Self {
        Self
    }
}

#[derive(Debug, Deserialize)]
struct EditFileInput {
    path: String,
    #[serde(alias = "target")]
    old_text: String,
    #[serde(alias = "replacement")]
    new_text: String,
    #[serde(default)]
    replace_all: bool,
}

#[async_trait]
impl Tool for EditFileTool {
    fn name(&self) -> &'static str {
        "edit_file"
    }

    fn description(&self) -> &'static str {
        "Surgically search and replace text in a workspace file. Fails if the target is missing or ambiguous without replace_all."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Workspace-relative or absolute path inside the workspace." },
                "old_text": { "type": "string", "description": "Exact text to find." },
                "new_text": { "type": "string", "description": "Replacement text." },
                "replace_all": { "type": "boolean", "default": false, "description": "Replace all occurrences instead of requiring a single match." }
            },
            "required": ["path", "old_text", "new_text"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: EditFileInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        if params.old_text.is_empty() {
            return Err(
                ToolsError::InvalidInput("old_text cannot be empty".to_owned())
                    .into_core_error(self.name()),
            );
        }

        let resolved = resolve_workspace_path(&ctx.workspace_dir, &params.path)
            .map_err(|err| err.into_core_error(self.name()))?;

        ensure_regular_file(&resolved)
            .await
            .map_err(|err| err.into_core_error(self.name()))?;
        let content = fs::read_to_string(&resolved)
            .await
            .map_err(|err| ToolsError::Io(err).into_core_error(self.name()))?;

        let match_count = content.matches(&params.old_text).count();
        if match_count == 0 {
            return Err(ToolsError::TargetNotFound { path: resolved }.into_core_error(self.name()));
        }
        if match_count > 1 && !params.replace_all {
            return Err(ToolsError::AmbiguousTarget {
                path: resolved,
                matches: match_count,
            }
            .into_core_error(self.name()));
        }

        let updated = if params.replace_all {
            content.replace(&params.old_text, &params.new_text)
        } else {
            content.replacen(&params.old_text, &params.new_text, 1)
        };

        fs::write(&resolved, updated.as_bytes())
            .await
            .map_err(|err| ToolsError::Io(err).into_core_error(self.name()))?;

        let replaced = if params.replace_all { match_count } else { 1 };
        let summary = format!("replaced {replaced} occurrence(s) in {}", params.path);
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            elapsed_ms(started),
            summary,
            String::new(),
        ))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::read_text_capped;

    #[tokio::test]
    async fn read_is_capped_and_marks_truncation() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("big.txt");
        std::fs::write(&path, "a".repeat(100)).expect("write");

        let full = read_text_capped(&path, 100).await.expect("read");
        assert_eq!(full, "a".repeat(100));

        let capped = read_text_capped(&path, 10).await.expect("read");
        assert!(capped.starts_with(&"a".repeat(10)));
        assert!(capped.contains("read 10 of 100 bytes"), "{capped}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fifo_is_rejected_without_blocking() {
        let dir = tempfile::tempdir().expect("dir");
        let fifo = dir.path().join("pipe");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo");
        assert!(status.success());

        let res = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            read_text_capped(&fifo, 1024),
        )
        .await
        .expect("read_file must not block on a FIFO");
        assert!(res.is_err());
    }
}
