use std::time::Instant;

use agent_core::truncation::truncate_head_tail;
use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use globset::Glob;
use ignore::WalkBuilder;
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task;

use crate::error::ToolsError;
use crate::fs::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, DEFAULT_MAX_RESULTS, elapsed_ms, normalize_rel_slashes,
    resolve_workspace_path,
};

const MAX_GREP_MATCHES: usize = 10_000;
const MAX_GREP_BYTES: usize = 16 * 1024 * 1024;
const MAX_GREP_LINES: usize = 100_000;
const MAX_GREP_FILE_BYTES: u64 = 16 * 1024 * 1024;

fn bounded_limit(requested: usize, cap: usize) -> usize {
    requested.clamp(1, cap)
}

#[derive(Debug, Clone)]
pub struct GlobFilesTool {
    max_results: usize,
    max_bytes: usize,
}

impl Default for GlobFilesTool {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobFilesTool {
    pub const fn new() -> Self {
        Self {
            max_results: DEFAULT_MAX_RESULTS,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }

    pub const fn with_limits(max_results: usize, max_bytes: usize) -> Self {
        Self {
            max_results,
            max_bytes,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GlobFilesInput {
    pattern: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    max_results: Option<usize>,
}

#[async_trait]
impl Tool for GlobFilesTool {
    fn name(&self) -> &'static str {
        "glob_files"
    }

    fn description(&self) -> &'static str {
        "Find files matching a glob pattern inside the workspace while respecting .gitignore."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string", "description": "Glob pattern (e.g. '**/*.rs')." },
                "path": { "type": "string", "description": "Optional subdirectory inside the workspace." },
                "max_results": { "type": "integer", "minimum": 1, "description": "Maximum number of file paths to return." }
            },
            "required": ["pattern"]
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
        let params: GlobFilesInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        let matcher = Glob::new(&params.pattern)
            .map_err(|err| {
                ToolsError::InvalidPattern(err.to_string()).into_core_error(self.name())
            })?
            .compile_matcher();

        let search_root = match params.path.as_deref() {
            Some(sub) => resolve_workspace_path(&ctx.workspace_dir, sub)
                .map_err(|err| err.into_core_error(self.name()))?,
            None => ctx
                .workspace_dir
                .canonicalize()
                .unwrap_or_else(|_| ctx.workspace_dir.clone()),
        };

        let max_results = params.max_results.unwrap_or(self.max_results).max(1);
        let max_bytes = self.max_bytes;

        let (matched_paths, hit_cap) = task::spawn_blocking(move || {
            let mut found = Vec::new();
            let mut capped = false;
            let walker = WalkBuilder::new(&search_root)
                .hidden(false)
                .git_ignore(true)
                .git_global(true)
                .git_exclude(true)
                .require_git(false)
                .build();

            for entry in walker.flatten() {
                let entry_path = entry.path();
                if entry_path == search_root {
                    continue;
                }
                if entry.file_type().is_some_and(|ft| ft.is_dir()) {
                    continue;
                }
                let Ok(rel) = entry_path.strip_prefix(&search_root) else {
                    continue;
                };
                let rel_str = normalize_rel_slashes(rel);
                if matcher.is_match(&rel_str) {
                    found.push(rel_str);
                }
            }

            found.sort();
            if found.len() > max_results {
                found.truncate(max_results);
                capped = true;
            }
            (found, capped)
        })
        .await
        .map_err(|err| CoreError::ToolExecution {
            tool: self.name().to_owned(),
            message: format!("glob worker failed: {err}"),
        })?;

        let joined = matched_paths.join("\n");
        let truncated = truncate_head_tail(&joined, max_bytes, max_results.max(2));

        Ok(ToolOutputEnvelope {
            exit_code: Some(0),
            duration_ms: elapsed_ms(started),
            truncated: hit_cap || truncated.truncated,
            total_bytes: truncated.total_bytes,
            total_lines: truncated.total_lines,
            stdout: truncated.content,
            stderr: String::new(),
        })
    }
}

#[derive(Debug, Clone)]
#[allow(clippy::struct_field_names)]
pub struct GrepSearchTool {
    match_limit: usize,
    byte_limit: usize,
    line_limit: usize,
}

impl Default for GrepSearchTool {
    fn default() -> Self {
        Self::new()
    }
}

impl GrepSearchTool {
    pub const fn new() -> Self {
        Self {
            match_limit: DEFAULT_MAX_RESULTS,
            byte_limit: DEFAULT_MAX_BYTES,
            line_limit: DEFAULT_MAX_LINES,
        }
    }

    pub const fn with_limits(max_matches: usize, max_bytes: usize, max_lines: usize) -> Self {
        Self {
            match_limit: max_matches,
            byte_limit: max_bytes,
            line_limit: max_lines,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GrepSearchInput {
    pattern: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    glob: Option<String>,
    #[serde(default)]
    case_insensitive: bool,
    #[serde(default)]
    max_matches: Option<usize>,
    #[serde(default)]
    max_bytes: Option<usize>,
    #[serde(default)]
    max_lines: Option<usize>,
}

#[async_trait]
impl Tool for GrepSearchTool {
    fn name(&self) -> &'static str {
        "grep_search"
    }

    fn description(&self) -> &'static str {
        "Search text files in the workspace with a regular expression while respecting .gitignore."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string", "description": "Regular expression pattern to search for." },
                "path": { "type": "string", "description": "Optional file or subdirectory inside the workspace." },
                "glob": { "type": "string", "description": "Optional glob filter for file paths." },
                "case_insensitive": { "type": "boolean", "default": false },
                "max_matches": { "type": "integer", "minimum": 1 },
                "max_bytes": { "type": "integer", "minimum": 1 },
                "max_lines": { "type": "integer", "minimum": 1 }
            },
            "required": ["pattern"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    #[allow(clippy::too_many_lines)]
    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: GrepSearchInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        let regex = RegexBuilder::new(&params.pattern)
            .case_insensitive(params.case_insensitive)
            .build()
            .map_err(|err| {
                ToolsError::InvalidPattern(err.to_string()).into_core_error(self.name())
            })?;

        let file_matcher = match params.glob.as_deref() {
            Some(pattern) => Some(
                Glob::new(pattern)
                    .map_err(|err| {
                        ToolsError::InvalidPattern(err.to_string()).into_core_error(self.name())
                    })?
                    .compile_matcher(),
            ),
            None => None,
        };

        let search_root = match params.path.as_deref() {
            Some(sub) => resolve_workspace_path(&ctx.workspace_dir, sub)
                .map_err(|err| err.into_core_error(self.name()))?,
            None => ctx
                .workspace_dir
                .canonicalize()
                .unwrap_or_else(|_| ctx.workspace_dir.clone()),
        };

        let max_matches = bounded_limit(
            params.max_matches.unwrap_or(self.match_limit),
            MAX_GREP_MATCHES,
        );
        let max_bytes = bounded_limit(params.max_bytes.unwrap_or(self.byte_limit), MAX_GREP_BYTES);
        let max_lines = bounded_limit(params.max_lines.unwrap_or(self.line_limit), MAX_GREP_LINES);

        let (lines, hit_cap) = task::spawn_blocking(move || {
            let mut results = Vec::new();
            let mut capped = false;
            let walker = WalkBuilder::new(&search_root)
                .hidden(false)
                .git_ignore(true)
                .git_global(true)
                .git_exclude(true)
                .require_git(false)
                .sort_by_file_path(Ord::cmp)
                .build();

            for entry in walker.flatten() {
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let path = entry.path();
                let rel_str = path
                    .strip_prefix(&search_root)
                    .map_or_else(|_| normalize_rel_slashes(path), normalize_rel_slashes);

                if let Some(ref matcher) = file_matcher
                    && !matcher.is_match(&rel_str)
                {
                    continue;
                }

                let Ok(meta) = std::fs::metadata(path) else {
                    continue;
                };
                if meta.len() > MAX_GREP_FILE_BYTES {
                    continue;
                }
                let Ok(bytes) = std::fs::read(path) else {
                    continue;
                };
                if bytes.contains(&0) {
                    continue;
                }
                let Ok(text) = String::from_utf8(bytes) else {
                    continue;
                };

                for (idx, line) in text.lines().enumerate() {
                    if regex.is_match(line) {
                        if results.len() >= max_matches {
                            capped = true;
                            return (results, capped);
                        }
                        let line_no = idx + 1;
                        results.push(format!("{rel_str}:{line_no}:{line}"));
                    }
                }
            }

            (results, capped)
        })
        .await
        .map_err(|err| CoreError::ToolExecution {
            tool: self.name().to_owned(),
            message: format!("grep worker failed: {err}"),
        })?;

        let joined = lines.join("\n");
        let truncated = truncate_head_tail(&joined, max_bytes, max_lines);

        Ok(ToolOutputEnvelope {
            exit_code: Some(0),
            duration_ms: elapsed_ms(started),
            truncated: hit_cap || truncated.truncated,
            total_bytes: truncated.total_bytes,
            total_lines: truncated.total_lines,
            stdout: truncated.content,
            stderr: String::new(),
        })
    }
}

#[cfg(test)]
mod limit_tests {
    use super::{MAX_GREP_BYTES, MAX_GREP_LINES, MAX_GREP_MATCHES, bounded_limit};

    #[test]
    fn clamps_caller_limits() {
        assert_eq!(bounded_limit(0, MAX_GREP_MATCHES), 1);
        assert_eq!(
            bounded_limit(usize::MAX, MAX_GREP_MATCHES),
            MAX_GREP_MATCHES
        );
        assert_eq!(bounded_limit(usize::MAX, MAX_GREP_BYTES), MAX_GREP_BYTES);
        assert_eq!(bounded_limit(usize::MAX, MAX_GREP_LINES), MAX_GREP_LINES);
    }
}
