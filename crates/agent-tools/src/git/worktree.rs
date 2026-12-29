use std::path::Path;
use std::time::Instant;

use agent_core::truncation::truncate_head_tail;
use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::fs::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, resolve_workspace_path};
use crate::git::{GitCommandOutput, elapsed_ms, run_git};

fn envelope(output: &GitCommandOutput, started: Instant) -> ToolOutputEnvelope {
    let out = truncate_head_tail(&output.stdout, DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES);
    let err = truncate_head_tail(&output.stderr, DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES);
    ToolOutputEnvelope {
        exit_code: output.exit_code,
        duration_ms: elapsed_ms(started),
        truncated: out.truncated || err.truncated,
        total_bytes: out.total_bytes.saturating_add(err.total_bytes),
        total_lines: out.total_lines.saturating_add(err.total_lines),
        stdout: out.content,
        stderr: err.content,
    }
}

async fn run_tool(
    tool: &str,
    action: &str,
    args: &[&str],
    ctx: &ToolContext,
) -> Result<ToolOutputEnvelope, CoreError> {
    let started = Instant::now();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let output = run_git(&ctx.workspace_dir, action, &args, ctx.timeout)
        .await
        .map_err(|err| err.into_core_error(tool))?;
    Ok(envelope(&output, started))
}

#[derive(Debug, Clone, Default)]
pub struct GitBranchListTool;

impl GitBranchListTool {
    pub const fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Tool for GitBranchListTool {
    fn name(&self) -> &'static str {
        "git_branch_list"
    }

    fn description(&self) -> &'static str {
        "List local and remote-tracking git branches of the workspace repository."
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        _input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let args = ["branch", "--all", "--no-color", "--no-column"];
        run_tool(self.name(), "branch", &args, ctx).await
    }
}

#[derive(Debug, Clone, Default)]
pub struct GitWorktreeListTool;

impl GitWorktreeListTool {
    pub const fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Tool for GitWorktreeListTool {
    fn name(&self) -> &'static str {
        "git_worktree_list"
    }

    fn description(&self) -> &'static str {
        "List git worktrees of the workspace repository in porcelain format."
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        _input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let args = ["worktree", "list", "--porcelain"];
        run_tool(self.name(), "worktree list", &args, ctx).await
    }
}

#[derive(Debug, Deserialize)]
struct GitWorktreeAddInput {
    path: String,
    branch: String,
}

/// Returns the validated worktree path, relative to the workspace, and branch.
fn worktree_add_target(input: Value, workspace: &Path) -> Result<(String, String), ToolsError> {
    let params: GitWorktreeAddInput =
        serde_json::from_value(input).map_err(|err| ToolsError::InvalidInput(err.to_string()))?;
    if params.branch.is_empty() || params.branch.starts_with('-') {
        return Err(ToolsError::InvalidInput(
            "branch must be non-empty and cannot start with '-'".to_owned(),
        ));
    }
    let root = workspace.canonicalize()?;
    let resolved = resolve_workspace_path(workspace, &params.path)?;
    let relative = resolved
        .strip_prefix(&root)
        .ok()
        .filter(|rel| !rel.as_os_str().is_empty())
        .ok_or_else(|| {
            ToolsError::InvalidInput(
                "worktree path must be a directory below the workspace root".to_owned(),
            )
        })?;
    Ok((relative.to_string_lossy().into_owned(), params.branch))
}

#[derive(Debug, Clone, Default)]
pub struct GitWorktreeAddTool;

impl GitWorktreeAddTool {
    pub const fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Tool for GitWorktreeAddTool {
    fn name(&self) -> &'static str {
        "git_worktree_add"
    }

    fn description(&self) -> &'static str {
        "Create a new branch from HEAD and check it out in a new worktree inside the workspace."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "New worktree directory inside the workspace." },
                "branch": { "type": "string", "description": "Name of the branch to create." }
            },
            "required": ["path", "branch"]
        })
    }

    // Mutating: the write policy is evaluated against `path`.
    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let (path, branch) = worktree_add_target(input, &ctx.workspace_dir)
            .map_err(|err| err.into_core_error(self.name()))?;
        // Repository hooks would run outside the approved file write.
        let args = [
            "-c",
            "core.hooksPath=/dev/null",
            "worktree",
            "add",
            "-b",
            branch.as_str(),
            "--",
            path.as_str(),
            "HEAD",
        ];
        run_tool(self.name(), "worktree add", &args, ctx).await
    }
}
