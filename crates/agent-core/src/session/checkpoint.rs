use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write as _;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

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

/// How the per-file hashes in a manifest were computed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ManifestHashKind {
    /// SHA-256 of the raw file bytes (file backups and pre-`git_blob` git manifests).
    #[default]
    Sha256,
    /// Git blob object ids, taken from the snapshot tree itself.
    GitBlob,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CheckpointManifest {
    info: CheckpointInfo,
    files: BTreeMap<String, String>,
    #[serde(default)]
    hash_kind: ManifestHashKind,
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
    /// Serializes git captures so concurrent turns never race on the same persistent index.
    git_capture_lock: Arc<Mutex<()>>,
}

impl CheckpointStore {
    pub fn new(root_dir: PathBuf) -> Self {
        Self {
            root_dir,
            git_capture_lock: Arc::new(Mutex::new(())),
        }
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
        let _capture = self
            .git_capture_lock
            .lock()
            .map_err(|_| CoreError::InvalidConfig("checkpoint git lock poisoned".to_owned()))?;
        let index_path = self.persistent_index_path(workspace_dir)?;
        if !index_path.is_file() {
            seed_index_from_repo(workspace_dir, &index_path);
        }

        let add_output = git_command()
            .arg("-C")
            .arg(workspace_dir)
            .args(["-c", "core.autocrlf=false"])
            .env("GIT_INDEX_FILE", &index_path)
            .args(["add", "-A"])
            .output()?;
        if !add_output.status.success() {
            let _ = fs::remove_file(&index_path);
            return Err(CoreError::InvalidConfig(format!(
                "git add failed: {}",
                String::from_utf8_lossy(&add_output.stderr).trim()
            )));
        }

        let tree_output = git_command()
            .arg("-C")
            .arg(workspace_dir)
            .env("GIT_INDEX_FILE", &index_path)
            .arg("write-tree")
            .output()?;
        if !tree_output.status.success() {
            let _ = fs::remove_file(&index_path);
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

        Ok(CheckpointManifest {
            info,
            files,
            hash_kind: ManifestHashKind::GitBlob,
        })
    }

    /// Index file reused across checkpoints of one workspace. Reusing it lets `git add -A`
    /// skip unchanged files by stat data instead of re-reading the whole working tree.
    fn persistent_index_path(&self, workspace_dir: &Path) -> Result<PathBuf, CoreError> {
        let indexes_dir = self.root_dir.join("indexes");
        fs::create_dir_all(&indexes_dir)?;
        let canonical =
            fs::canonicalize(workspace_dir).unwrap_or_else(|_| workspace_dir.to_path_buf());
        let key = sha256_hex(canonical.to_string_lossy().as_bytes());
        Ok(indexes_dir.join(format!("{key}.index")))
    }

    fn restore_git_tree(
        &self,
        workspace_dir: &Path,
        manifest: &CheckpointManifest,
        force: bool,
    ) -> Result<usize, CoreError> {
        let untracked = list_git_untracked_files(workspace_dir)?;
        if !force {
            let mut conflicts = Vec::new();
            let mut candidates: Vec<&String> = untracked
                .iter()
                .filter(|rel| manifest.files.contains_key(*rel))
                .collect();
            for rel in manifest.files.keys() {
                if workspace_dir.join(rel).is_file() {
                    candidates.push(rel);
                }
            }
            candidates.sort();
            candidates.dedup();
            let current = current_file_hashes(workspace_dir, manifest.hash_kind, &candidates)?;
            for rel in &untracked {
                let unchanged_snapshot_file = manifest
                    .files
                    .get(rel)
                    .is_some_and(|expected| current.get(rel) == Some(expected));
                if !unchanged_snapshot_file {
                    conflicts.push(rel.clone());
                }
            }
            for (rel, expected_hash) in &manifest.files {
                if current.get(rel) != Some(expected_hash) {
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

        Ok(CheckpointManifest {
            info,
            files,
            hash_kind: ManifestHashKind::Sha256,
        })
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

/// Lists the blob id of every file in `tree_oid`. The ids come from the tree itself, so this
/// never re-reads the working tree.
fn list_git_tree_files(
    workspace_dir: &Path,
    tree_oid: &str,
) -> Result<BTreeMap<String, String>, CoreError> {
    let output = git_command()
        .arg("-C")
        .arg(workspace_dir)
        .args(["ls-tree", "-r", "-z", tree_oid])
        .output()?;
    if !output.status.success() {
        return Err(CoreError::InvalidConfig(format!(
            "git ls-tree failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    let mut files = BTreeMap::new();
    for raw_entry in output.stdout.split(|&b| b == 0) {
        if raw_entry.is_empty() {
            continue;
        }
        let entry = String::from_utf8_lossy(raw_entry);
        let Some((meta, rel)) = entry.split_once('\t') else {
            return Err(CoreError::InvalidConfig(format!(
                "unexpected git ls-tree entry: {entry}"
            )));
        };
        let Some(oid) = meta.split(' ').nth(2) else {
            return Err(CoreError::InvalidConfig(format!(
                "unexpected git ls-tree entry: {entry}"
            )));
        };
        files.insert(rel.to_owned(), oid.to_owned());
    }
    Ok(files)
}

/// Seeds a new persistent index from the repository's own index so its stat cache is reused
/// from the first capture. Without a seed `git add -A` still produces the right tree, only slower.
fn seed_index_from_repo(workspace_dir: &Path, index_path: &Path) {
    let Ok(output) = git_command()
        .arg("-C")
        .arg(workspace_dir)
        .args(["rev-parse", "--path-format=absolute", "--git-path", "index"])
        .output()
    else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let repo_index = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if repo_index.is_file() && fs::copy(&repo_index, index_path).is_err() {
        let _ = fs::remove_file(index_path);
    }
}

/// Hashes the current content of `paths` the same way the manifest recorded them.
fn current_file_hashes(
    workspace_dir: &Path,
    kind: ManifestHashKind,
    paths: &[&String],
) -> Result<BTreeMap<String, String>, CoreError> {
    let mut out = BTreeMap::new();
    if paths.is_empty() {
        return Ok(out);
    }
    match kind {
        ManifestHashKind::Sha256 => {
            for rel in paths {
                if let Ok(hash) = sha256_file(&workspace_dir.join(rel)) {
                    out.insert((*rel).clone(), hash);
                }
            }
        }
        ManifestHashKind::GitBlob => {
            let mut child = git_command()
                .arg("-C")
                .arg(workspace_dir)
                .args(["-c", "core.autocrlf=false", "hash-object", "--stdin-paths"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut input = String::new();
            for rel in paths {
                input.push_str(rel);
                input.push('\n');
            }
            // Write from a separate thread: git streams ids back while it reads paths, so a
            // single-threaded write could fill the stdout pipe and block both processes.
            let writer = child
                .stdin
                .take()
                .map(|mut stdin| std::thread::spawn(move || stdin.write_all(input.as_bytes())));
            let output = child.wait_with_output()?;
            if let Some(writer) = writer {
                writer.join().map_err(|_| {
                    CoreError::InvalidConfig("hash-object writer panicked".to_owned())
                })??;
            }
            if !output.status.success() {
                return Err(CoreError::InvalidConfig(format!(
                    "git hash-object failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            for (rel, oid) in paths.iter().zip(stdout.lines()) {
                out.insert((*rel).clone(), oid.trim().to_owned());
            }
        }
    }
    Ok(out)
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

    fn git(ws: &Path, args: &[&str]) -> String {
        let out = git_command()
            .arg("-C")
            .arg(ws)
            .args(["-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn init_repo(ws: &Path) {
        fs::create_dir_all(ws).expect("create repo dir");
        git(ws, &["init", "-q"]);
    }

    /// Tree id of the working tree as a fresh, empty index sees it (the old capture path).
    fn fresh_index_tree(ws: &Path, scratch: &Path) -> String {
        let idx = scratch.join("fresh.index");
        let _ = fs::remove_file(&idx);
        let add = git_command()
            .arg("-C")
            .arg(ws)
            .args(["-c", "core.autocrlf=false", "add", "-A"])
            .env("GIT_INDEX_FILE", &idx)
            .output()
            .expect("git add");
        assert!(add.status.success());
        let tree = git_command()
            .arg("-C")
            .arg(ws)
            .arg("write-tree")
            .env("GIT_INDEX_FILE", &idx)
            .output()
            .expect("git write-tree");
        assert!(tree.status.success());
        let _ = fs::remove_file(&idx);
        String::from_utf8_lossy(&tree.stdout).trim().to_owned()
    }

    #[test]
    fn git_checkpoint_reuses_persistent_index_and_matches_fresh_snapshot() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("tracked.rs"), "v1\n").expect("write tracked");
        fs::write(ws.join("gone.rs"), "bye\n").expect("write gone");
        git(&ws, &["add", "tracked.rs", "gone.rs"]);
        fs::write(ws.join("untracked.bin"), vec![7u8; 4096]).expect("write untracked");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);

        let first = checkpoints.record(&tid, 0, &ws).expect("first capture");
        assert_eq!(first.snapshot_ref, fresh_index_tree(&ws, dir.path()));
        assert_eq!(first.file_count, 3);
        let index_path = checkpoints.persistent_index_path(&ws).expect("index path");
        assert!(
            index_path.is_file(),
            "persistent index must survive a capture"
        );

        // Modify, delete and add between frames: the reused index must still track the tree.
        fs::write(ws.join("tracked.rs"), "v2\n").expect("modify tracked");
        fs::remove_file(ws.join("gone.rs")).expect("delete file");
        fs::write(ws.join("new.rs"), "fresh\n").expect("add file");

        let second = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(second.snapshot_ref, fresh_index_tree(&ws, dir.path()));
        assert_ne!(second.snapshot_ref, first.snapshot_ref);
        assert_eq!(second.file_count, 3);

        // Manifest hashes are the snapshot's blob ids, not a second read of the tree.
        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 1)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        assert_eq!(manifest.hash_kind, ManifestHashKind::GitBlob);
        assert_eq!(
            manifest.files.get("tracked.rs").map(String::as_str),
            Some(git(&ws, &["hash-object", "tracked.rs"]).as_str())
        );
        assert!(!manifest.files.contains_key("gone.rs"));
    }

    #[test]
    fn git_checkpoint_rewinds_without_force_when_workspace_is_unchanged() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write v1");
        git(&ws, &["add", "app.rs"]);
        fs::write(ws.join("notes.txt"), "draft\n").expect("write untracked");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");

        let outcome = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("unchanged workspace must rewind without force");
        assert_eq!(outcome.truncated_frames, 1);
        assert_eq!(fs::read_to_string(ws.join("app.rs")).expect("read"), "v1\n");
        assert_eq!(
            fs::read_to_string(ws.join("notes.txt")).expect("read"),
            "draft\n"
        );
    }

    #[test]
    fn legacy_sha256_git_manifest_still_rewinds() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write v1");
        git(&ws, &["add", "app.rs"]);

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        // Rewrite the manifest the way older builds stored it: sha256 hashes, no hash_kind.
        let path = checkpoints.manifest_path(&tid, 0);
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("parse");
        let legacy = serde_json::json!({ "app.rs": sha256_hex(b"v1\n") });
        value["files"] = legacy;
        value.as_object_mut().expect("object").remove("hash_kind");
        fs::write(&path, serde_json::to_string(&value).expect("encode")).expect("write");

        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("legacy manifest must still compare by sha256");

        fs::write(ws.join("app.rs"), "v2\n").expect("write v2");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("again")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("changed file must conflict");
        assert!(matches!(err, CoreError::DirtyWorkspaceConflict { .. }));
    }
}
