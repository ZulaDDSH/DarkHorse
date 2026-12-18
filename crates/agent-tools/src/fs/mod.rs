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
    let resolved = canonicalize_with_existing_ancestor(&lexical_candidate)?;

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

const MAX_SYMLINK_HOPS: usize = 40;

/// Resolves `path` like `canonicalize`, but tolerates a missing tail. Every
/// existing component is checked with `symlink_metadata`, so a dangling
/// symlink is followed to its target instead of being mistaken for a new file.
fn canonicalize_with_existing_ancestor(path: &Path) -> Result<PathBuf, ToolsError> {
    if let Ok(canon) = path.canonicalize() {
        return Ok(canon);
    }

    let mut pending: Vec<std::ffi::OsString> = Vec::new();
    push_components(&mut pending, path);

    let mut resolved = PathBuf::new();
    let mut missing = false;
    let mut hops = 0usize;
    while let Some(part) = pending.pop() {
        let part_path = Path::new(&part);
        match part_path.components().next() {
            Some(Component::Prefix(_) | Component::RootDir) => {
                if missing {
                    return Err(ToolsError::InvalidInput(format!(
                        "cannot resolve `{}`: absolute symlink target below a missing directory",
                        path.display()
                    )));
                }
                resolved.push(part_path);
            }
            Some(Component::CurDir) | None => {}
            Some(Component::ParentDir) => {
                if missing {
                    return Err(ToolsError::InvalidInput(format!(
                        "cannot resolve `{}`: `..` below a missing directory",
                        path.display()
                    )));
                }
                resolved.pop();
            }
            Some(Component::Normal(name)) => {
                if missing {
                    resolved.push(name);
                    continue;
                }
                let candidate = resolved.join(name);
                match std::fs::symlink_metadata(&candidate) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        hops += 1;
                        if hops > MAX_SYMLINK_HOPS {
                            return Err(ToolsError::InvalidInput(format!(
                                "too many levels of symbolic links in `{}`",
                                path.display()
                            )));
                        }
                        let target = std::fs::read_link(&candidate)?;
                        push_components(&mut pending, &target);
                    }
                    Ok(_) => resolved = candidate,
                    Err(_) => {
                        resolved = resolved.canonicalize().unwrap_or(resolved);
                        resolved.push(name);
                        missing = true;
                    }
                }
            }
        }
    }

    if !missing {
        resolved = resolved.canonicalize().unwrap_or(resolved);
    }
    Ok(resolved)
}

/// Pushes the components of `path` onto `stack` so they pop in path order.
fn push_components(stack: &mut Vec<std::ffi::OsString>, path: &Path) {
    let parts: Vec<std::ffi::OsString> = path
        .components()
        .map(|comp| comp.as_os_str().to_os_string())
        .collect();
    stack.extend(parts.into_iter().rev());
}

pub(crate) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(crate) fn normalize_rel_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::resolve_workspace_path;
    use std::os::unix::fs::symlink;

    #[test]
    fn dangling_symlink_to_outside_is_rejected() {
        let ws = tempfile::tempdir().expect("ws");
        let outside = tempfile::tempdir().expect("outside");
        let target = outside.path().join("target.txt");
        symlink(&target, ws.path().join("evil")).expect("symlink");

        let err = resolve_workspace_path(ws.path(), "evil");
        assert!(err.is_err(), "dangling link escaped: {err:?}");

        let nested = resolve_workspace_path(ws.path(), "evil/child.txt");
        assert!(nested.is_err(), "nested dangling link escaped: {nested:?}");
    }

    #[test]
    fn relative_dangling_symlink_to_outside_is_rejected() {
        let root = tempfile::tempdir().expect("root");
        let ws = root.path().join("ws");
        std::fs::create_dir(&ws).expect("ws");
        symlink("../outside/new.txt", ws.join("evil")).expect("symlink");

        let err = resolve_workspace_path(&ws, "evil");
        assert!(err.is_err(), "relative dangling link escaped: {err:?}");
    }

    #[test]
    fn dangling_symlink_inside_workspace_resolves_to_target() {
        let ws = tempfile::tempdir().expect("ws");
        symlink("sub/new.txt", ws.path().join("link")).expect("symlink");

        let resolved = resolve_workspace_path(ws.path(), "link").expect("resolve");
        let ws_canon = ws.path().canonicalize().expect("canon");
        assert_eq!(resolved, ws_canon.join("sub").join("new.txt"));
    }

    #[test]
    fn symlink_loop_is_rejected() {
        let ws = tempfile::tempdir().expect("ws");
        symlink("b", ws.path().join("a")).expect("symlink a");
        symlink("a", ws.path().join("b")).expect("symlink b");

        assert!(resolve_workspace_path(ws.path(), "a/file.txt").is_err());
    }

    #[test]
    fn missing_paths_inside_workspace_still_resolve() {
        let ws = tempfile::tempdir().expect("ws");
        let resolved = resolve_workspace_path(ws.path(), "new/dir/file.txt").expect("resolve");
        let ws_canon = ws.path().canonicalize().expect("canon");
        assert_eq!(resolved, ws_canon.join("new/dir/file.txt"));
    }
}
