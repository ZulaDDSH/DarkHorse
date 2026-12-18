use std::collections::{BTreeMap, BTreeSet};
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[allow(unused_mut)]
fn git_command() -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd
}

use agent_protocol::{CheckpointInfo, CheckpointStorageKind, ThreadId};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::CoreError;
use crate::session::JsonlSessionStore;

pub const MAX_CHECKPOINT_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CHECKPOINT_FILES: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CheckpointManifest {
    info: CheckpointInfo,
    files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewindOutcome {
    pub thread_id: ThreadId,
    pub frame_id: u64,
    pub restored_files: usize,
    pub truncated_frames: usize,
}

#[derive(Debug, Clone)]
pub struct CheckpointStore {
    root_dir: PathBuf,
}

impl CheckpointStore {
    pub fn new(root_dir: PathBuf) -> Self {
        Self { root_dir }
    }

    pub fn from_sessions_dir(sessions_root: &Path) -> Self {
        Self::new(sessions_root.join("checkpoints"))
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn record(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
    ) -> Result<CheckpointInfo, CoreError> {
        if !workspace_dir.is_dir() {
            return Err(CoreError::InvalidConfig(format!(
                "workspace directory does not exist: {}",
                workspace_dir.display()
            )));
        }

        let thread_dir = self.thread_dir(thread_id);
        fs::create_dir_all(&thread_dir)?;

        let manifest = if is_git_worktree(workspace_dir) {
            self.capture_git_tree(thread_id, frame_id, workspace_dir)?
        } else {
            self.capture_file_backup(thread_id, frame_id, workspace_dir)?
        };

        let manifest_path = self.manifest_path(thread_id, frame_id);
        let serialized = serde_json::to_string_pretty(&manifest)?;
        fs::write(manifest_path, serialized)?;
        Ok(manifest.info)
    }

    pub fn get(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
    ) -> Result<Option<CheckpointInfo>, CoreError> {
        let path = self.manifest_path(thread_id, frame_id);
        if !path.is_file() {
            return Ok(None);
        }
        let raw = fs::read_to_string(path)?;
        let manifest: CheckpointManifest = serde_json::from_str(&raw)?;
        Ok(Some(manifest.info))
    }

    pub fn list(&self, thread_id: &ThreadId) -> Result<Vec<CheckpointInfo>, CoreError> {
        let dir = self.thread_dir(thread_id);
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let raw = fs::read_to_string(&path)?;
            let manifest: CheckpointManifest = serde_json::from_str(&raw)?;
            out.push(manifest.info);
        }
        out.sort_by_key(|info| info.frame_id);
        Ok(out)
    }

    pub fn rewind(
        &self,
        sessions: &JsonlSessionStore,
        thread_id: &ThreadId,
        frame_id: u64,
        force: bool,
    ) -> Result<RewindOutcome, CoreError> {
        let manifest_path = self.manifest_path(thread_id, frame_id);
        if !manifest_path.is_file() {
            return Err(CoreError::CheckpointNotFound {
                thread_id: thread_id.clone(),
                frame_id,
            });
        }
        sessions.validate_frame_range(thread_id, frame_id)?;
        let raw = fs::read_to_string(&manifest_path)?;
        let manifest: CheckpointManifest = serde_json::from_str(&raw)?;
        if manifest.info.frame_id != frame_id {
            return Err(CoreError::InvalidConfig(format!(
                "checkpoint manifest frame_id {} does not match requested frame_id {frame_id}",
                manifest.info.frame_id
            )));
        }
        if manifest.info.storage_kind == CheckpointStorageKind::FileBackup {
            let blobs_dir = self.blobs_dir();
            for hash in manifest.files.values() {
                if !blobs_dir.join(hash).is_file() {
                    return Err(CoreError::InvalidConfig(format!(
                        "checkpoint blob missing for hash {hash}"
                    )));
                }
            }
        }
        let workspace_dir = PathBuf::from(&manifest.info.workspace_dir);
        if !workspace_dir.is_dir() {
            return Err(CoreError::InvalidConfig(format!(
                "checkpoint workspace directory missing: {}",
                workspace_dir.display()
            )));
        }

        let restored_files = match manifest.info.storage_kind {
            CheckpointStorageKind::GitTree => {
                self.restore_git_tree(&workspace_dir, &manifest, force)?
            }
            CheckpointStorageKind::FileBackup => {
                self.restore_file_backup(&workspace_dir, &manifest, force)?
            }
            _ => {
                return Err(CoreError::InvalidConfig(
                    "unsupported checkpoint storage kind".to_owned(),
                ));
            }
        };

        let truncated_frames = sessions.truncate_after_frame(thread_id, frame_id)?;

        Ok(RewindOutcome {
            thread_id: thread_id.clone(),
            frame_id,
            restored_files,
            truncated_frames,
        })
    }

    fn capture_git_tree(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
    ) -> Result<CheckpointManifest, CoreError> {
        fs::create_dir_all(&self.root_dir)?;
        let tmp_index = self.root_dir.join(format!("index-{}.tmp", Uuid::new_v4()));

        let add_output = git_command()
            .arg("-C")
            .arg(workspace_dir)
            .args(["-c", "core.autocrlf=false"])
            .env("GIT_INDEX_FILE", &tmp_index)
            .args(["add", "-A"])
            .output()?;
        if !add_output.status.success() {
            let _ = fs::remove_file(&tmp_index);
            return Err(CoreError::InvalidConfig(format!(
                "git add failed: {}",
                String::from_utf8_lossy(&add_output.stderr).trim()
            )));
        }

        let tree_output = git_command()
            .arg("-C")
            .arg(workspace_dir)
            .env("GIT_INDEX_FILE", &tmp_index)
            .arg("write-tree")
            .output()?;
        let _ = fs::remove_file(&tmp_index);

        if !tree_output.status.success() {
            return Err(CoreError::InvalidConfig(format!(
                "git write-tree failed: {}",
                String::from_utf8_lossy(&tree_output.stderr).trim()
            )));
        }

        let tree_oid = String::from_utf8_lossy(&tree_output.stdout)
            .trim()
            .to_owned();
        let files = list_git_tree_files(workspace_dir, &tree_oid)?;

        let info = CheckpointInfo {
            thread_id: thread_id.clone(),
            frame_id,
            workspace_dir: workspace_dir.to_string_lossy().into_owned(),
            storage_kind: CheckpointStorageKind::GitTree,
            snapshot_ref: tree_oid,
            file_count: files.len(),
            created_at: Utc::now(),
        };

        Ok(CheckpointManifest { info, files })
    }

    fn restore_git_tree(
        &self,
        workspace_dir: &Path,
        manifest: &CheckpointManifest,
        force: bool,
    ) -> Result<usize, CoreError> {
        verify_git_snapshot_objects(workspace_dir, &manifest.info.snapshot_ref)?;
        let untracked = list_git_untracked_files(workspace_dir)?;
        if !force {
            let mut conflicts = Vec::new();
            for rel in &untracked {
                let full_path = workspace_dir.join(rel);
                let unchanged_snapshot_file =
                    manifest.files.get(rel).is_some_and(|expected_hash| {
                        sha256_file(&full_path).is_ok_and(|actual| &actual == expected_hash)
                    });
                if !unchanged_snapshot_file {
                    conflicts.push(rel.clone());
                }
            }
            for (rel, expected_hash) in &manifest.files {
                let full_path = workspace_dir.join(rel);
                if !full_path.is_file() {
                    conflicts.push(rel.clone());
                    continue;
                }
                let unchanged =
                    sha256_file(&full_path).is_ok_and(|actual| &actual == expected_hash);
                if !unchanged {
                    conflicts.push(rel.clone());
                }
            }
            conflicts.sort();
            conflicts.dedup();
            if !conflicts.is_empty() {
                return Err(CoreError::dirty_workspace_conflict(conflicts));
            }
        }

        let mut restored = 0usize;
        let current_tracked = list_git_tracked_files(workspace_dir)?;
        let snapshot_paths: BTreeSet<&String> = manifest.files.keys().collect();

        for rel in current_tracked {
            if !snapshot_paths.contains(&rel) {
                let path = workspace_dir.join(&rel);
                if path.is_file() {
                    fs::remove_file(&path)?;
                    restored = restored.saturating_add(1);
                }
            }
        }

        if force {
            for rel in &untracked {
                if !snapshot_paths.contains(rel) {
                    let path = workspace_dir.join(rel);
                    if path.is_file() {
                        fs::remove_file(&path)?;
                        restored = restored.saturating_add(1);
                    }
                }
            }
        }

        if !manifest.files.is_empty() {
            fs::create_dir_all(&self.root_dir)?;
            let tmp_index = self.root_dir.join(format!("index-{}.tmp", Uuid::new_v4()));
            let read_out = git_command()
                .arg("-C")
                .arg(workspace_dir)
                .env("GIT_INDEX_FILE", &tmp_index)
                .args(["read-tree", &manifest.info.snapshot_ref])
                .output()?;
            if !read_out.status.success() {
                let _ = fs::remove_file(&tmp_index);
                return Err(CoreError::InvalidConfig(format!(
                    "git read-tree failed: {}",
                    String::from_utf8_lossy(&read_out.stderr).trim()
                )));
            }

            let checkout_out = git_command()
                .arg("-C")
                .arg(workspace_dir)
                .args(["-c", "core.autocrlf=false"])
                .env("GIT_INDEX_FILE", &tmp_index)
                .args(["checkout-index", "-a", "-f"])
                .output()?;
            let _ = fs::remove_file(&tmp_index);
            if !checkout_out.status.success() {
                return Err(CoreError::InvalidConfig(format!(
                    "git checkout-index failed: {}",
                    String::from_utf8_lossy(&checkout_out.stderr).trim()
                )));
            }
            restored = restored.saturating_add(manifest.files.len());
        }

        Ok(restored)
    }

    fn capture_file_backup(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
    ) -> Result<CheckpointManifest, CoreError> {
        let blobs_dir = self.blobs_dir();
        fs::create_dir_all(&blobs_dir)?;

        let mut files = BTreeMap::new();
        let canonical_store = fs::canonicalize(&self.root_dir).ok();
        let workspace_files = collect_workspace_files(workspace_dir, canonical_store.as_deref())?;

        for (rel, full_path) in workspace_files {
            let bytes = fs::read(&full_path)?;
            let hash = sha256_hex(&bytes);
            let blob_path = blobs_dir.join(&hash);
            if !blob_path.is_file() {
                fs::write(&blob_path, &bytes)?;
            }
            files.insert(rel, hash);
        }

        let snapshot_ref = format!("backup-{}-{}", safe_thread_segment(thread_id), frame_id);
        let info = CheckpointInfo {
            thread_id: thread_id.clone(),
            frame_id,
            workspace_dir: workspace_dir.to_string_lossy().into_owned(),
            storage_kind: CheckpointStorageKind::FileBackup,
            snapshot_ref,
            file_count: files.len(),
            created_at: Utc::now(),
        };

        Ok(CheckpointManifest { info, files })
    }

    fn restore_file_backup(
        &self,
        workspace_dir: &Path,
        manifest: &CheckpointManifest,
        force: bool,
    ) -> Result<usize, CoreError> {
        let canonical_store = fs::canonicalize(&self.root_dir).ok();
        let current_files = collect_workspace_files(workspace_dir, canonical_store.as_deref())?;

        let mut extra_files = Vec::new();
        for (rel, _) in &current_files {
            if !manifest.files.contains_key(rel) {
                extra_files.push(rel.clone());
            }
        }

        let mut modified_files: Vec<String> = Vec::new();
        if !force {
            let current_map: BTreeMap<&String, &PathBuf> = current_files
                .iter()
                .map(|(rel, path)| (rel, path))
                .collect();
            for (rel, expected_hash) in &manifest.files {
                if expected_hash.is_empty() {
                    continue;
                }
                match current_map.get(rel) {
                    None => modified_files.push(rel.clone()),
                    Some(full_path) => {
                        let unchanged =
                            sha256_file(full_path).is_ok_and(|actual| actual == *expected_hash);
                        if !unchanged {
                            modified_files.push(rel.clone());
                        }
                    }
                }
            }
        }

        if !force && (!extra_files.is_empty() || !modified_files.is_empty()) {
            let mut conflicts = extra_files;
            conflicts.extend(modified_files);
            conflicts.sort();
            conflicts.dedup();
            return Err(CoreError::dirty_workspace_conflict(conflicts));
        }

        let canonical_root = fs::canonicalize(workspace_dir)?;
        for rel in manifest.files.keys() {
            ensure_restore_target_inside(&canonical_root, &workspace_dir.join(rel), rel)?;
        }

        let mut restored = 0usize;
        if force {
            for rel in &extra_files {
                let path = workspace_dir.join(rel);
                if path.is_file() {
                    fs::remove_file(&path)?;
                    restored = restored.saturating_add(1);
                }
            }
        }

        let blobs_dir = self.blobs_dir();
        for (rel, hash) in &manifest.files {
            let blob_path = blobs_dir.join(hash);
            let bytes = fs::read(&blob_path)?;
            let target = workspace_dir.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            ensure_restore_target_inside(&canonical_root, &target, rel)?;
            fs::write(&target, bytes)?;
            restored = restored.saturating_add(1);
        }

        Ok(restored)
    }

    fn blobs_dir(&self) -> PathBuf {
        self.root_dir.join("blobs")
    }

    fn thread_dir(&self, thread_id: &ThreadId) -> PathBuf {
        self.root_dir.join(safe_thread_segment(thread_id))
    }

    fn manifest_path(&self, thread_id: &ThreadId, frame_id: u64) -> PathBuf {
        self.thread_dir(thread_id)
            .join(format!("frame-{frame_id}.json"))
    }
}

fn safe_thread_segment(thread_id: &ThreadId) -> String {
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

fn is_git_worktree(workspace_dir: &Path) -> bool {
    git_command()
        .arg("-C")
        .arg(workspace_dir)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .is_ok_and(|out| {
            out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "true"
        })
}

fn list_git_tree_files(
    workspace_dir: &Path,
    tree_oid: &str,
) -> Result<BTreeMap<String, String>, CoreError> {
    let output = git_command()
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

fn list_git_tracked_files(workspace_dir: &Path) -> Result<Vec<String>, CoreError> {
    let output = git_command()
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

/// Confirms the snapshot tree and every object it references still exist in
/// the repository. Snapshot trees are not referenced by any ref, so `git gc`
/// may prune them; rewinding must fail before any workspace file is removed.
fn verify_git_snapshot_objects(workspace_dir: &Path, tree_oid: &str) -> Result<(), CoreError> {
    if tree_oid.is_empty() || !tree_oid.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(CoreError::InvalidConfig(format!(
            "invalid git checkpoint snapshot ref `{tree_oid}`"
        )));
    }
    let output = git_command()
        .arg("-C")
        .arg(workspace_dir)
        .args(["rev-list", "--objects", "--quiet", tree_oid])
        .output()?;
    if !output.status.success() {
        return Err(CoreError::InvalidConfig(format!(
            "git checkpoint snapshot {tree_oid} is no longer available: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

fn list_git_untracked_files(workspace_dir: &Path) -> Result<Vec<String>, CoreError> {
    let output = git_command()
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

/// Refuses to restore a backup file whose destination would resolve outside
/// the workspace, e.g. through a directory replaced by a symlink, or that is
/// itself a symlink.
fn ensure_restore_target_inside(
    canonical_root: &Path,
    target: &Path,
    rel: &str,
) -> Result<(), CoreError> {
    let outside = || {
        CoreError::InvalidConfig(format!(
            "refusing to restore `{rel}`: destination resolves outside the workspace"
        ))
    };
    if fs::symlink_metadata(target).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(outside());
    }
    let mut ancestor = target.parent();
    while let Some(dir) = ancestor {
        match fs::canonicalize(dir) {
            Ok(canonical) => {
                return if canonical.starts_with(canonical_root) {
                    Ok(())
                } else {
                    Err(outside())
                };
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                ancestor = dir.parent();
            }
            Err(err) => return Err(err.into()),
        }
    }
    Err(outside())
}

fn collect_workspace_files(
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

fn sha256_file(path: &Path) -> Result<String, CoreError> {
    let bytes = fs::read(path)?;
    Ok(sha256_hex(&bytes))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::provider::ChatMessage;
    use crate::session::SessionRecord;
    use agent_protocol::ThreadSummary;
    use tempfile::tempdir;

    fn seed_thread(sessions: &JsonlSessionStore, workspace: &Path) -> ThreadId {
        let tid = ThreadId::new_v4();
        let now = Utc::now();
        sessions
            .create_thread(ThreadSummary {
                thread_id: tid.clone(),
                title: Some("checkpoint-test".to_owned()),
                workspace_dir: Some(workspace.to_string_lossy().into_owned()),
                created_at: now,
                updated_at: now,
                turn_count: 0,
            })
            .expect("create thread");
        tid
    }

    #[test]
    fn non_git_checkpoint_records_rewinds_and_enforces_force_flag() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        fs::create_dir_all(&ws).expect("create ws");
        fs::write(ws.join("main.txt"), "v1").expect("write v1");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);

        let info = checkpoints.record(&tid, 0, &ws).expect("record checkpoint");
        assert_eq!(info.storage_kind, CheckpointStorageKind::FileBackup);
        assert_eq!(info.file_count, 1);

        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("edit")))
            .expect("append user");
        sessions
            .append(
                &tid,
                &SessionRecord::Message(ChatMessage::assistant("done")),
            )
            .expect("append assistant");
        fs::write(ws.join("main.txt"), "v2").expect("mutate file");
        fs::write(ws.join("untracked.txt"), "local draft").expect("create untracked");

        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("must refuse dirty untracked conflict");
        assert!(matches!(err, CoreError::DirtyWorkspaceConflict { .. }));
        assert_eq!(fs::read_to_string(ws.join("main.txt")).expect("read"), "v2");

        let outcome = checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect("force rewind");
        assert_eq!(outcome.frame_id, 0);
        assert_eq!(outcome.truncated_frames, 2);
        assert!(outcome.restored_files >= 1);
        assert_eq!(fs::read_to_string(ws.join("main.txt")).expect("read"), "v1");
        assert!(!ws.join("untracked.txt").exists());
        assert_eq!(sessions.load(&tid).expect("load").len(), 1);
    }

    #[test]
    fn git_checkpoint_records_rewinds_and_refuses_untracked_without_force() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        fs::create_dir_all(&ws).expect("create repo dir");

        let init = git_command()
            .arg("-C")
            .arg(&ws)
            .arg("init")
            .output()
            .expect("git init");
        assert!(init.status.success());

        fs::write(ws.join("app.rs"), "fn main() { println!(\"v1\"); }\n").expect("write v1");
        let add = git_command()
            .arg("-C")
            .arg(&ws)
            .args(["add", "app.rs"])
            .output()
            .expect("git add");
        assert!(add.status.success());

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);

        let info = checkpoints
            .record(&tid, 0, &ws)
            .expect("record git checkpoint");
        assert_eq!(info.storage_kind, CheckpointStorageKind::GitTree);
        assert_eq!(info.file_count, 1);

        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("change")))
            .expect("append user");
        fs::write(ws.join("app.rs"), "fn main() { println!(\"v2\"); }\n").expect("write v2");
        fs::write(ws.join("scratch.txt"), "untracked").expect("write scratch");

        let conflict = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("must reject untracked file when force=false");
        assert!(matches!(conflict, CoreError::DirtyWorkspaceConflict { .. }));

        let outcome = checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect("force rewind git");
        assert_eq!(outcome.truncated_frames, 1);
        assert_eq!(
            fs::read_to_string(ws.join("app.rs")).expect("read app.rs"),
            "fn main() { println!(\"v1\"); }\n"
        );
        assert!(!ws.join("scratch.txt").exists());
        assert_eq!(sessions.load(&tid).expect("load").len(), 1);
    }

    #[test]
    fn git_rewind_with_pruned_snapshot_leaves_workspace_untouched() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        fs::create_dir_all(&ws).expect("create repo dir");
        let init = git_command()
            .arg("-C")
            .arg(&ws)
            .arg("init")
            .output()
            .expect("git init");
        assert!(init.status.success());
        fs::write(ws.join("app.rs"), "v1\n").expect("write v1");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints
            .record(&tid, 0, &ws)
            .expect("record git checkpoint");
        assert_eq!(info.storage_kind, CheckpointStorageKind::GitTree);

        fs::write(ws.join("later.rs"), "added after checkpoint\n").expect("write later");
        let add = git_command()
            .arg("-C")
            .arg(&ws)
            .args(["add", "later.rs"])
            .output()
            .expect("git add");
        assert!(add.status.success());

        let oid = &info.snapshot_ref;
        let object = ws.join(".git/objects").join(&oid[..2]).join(&oid[2..]);
        fs::remove_file(&object).expect("remove snapshot tree object");

        let err = checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect_err("rewind must fail when the snapshot is gone");
        assert!(matches!(err, CoreError::InvalidConfig(_)));
        assert!(ws.join("later.rs").is_file());
        assert!(ws.join("app.rs").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn file_backup_rewind_refuses_to_write_through_symlinked_dir() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        let outside = dir.path().join("outside");
        fs::create_dir_all(ws.join("sub")).expect("create ws");
        fs::create_dir_all(&outside).expect("create outside");
        fs::write(ws.join("sub/file.txt"), "v1").expect("write v1");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints.record(&tid, 0, &ws).expect("record checkpoint");
        assert_eq!(info.storage_kind, CheckpointStorageKind::FileBackup);

        fs::remove_dir_all(ws.join("sub")).expect("remove sub");
        std::os::unix::fs::symlink(&outside, ws.join("sub")).expect("symlink sub");

        let err = checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect_err("must refuse symlinked destination");
        assert!(matches!(err, CoreError::InvalidConfig(_)));
        assert!(!outside.join("file.txt").exists());
    }
}
