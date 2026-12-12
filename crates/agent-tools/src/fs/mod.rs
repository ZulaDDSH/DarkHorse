mod file_ops;
mod search;

use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use crate::error::ToolsError;

pub use file_ops::{EditFileTool, ReadFileTool, WriteFileTool};
pub use search::{GlobFilesTool, GrepSearchTool};

pub const DEFAULT_MAX_BYTES: usize = 64 * 1024;
pub const DEFAULT_MAX_LINES: usize = 500;
pub const DEFAULT_MAX_RESULTS: usize = 200;

pub fn resolve_workspace_path(
    workspace_dir: &Path,
    requested: &str,
) -> Result<PathBuf, ToolsError> {
    if requested.trim().is_empty() {
        return Err(ToolsError::InvalidInput("path cannot be empty".to_owned()));
    }

    let workspace_canon = workspace_dir
        .canonicalize()
        .unwrap_or_else(|_| normalize_lexical(workspace_dir));

    let req_path = Path::new(requested);
    let raw_candidate = if req_path.is_absolute() {
        req_path.to_path_buf()
    } else {
        workspace_canon.join(req_path)
    };

    let lexical_candidate = normalize_lexical(&raw_candidate);
    let resolved = canonicalize_with_existing_ancestor(&lexical_candidate);

    if !resolved.starts_with(&workspace_canon) {
        return Err(ToolsError::PathOutsideWorkspace {
            path: resolved,
            workspace: workspace_canon,
        });
    }

    Ok(resolved)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn canonicalize_with_existing_ancestor(path: &Path) -> PathBuf {
    if let Ok(canon) = path.canonicalize() {
        return canon;
    }

    let mut suffix = Vec::new();
    let mut current = path.to_path_buf();
    while !current.exists() {
        if let Some(name) = current.file_name() {
            suffix.push(name.to_os_string());
        } else {
            break;
        }
        if !current.pop() {
            break;
        }
    }

    let mut base = current.canonicalize().unwrap_or(current);
    for part in suffix.into_iter().rev() {
        base.push(part);
    }
    base
}

pub(crate) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(crate) fn normalize_rel_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
