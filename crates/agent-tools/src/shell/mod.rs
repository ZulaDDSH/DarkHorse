pub mod backend;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_core::truncation::{collapse_ansi_and_spinners, truncate_head_tail};
use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ExecutionBackendConfig, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::fs::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, resolve_workspace_path};

pub use backend::{
    ContainerBackend, DynamicBackend, ExecutionBackend, LocalBackend, ShellExecRequest,
    ShellRawOutput, SshBackend, backend_from_config,
};

pub const DEFAULT_SHELL_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone)]
pub struct ShellExecTool {
    default_timeout_ms: u64,
    max_bytes: usize,
    max_lines: usize,
    backend: Arc<dyn ExecutionBackend>,
}

impl Default for ShellExecTool {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellExecTool {
    pub fn new() -> Self {
        Self {
            default_timeout_ms: DEFAULT_SHELL_TIMEOUT_MS,
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
            backend: Arc::new(LocalBackend),
        }
    }

    pub fn with_limits(default_timeout_ms: u64, max_bytes: usize, max_lines: usize) -> Self {
        Self {
            default_timeout_ms,
            max_bytes,
            max_lines,
            backend: Arc::new(LocalBackend),
        }
    }

    pub fn with_backend(mut self, backend: Arc<dyn ExecutionBackend>) -> Self {
        self.backend = backend;
        self
    }

    pub fn from_backend_config(config: &ExecutionBackendConfig) -> Result<Self, ToolsError> {
        let backend = backend_from_config(config)?;
        Ok(Self::new().with_backend(backend))
    }
}

#[derive(Debug, Deserialize)]
struct ShellExecInput {
    command: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    max_bytes: Option<usize>,
    #[serde(default)]
    max_lines: Option<usize>,
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[async_trait]
impl Tool for ShellExecTool {
    fn name(&self) -> &'static str {
        "shell_exec"
    }

    fn description(&self) -> &'static str {
        "Execute a shell command inside the workspace with a hard timeout and bounded stdout/stderr capture."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": { "type": "string", "description": "Shell command string to execute." },
                "cwd": { "type": "string", "description": "Optional working directory inside the workspace." },
                "timeout_ms": { "type": "integer", "minimum": 1, "description": "Hard timeout in milliseconds." },
                "env": {
                    "type": "object",
                    "additionalProperties": { "type": "string" },
                    "description": "Optional environment variables to inject."
                },
                "max_bytes": { "type": "integer", "minimum": 1 },
                "max_lines": { "type": "integer", "minimum": 1 }
            },
            "required": ["command"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::ShellCommand)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: ShellExecInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        if params.command.trim().is_empty() {
            return Err(
                ToolsError::InvalidInput("command cannot be empty".to_owned())
                    .into_core_error(self.name()),
            );
        }

        let cwd = match params.cwd.as_deref() {
            Some(sub) => resolve_workspace_path(&ctx.workspace_dir, sub)
                .map_err(|err| err.into_core_error(self.name()))?,
            None => ctx.workspace_dir.clone(),
        };

        let ctx_timeout_ms = u64::try_from(ctx.timeout.as_millis()).unwrap_or(u64::MAX);
        // The tool timeout must never exceed the policy timeout of the tool context.
        let timeout_ms = params
            .timeout_ms
            .unwrap_or(self.default_timeout_ms)
            .min(ctx_timeout_ms)
            .max(1);

        let req = ShellExecRequest {
            command: params.command,
            workspace_dir: ctx.workspace_dir.clone(),
            cwd,
            env: params.env,
            timeout: Duration::from_millis(timeout_ms),
        };

        let raw = self
            .backend
            .execute(&req)
            .await
            .map_err(|err| err.into_core_error(self.name()))?;

        let stdout_raw = String::from_utf8_lossy(&raw.stdout);
        let stderr_raw = String::from_utf8_lossy(&raw.stderr);
        let stdout_str = collapse_ansi_and_spinners(&stdout_raw);
        let stderr_str = collapse_ansi_and_spinners(&stderr_raw);

        let max_bytes = params.max_bytes.unwrap_or(self.max_bytes).max(1);
        let max_lines = params.max_lines.unwrap_or(self.max_lines).max(1);

        let out_trunc = truncate_head_tail(&stdout_str, max_bytes, max_lines);
        let err_trunc = truncate_head_tail(&stderr_str, max_bytes, max_lines);

        Ok(ToolOutputEnvelope {
            exit_code: raw.exit_code,
            duration_ms: elapsed_ms(started),
            truncated: raw.stdout_overflow
                || raw.stderr_overflow
                || out_trunc.truncated
                || err_trunc.truncated,
            total_bytes: out_trunc.total_bytes.saturating_add(err_trunc.total_bytes),
            total_lines: out_trunc.total_lines.saturating_add(err_trunc.total_lines),
            stdout: out_trunc.content,
            stderr: err_trunc.content,
        })
    }
}
