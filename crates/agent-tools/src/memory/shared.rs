use std::path::PathBuf;
use std::time::Instant;

use agent_core::truncation::truncate_head_tail;
use agent_core::{
    CoreError, DEFAULT_MAX_PINNED_BLOCK_BYTES, MemoryStore, ToolContext, default_global_memory_dir,
    project_memory_dir,
};
use agent_protocol::ToolOutputEnvelope;
use serde_json::Value;

use crate::error::ToolsError;
use crate::fs::elapsed_ms;

pub const DEFAULT_MEMORY_SEARCH_LIMIT: usize = 10;
pub const DEFAULT_MEMORY_OUTPUT_BYTES: usize = 32 * 1024;
pub const DEFAULT_MEMORY_OUTPUT_LINES: usize = 500;

pub(crate) fn build_store(
    global_dir: Option<&PathBuf>,
    ctx: &ToolContext,
    max_content_bytes: usize,
    max_snippet_bytes: usize,
) -> MemoryStore {
    let global = global_dir
        .cloned()
        .unwrap_or_else(default_global_memory_dir);
    let project = Some(project_memory_dir(&ctx.workspace_dir));
    MemoryStore::new(global, project).with_limits(
        max_content_bytes,
        max_snippet_bytes,
        DEFAULT_MAX_PINNED_BLOCK_BYTES,
    )
}

pub(crate) fn bounded_json_envelope(
    started: Instant,
    payload: &Value,
    tool_name: &str,
) -> Result<ToolOutputEnvelope, CoreError> {
    let serialized = serde_json::to_string_pretty(payload)
        .map_err(|err| ToolsError::Serialization(err).into_core_error(tool_name))?;
    let truncated = truncate_head_tail(
        &serialized,
        DEFAULT_MEMORY_OUTPUT_BYTES,
        DEFAULT_MEMORY_OUTPUT_LINES,
    );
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
