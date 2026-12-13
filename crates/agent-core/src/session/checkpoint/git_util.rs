use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use agent_protocol::ThreadId;
use sha2::{Digest, Sha256};

use crate::error::CoreError;
use crate::session::checkpoint::MAX_CHECKPOINT_FILE_BYTES;
use crate::session::checkpoint::MAX_CHECKPOINT_FILES;

pub(crate) fn safe_thread_segment(thread_id: &ThreadId) -> String {
    thread_id
        .as_str()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(crate) fn is_git_worktree(workspace_dir: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(workspace_dir)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .is_ok_and(|out| {
            out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "true"
        })
}

pub(crate) fn list_git_tree_files(
    workspace_dir: &Path,
    tree_oid: &str,
) -> Result<BTreeMap<String, String>, CoreError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(workspace_dir)
        .args(["ls-tree", "-r", "-z", "--name-only", tree_oid])
        .output()?;
    if !output.status.success() {
        return Err(CoreError::InvalidConfig(format!(
            "git ls-tree failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    let mut files = BTreeMap::new();
    for raw_name in output.stdout.split(|&b| b == 0) {
        if raw_name.is_empty() {
            continue;
        }
        let rel = String::from_utf8_lossy(raw_name).into_owned();
        let full_path = workspace_dir.join(&rel);
        let hash = sha256_file(&full_path).unwrap_or_default();
        files.insert(rel, hash);
    }
    Ok(files)
}

pub(crate) fn list_git_tracked_files(workspace_dir: &Path) -> Result<Vec<String>, CoreError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(workspace_dir)
        .args(["ls-files", "-z"])
        .output()?;
    if !output.status.success() {
        return Ok(Vec::new());
    }
    Ok(output
        .stdout
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect())
}

pub(crate) fn list_git_untracked_files(workspace_dir: &Path) -> Result<Vec<String>, CoreError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(workspace_dir)
        .args(["ls-files", "--others", "--exclude-standard", "-z"])
        .output()?;
    if !output.status.success() {
        return Err(CoreError::InvalidConfig(format!(
            "git ls-files failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output
        .stdout
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect())
}

pub(crate) fn collect_workspace_files(
    workspace_dir: &Path,
    skip_canonical_dir: Option<&Path>,
) -> Result<Vec<(String, PathBuf)>, CoreError> {
    let mut results = Vec::new();
    let mut stack = vec![workspace_dir.to_path_buf()];

    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_name() == ".git" {
                continue;
            }
            if let Some(skip) = skip_canonical_dir
                && let Ok(canon) = fs::canonicalize(&path)
                && canon.starts_with(skip)
            {
                continue;
            }
            let meta = entry.metadata()?;
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                if meta.len() > MAX_CHECKPOINT_FILE_BYTES {
                    continue;
                }
                if results.len() >= MAX_CHECKPOINT_FILES {
                    return Err(CoreError::InvalidConfig(format!(
                        "workspace exceeds maximum checkpoint file bound of {MAX_CHECKPOINT_FILES}"
                    )));
                }
                let rel = normalize_relative_path(workspace_dir, &path)?;
                results.push((rel, path));
            }
        }
    }

    results.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(results)
}

fn normalize_relative_path(root: &Path, full: &Path) -> Result<String, CoreError> {
    let rel = full
        .strip_prefix(root)
        .map_err(|err| CoreError::InvalidConfig(err.to_string()))?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        if let Component::Normal(seg) = comp {
            parts.push(seg.to_string_lossy().into_owned());
        }
    }
    Ok(parts.join("/"))
}

pub(crate) fn sha256_file(path: &Path) -> Result<String, CoreError> {
    let bytes = fs::read(path)?;
    Ok(sha256_hex(&bytes))
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
