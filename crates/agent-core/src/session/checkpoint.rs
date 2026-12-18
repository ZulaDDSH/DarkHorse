use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write as _};
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
use tracing::warn;
use uuid::Uuid;

use crate::error::CoreError;
use crate::session::JsonlSessionStore;

pub const MAX_CHECKPOINT_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CHECKPOINT_FILES: usize = 10_000;
/// Longest a git-tree capture may take before it is abandoned. Captures run before every turn,
/// so a git process that stalls (a slow clean filter, a hung file system) must not hold the
/// turn indefinitely.
pub const GIT_CAPTURE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CheckpointManifest {
    info: CheckpointInfo,
    /// SHA-256 of each file's raw bytes. Older builds read the same format.
    files: BTreeMap<String, String>,
}

/// Stat data for a file. While it is unchanged, a cached SHA-256 of the file is reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct FileStamp {
    len: u64,
    mtime_secs: i64,
    mtime_nanos: u32,
    ctime_secs: i64,
    ctime_nanos: i64,
    inode: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedHash {
    stamp: FileStamp,
    sha256: String,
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
    capture_timeout: Duration,
    /// Cache keys of workspaces whose capture ran past the deadline. They are skipped until
    /// the process restarts, so a workspace that cannot be snapshotted in time does not make
    /// every turn wait out the full deadline again. The lock is never held across git.
    timed_out: Arc<Mutex<HashSet<PathBuf>>>,
}

impl CheckpointStore {
    pub fn new(root_dir: PathBuf) -> Self {
        Self {
            root_dir,
            capture_timeout: GIT_CAPTURE_TIMEOUT,
            timed_out: Arc::default(),
        }
    }

    /// Replaces the git-tree capture deadline, [`GIT_CAPTURE_TIMEOUT`] by default.
    #[must_use]
    pub fn with_capture_timeout(mut self, timeout: Duration) -> Self {
        self.capture_timeout = timeout;
        self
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
        let key = self.persistent_index_path(workspace_dir)?;
        if self.has_timed_out(&key) {
            return Err(CoreError::InvalidConfig(format!(
                "workspace checkpoint skipped: an earlier capture of {} ran past the capture \
                 deadline, so checkpoints for it are off until restart",
                workspace_dir.display()
            )));
        }
        let deadline = Instant::now() + self.capture_timeout;
        let captured = self
            .snapshot_git_tree(workspace_dir, deadline)
            .and_then(|tree_oid| {
                let files = self.hash_tree_files(workspace_dir, &tree_oid, deadline)?;
                Ok((tree_oid, files))
            });
        let (tree_oid, files) = match captured {
            Ok(captured) => captured,
            Err(err) => {
                if Instant::now() >= deadline {
                    self.timed_out
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(key);
                    warn!(
                        workspace = %workspace_dir.display(),
                        timeout_secs = self.capture_timeout.as_secs(),
                        "workspace checkpoint capture timed out; skipping checkpoints for this \
                         workspace until restart"
                    );
                }
                return Err(err);
            }
        };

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

    /// Writes a tree object holding the workspace's current non-ignored files, the same tree
    /// `git add -A` into an empty index produces. A cached index per workspace lets git skip
    /// unchanged files by stat data. Each run works on its own copy of that cache, so concurrent
    /// runs never share a lock and an interrupted run never leaves one behind.
    fn snapshot_git_tree(
        &self,
        workspace_dir: &Path,
        deadline: Instant,
    ) -> Result<String, CoreError> {
        let cache = self.persistent_index_path(workspace_dir)?;
        let work = cache.with_file_name(format!("snapshot-{}.index", Uuid::new_v4()));
        let git = Git {
            workspace_dir,
            deadline,
        };
        let result = snapshot_with_cached_index(&git, &cache, &work);
        let _ = fs::remove_file(&work);
        let _ = fs::remove_file(index_lock_path(&work));
        result
    }

    /// SHA-256 of every entry in `tree_oid` as it is on disk: a file's raw bytes, or a
    /// symlink's target text. A per-workspace cache keyed by stat data means only entries
    /// changed since the last capture are read again.
    fn hash_tree_files(
        &self,
        workspace_dir: &Path,
        tree_oid: &str,
        deadline: Instant,
    ) -> Result<BTreeMap<String, String>, CoreError> {
        let git = Git {
            workspace_dir,
            deadline,
        };
        let paths = list_git_tree_paths(&git, tree_oid)?;
        let cache_path = self
            .persistent_index_path(workspace_dir)?
            .with_extension("hashes");
        let previous: BTreeMap<String, CachedHash> = fs::read(&cache_path)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        // A file changed again within the clock's resolution can keep the same stat data, so
        // only stamps older than this cutoff are trusted next time.
        let settled_before = SystemTime::now()
            .checked_sub(Duration::from_secs(2))
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .unwrap_or_default();

        let mut files = BTreeMap::new();
        let mut next = BTreeMap::new();
        for rel in paths {
            git.check_deadline("hashing workspace files")?;
            let full_path = workspace_dir.join(&rel);
            let stamp = fs::symlink_metadata(&full_path)
                .ok()
                .and_then(|m| file_stamp(&m));
            let cached = stamp.and_then(|stamp| {
                previous
                    .get(&rel)
                    .filter(|entry| entry.stamp == stamp)
                    .map(|entry| entry.sha256.clone())
            });
            let hash = match cached {
                Some(hash) => hash,
                None => sha256_entry(&full_path).unwrap_or_default(),
            };
            if let Some(stamp) = stamp
                && !hash.is_empty()
                && stamp_is_settled(stamp, settled_before)
            {
                next.insert(
                    rel.clone(),
                    CachedHash {
                        stamp,
                        sha256: hash.clone(),
                    },
                );
            }
            files.insert(rel, hash);
        }

        // The cache only speeds up the next capture, so failing to save it is not an error.
        if let Ok(serialized) = serde_json::to_vec(&next) {
            let tmp = cache_path.with_file_name(format!("hashes-{}.tmp", Uuid::new_v4()));
            if fs::write(&tmp, serialized).is_err() || fs::rename(&tmp, &cache_path).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
        Ok(files)
    }

    /// Index file reused across checkpoints of one workspace.
    fn has_timed_out(&self, key: &Path) -> bool {
        self.timed_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key)
    }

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
            for rel in &untracked {
                let full_path = workspace_dir.join(rel);
                let unchanged_snapshot_file =
                    manifest.files.get(rel).is_some_and(|expected_hash| {
                        sha256_entry(&full_path).is_ok_and(|actual| &actual == expected_hash)
                    });
                if !unchanged_snapshot_file {
                    conflicts.push(rel.clone());
                }
            }
            for (rel, expected_hash) in &manifest.files {
                let full_path = workspace_dir.join(rel);
                // A dangling symlink still counts as present: its target text is what git
                // stores and what the manifest hashed.
                let unchanged =
                    sha256_entry(&full_path).is_ok_and(|actual| &actual == expected_hash);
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

fn list_git_tree_paths(git: &Git<'_>, tree_oid: &str) -> Result<Vec<String>, CoreError> {
    let output = git.run(
        None,
        &["ls-tree", "-r", "-z", "--name-only", tree_oid],
        None,
    )?;
    if !output.status.success() {
        return Err(git_failed("ls-tree", &output));
    }
    Ok(split_nul(&output.stdout))
}

fn file_stamp(meta: &fs::Metadata) -> Option<FileStamp> {
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let mut stamp = FileStamp {
        len: meta.len(),
        mtime_secs: i64::try_from(modified.as_secs()).ok()?,
        mtime_nanos: modified.subsec_nanos(),
        ctime_secs: 0,
        ctime_nanos: 0,
        inode: 0,
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        stamp.ctime_secs = meta.ctime();
        stamp.ctime_nanos = meta.ctime_nsec();
        stamp.inode = meta.ino();
    }
    Some(stamp)
}

fn stamp_is_settled(stamp: FileStamp, settled_before: Duration) -> bool {
    let before = |secs: i64, nanos: u64| {
        u64::try_from(secs).is_ok_and(|secs| {
            Duration::from_secs(secs).saturating_add(Duration::from_nanos(nanos)) < settled_before
        })
    };
    before(stamp.mtime_secs, u64::from(stamp.mtime_nanos))
        && (stamp.ctime_secs == 0
            || before(
                stamp.ctime_secs,
                u64::try_from(stamp.ctime_nanos).unwrap_or(u64::MAX),
            ))
}

fn snapshot_with_cached_index(
    git: &Git<'_>,
    cache: &Path,
    work: &Path,
) -> Result<String, CoreError> {
    let fingerprint_path = cache.with_extension("attrs");
    let previous = fs::read_to_string(&fingerprint_path).ok();
    let reused = previous.is_some() && fs::copy(cache, work).is_ok();
    if reused {
        drop_ignored_entries(git, work)?;
    }
    stage_all(git, work)?;
    let mut fingerprint = attributes_fingerprint(git, work)?;
    if reused && previous.as_deref() != Some(fingerprint.as_str()) {
        // Normalization rules changed, so matching stat data no longer proves a cached blob is
        // what `git add` would store today. Rebuild from an empty index.
        fs::remove_file(work)?;
        stage_all(git, work)?;
        fingerprint = attributes_fingerprint(git, work)?;
    }
    let tree_oid = write_tree(git, work)?;
    // The cache only speeds up the next run, so failing to replace it is not an error.
    if fs::rename(work, cache).is_ok() {
        let _ = fs::write(&fingerprint_path, fingerprint);
    }
    Ok(tree_oid)
}

fn index_lock_path(index_path: &Path) -> PathBuf {
    let mut raw = index_path.as_os_str().to_owned();
    raw.push(".lock");
    PathBuf::from(raw)
}

fn stage_all(git: &Git<'_>, index_path: &Path) -> Result<(), CoreError> {
    let output = git.run(
        Some(index_path),
        &["-c", "core.autocrlf=false", "add", "-A"],
        None,
    )?;
    if !output.status.success() {
        return Err(git_failed("add", &output));
    }
    Ok(())
}

fn write_tree(git: &Git<'_>, index_path: &Path) -> Result<String, CoreError> {
    let output = git.run(Some(index_path), &["write-tree"], None)?;
    if !output.status.success() {
        return Err(git_failed("write-tree", &output));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Removes entries that the ignore rules now exclude. `git add -A` never drops an indexed file
/// just because it became ignored, and an empty index would not contain it.
fn drop_ignored_entries(git: &Git<'_>, index_path: &Path) -> Result<(), CoreError> {
    let listed = git.run(
        Some(index_path),
        &[
            "ls-files",
            "-z",
            "--cached",
            "--ignored",
            "--exclude-standard",
        ],
        None,
    )?;
    if !listed.status.success() {
        return Err(git_failed("ls-files", &listed));
    }
    if listed.stdout.is_empty() {
        return Ok(());
    }
    // `-z` on both sides: names travel NUL-terminated and unquoted, whatever they contain.
    let output = git.run(
        Some(index_path),
        &["update-index", "--force-remove", "-z", "--stdin"],
        Some(&listed.stdout),
    )?;
    if !output.status.success() {
        return Err(git_failed("update-index", &output));
    }
    Ok(())
}

/// Identifies the rules that decide how `git add` normalizes file content: every
/// `.gitattributes` in the index, the repository and global attribute files, and the config
/// that affects conversion. A change means cached blobs may no longer match.
fn attributes_fingerprint(git: &Git<'_>, index_path: &Path) -> Result<String, CoreError> {
    let mut hasher = Sha256::new();
    let in_index = git.run(
        Some(index_path),
        &["ls-files", "-s", "-z", "--", ":(glob)**/.gitattributes"],
        None,
    )?;
    if !in_index.status.success() {
        return Err(git_failed("ls-files", &in_index));
    }
    hasher.update(&in_index.stdout);

    let mut attribute_files = Vec::new();
    if let Some(path) = git.stdout(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "info/attributes",
    ]) {
        attribute_files.push(PathBuf::from(path));
    }
    match git.stdout(&["config", "--path", "--get", "core.attributesFile"]) {
        Some(path) if !path.is_empty() => attribute_files.push(PathBuf::from(path)),
        _ => {
            let config_home = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME")
                        .or_else(|| std::env::var_os("USERPROFILE"))
                        .map(|home| PathBuf::from(home).join(".config"))
                });
            if let Some(config_home) = config_home {
                attribute_files.push(config_home.join("git").join("attributes"));
            }
        }
    }
    for path in attribute_files {
        hasher.update(path.to_string_lossy().as_bytes());
        hasher.update([0]);
        if let Ok(bytes) = fs::read(&path) {
            hasher.update(&bytes);
        }
        hasher.update([0]);
    }
    if let Some(config) = git.stdout(&[
        "config",
        "--get-regexp",
        r"^(filter\..*|core\.eol|core\.safecrlf|core\.checkroundtripencoding)$",
    ]) {
        hasher.update(config.as_bytes());
    }
    Ok(sha256_digest_hex(hasher))
}

/// Runs git for one capture in one workspace. Every call shares the capture's deadline, and a
/// call still running when it passes is killed.
struct Git<'a> {
    workspace_dir: &'a Path,
    deadline: Instant,
}

impl Git<'_> {
    fn check_deadline(&self, step: &str) -> Result<(), CoreError> {
        if Instant::now() >= self.deadline {
            return Err(capture_timed_out(step));
        }
        Ok(())
    }

    fn run(
        &self,
        index_path: Option<&Path>,
        args: &[&str],
        input: Option<&[u8]>,
    ) -> Result<Output, CoreError> {
        let step = args
            .iter()
            .find(|arg| !arg.starts_with('-') && !arg.contains('='));
        let step = format!("git {}", step.copied().unwrap_or("command"));
        self.check_deadline(&step)?;

        let mut cmd = git_command();
        cmd.arg("-C").arg(self.workspace_dir).args(args);
        if let Some(index_path) = index_path {
            cmd.env("GIT_INDEX_FILE", index_path);
        }
        cmd.stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;

        // Pipes are drained and fed on their own threads so a full pipe can never stop the
        // deadline from being enforced. On timeout they are left to finish on their own, since
        // a helper git started (a clean filter) may still hold the pipes open.
        let feeder = match (input, child.stdin.take()) {
            (Some(bytes), Some(mut stdin)) => {
                let bytes = bytes.to_vec();
                Some(thread::spawn(move || stdin.write_all(&bytes)))
            }
            _ => None,
        };
        let stdout = child.stdout.take().map(drain);
        let stderr = child.stderr.take().map(drain);

        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= self.deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(capture_timed_out(&step));
            }
            thread::sleep(Duration::from_millis(2));
        };
        if let Some(feeder) = feeder
            && let Ok(Err(err)) = feeder.join()
        {
            return Err(err.into());
        }
        let collect = |reader: Option<thread::JoinHandle<Vec<u8>>>| {
            reader
                .and_then(|reader| reader.join().ok())
                .unwrap_or_default()
        };
        Ok(Output {
            status,
            stdout: collect(stdout),
            stderr: collect(stderr),
        })
    }

    /// Trimmed stdout of a git command, or `None` when it fails.
    fn stdout(&self, args: &[&str]) -> Option<String> {
        let output = self.run(None, args, None).ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        buf
    })
}

fn capture_timed_out(step: &str) -> CoreError {
    CoreError::InvalidConfig(format!(
        "workspace checkpoint abandoned: {step} did not finish before the capture deadline"
    ))
}

fn git_failed(step: &str, output: &Output) -> CoreError {
    CoreError::InvalidConfig(format!(
        "git {step} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

fn split_nul(raw: &[u8]) -> Vec<String> {
    raw.split(|&b| b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect()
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

/// SHA-256 of a workspace entry the way git snapshots it: a symlink's target text (never the
/// file it points to), otherwise the file's raw bytes.
fn sha256_entry(path: &Path) -> Result<String, CoreError> {
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        let target = fs::read_link(path)?;
        return Ok(sha256_hex(target.to_string_lossy().as_bytes()));
    }
    sha256_file(path)
}

fn sha256_file(path: &Path) -> Result<String, CoreError> {
    let bytes = fs::read(path)?;
    Ok(sha256_hex(&bytes))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    sha256_digest_hex(hasher)
}

fn sha256_digest_hex(hasher: Sha256) -> String {
    let digest = hasher.finalize();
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

        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 1)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        assert_eq!(manifest.files.get("tracked.rs"), Some(&sha256_hex(b"v2\n")));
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

    /// Backdates a file so git trusts its stat data instead of treating it as racily clean.
    fn backdate(path: &Path) {
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(path)
            .expect("open for backdate")
            .set_modified(past)
            .expect("set mtime");
    }

    #[test]
    fn git_checkpoint_ignores_index_flags_from_the_repository() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("skip.rs"), "v1\n").expect("write skip");
        fs::write(ws.join("assume.rs"), "v1\n").expect("write assume");
        git(&ws, &["add", "skip.rs", "assume.rs"]);
        git(&ws, &["update-index", "--skip-worktree", "skip.rs"]);
        git(&ws, &["update-index", "--assume-unchanged", "assume.rs"]);
        fs::write(ws.join("skip.rs"), "v2\n").expect("modify skip");
        fs::write(ws.join("assume.rs"), "v2\n").expect("modify assume");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints.record(&tid, 0, &ws).expect("capture");

        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 0)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        let v2 = sha256_hex(b"v2\n");
        assert_eq!(manifest.files.get("skip.rs"), Some(&v2));
        assert_eq!(manifest.files.get("assume.rs"), Some(&v2));
    }

    #[test]
    fn git_checkpoint_drops_files_that_become_ignored() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        fs::write(ws.join("scratch.bin"), "tmp\n").expect("write scratch");
        backdate(&ws.join("app.rs"));
        backdate(&ws.join("scratch.bin"));

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let first = checkpoints.record(&tid, 0, &ws).expect("first capture");
        assert_eq!(first.file_count, 2);

        fs::write(ws.join(".gitignore"), "scratch.bin\n").expect("write gitignore");
        let second = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(second.snapshot_ref, fresh_index_tree(&ws, dir.path()));
        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 1)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        assert!(!manifest.files.contains_key("scratch.bin"));
    }

    #[test]
    fn git_checkpoint_rebuilds_cache_when_attributes_change() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("notes.txt"), "one\r\ntwo\r\n").expect("write crlf");
        backdate(&ws.join("notes.txt"));

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let first = checkpoints.record(&tid, 0, &ws).expect("first capture");

        // Only the rules change: notes.txt keeps its bytes and its stat data.
        fs::write(ws.join(".gitattributes"), "*.txt text\n").expect("write attributes");
        let second = checkpoints.record(&tid, 1, &ws).expect("second capture");
        let fresh = fresh_index_tree(&ws, dir.path());
        assert_eq!(second.snapshot_ref, fresh);

        assert_ne!(
            first.snapshot_ref, second.snapshot_ref,
            "the new text attribute must renormalize the cached blob"
        );

        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        checkpoints
            .rewind(&sessions, &tid, 1, false)
            .expect("unchanged workspace must rewind without force");
    }

    #[cfg(unix)]
    #[test]
    fn git_checkpoint_rewinds_unchanged_symlinks_and_unusual_names() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("target.txt"), "real\n").expect("write target");
        std::os::unix::fs::symlink("target.txt", ws.join("link.txt")).expect("symlink");
        fs::write(ws.join("line\nbreak.txt"), "nl\n").expect("write newline name");
        fs::write(ws.join("\"quoted.txt"), "q\n").expect("write quoted name");
        fs::write(ws.join("with space.txt"), "s\n").expect("write spaced name");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints.record(&tid, 0, &ws).expect("capture");
        assert_eq!(info.file_count, 5);
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");

        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("unchanged workspace must rewind without force");
        assert_eq!(
            fs::read_link(ws.join("link.txt")).expect("still a symlink"),
            PathBuf::from("target.txt")
        );

        fs::write(ws.join("line\nbreak.txt"), "edited\n").expect("edit newline name");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("again")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("edited file must conflict");
        assert!(matches!(err, CoreError::DirtyWorkspaceConflict { .. }));
    }

    #[test]
    fn git_checkpoint_survives_an_abandoned_index_lock() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        // A crashed run would leave git's lock next to the index it was using.
        let cache = checkpoints.persistent_index_path(&ws).expect("index path");
        fs::write(index_lock_path(&cache), b"").expect("write stale lock");
        fs::write(ws.join("app.rs"), "v2\n").expect("modify");
        let info = checkpoints
            .record(&tid, 1, &ws)
            .expect("capture despite stale lock");
        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    /// The manifest layout older builds deserialize.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct OlderBuildManifest {
        #[allow(dead_code)]
        info: CheckpointInfo,
        files: BTreeMap<String, String>,
    }

    #[test]
    fn git_manifest_keeps_the_format_older_builds_read() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write v1");
        git(&ws, &["add", "app.rs"]);

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 0)).expect("manifest");
        let older: OlderBuildManifest =
            serde_json::from_str(&raw).expect("older builds must parse the manifest");
        // Older builds compare these values with SHA-256 of the current file bytes.
        assert_eq!(older.files.get("app.rs"), Some(&sha256_hex(b"v1\n")));
    }

    #[test]
    fn git_rewind_flags_a_line_ending_only_edit() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join(".gitattributes"), "*.txt text\n").expect("write attributes");
        fs::write(ws.join("notes.txt"), "one\ntwo\n").expect("write lf");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        // Git normalizes CRLF back to the same blob, but these are still the user's bytes.
        fs::write(ws.join("notes.txt"), "one\r\ntwo\r\n").expect("write crlf");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("a line-ending edit must still need force");
        match err {
            CoreError::DirtyWorkspaceConflict {
                conflicting_files, ..
            } => {
                assert_eq!(conflicting_files, vec!["notes.txt".to_owned()]);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn git_checkpoint_rehashes_only_changed_files() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("same.rs"), "same\n").expect("write same");
        fs::write(ws.join("edit.rs"), "v1\n").expect("write edit");
        backdate(&ws.join("same.rs"));
        backdate(&ws.join("edit.rs"));

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        // Plant a cache entry for the unchanged file with a marker hash. A reused entry shows
        // up as-is in the manifest; a re-read file would not.
        let cache_path = checkpoints
            .persistent_index_path(&ws)
            .expect("index path")
            .with_extension("hashes");
        let stamp = file_stamp(&fs::metadata(ws.join("same.rs")).expect("stat")).expect("stamp");
        let mut cache = BTreeMap::new();
        cache.insert(
            "same.rs".to_owned(),
            CachedHash {
                stamp,
                sha256: "cached".to_owned(),
            },
        );
        fs::write(&cache_path, serde_json::to_vec(&cache).expect("encode")).expect("write");

        fs::write(ws.join("edit.rs"), "v2\n").expect("modify");
        checkpoints.record(&tid, 1, &ws).expect("second capture");
        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 1)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        assert_eq!(
            manifest.files.get("same.rs").map(String::as_str),
            Some("cached")
        );
        assert_eq!(manifest.files.get("edit.rs"), Some(&sha256_hex(b"v2\n")));
    }

    #[test]
    fn git_checkpoint_does_not_trust_stamps_from_the_last_moments() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "aaaa\n").expect("write");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        // Same size, and mtime forced back to the captured value: only a fresh read can tell.
        let meta = fs::metadata(ws.join("app.rs")).expect("stat");
        let mtime = meta.modified().expect("mtime");
        fs::write(ws.join("app.rs"), "bbbb\n").expect("rewrite");
        fs::File::options()
            .write(true)
            .open(ws.join("app.rs"))
            .expect("open")
            .set_modified(mtime)
            .expect("restore mtime");

        checkpoints.record(&tid, 1, &ws).expect("second capture");
        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 1)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        assert_eq!(manifest.files.get("app.rs"), Some(&sha256_hex(b"bbbb\n")));
    }

    fn manifest_files(
        checkpoints: &CheckpointStore,
        tid: &ThreadId,
        frame: u64,
    ) -> BTreeMap<String, String> {
        let raw = fs::read_to_string(checkpoints.manifest_path(tid, frame)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        manifest.files
    }

    #[cfg(unix)]
    #[test]
    fn git_rewind_flags_a_retargeted_symlink() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("first.txt"), "same\n").expect("write first");
        fs::write(ws.join("second.txt"), "same\n").expect("write second");
        std::os::unix::fs::symlink("first.txt", ws.join("link.txt")).expect("symlink");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        // Same bytes behind the link, but the link itself now says something else, and a
        // rewind would silently put the old target back.
        fs::remove_file(ws.join("link.txt")).expect("remove link");
        std::os::unix::fs::symlink("second.txt", ws.join("link.txt")).expect("retarget");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("retargeted link must conflict");
        match err {
            CoreError::DirtyWorkspaceConflict {
                conflicting_files, ..
            } => {
                assert_eq!(conflicting_files, vec!["link.txt".to_owned()]);
            }
            other => panic!("expected a dirty-workspace conflict, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn git_rewind_ignores_edits_behind_a_symlink_to_an_ignored_file() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join(".gitignore"), "build/\n").expect("write gitignore");
        fs::create_dir_all(ws.join("build")).expect("build dir");
        fs::write(ws.join("build/out.txt"), "v1\n").expect("write output");
        std::os::unix::fs::symlink("build/out.txt", ws.join("latest.txt")).expect("symlink");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        // The snapshot holds the link, not the ignored file it points to, so a rewind never
        // touches that file and editing it is no reason to refuse.
        fs::write(ws.join("build/out.txt"), "v2\n").expect("rebuild output");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("unchanged link must rewind without force");
        assert_eq!(
            fs::read_to_string(ws.join("build/out.txt")).expect("read output"),
            "v2\n"
        );
    }

    #[test]
    fn git_checkpoint_leaves_out_files_the_repository_tracks_but_ignores() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        fs::write(ws.join("local.env"), "SECRET=1\n").expect("write local config");
        git(&ws, &["add", "app.rs", "local.env"]);
        fs::write(ws.join(".gitignore"), "local.env\n").expect("write gitignore");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints.record(&tid, 0, &ws).expect("capture");

        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
        assert!(!manifest_files(&checkpoints, &tid, 0).contains_key("local.env"));
    }

    #[test]
    fn git_checkpoint_drops_ignored_entries_with_unusual_names() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("keep.rs"), "v1\n").expect("write keep");
        let odd = ["line\nbreak.log", "\"quoted\" name.log", "tab\there.log"];
        for name in odd {
            fs::write(ws.join(name), "tmp\n").expect("write odd name");
        }

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        assert_eq!(
            checkpoints.record(&tid, 0, &ws).expect("first").file_count,
            4
        );

        fs::write(ws.join(".gitignore"), "*.log\n").expect("write gitignore");
        let info = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
        let files = manifest_files(&checkpoints, &tid, 1);
        assert_eq!(
            files.keys().cloned().collect::<Vec<_>>(),
            vec![".gitignore".to_owned(), "keep.rs".to_owned()]
        );
    }

    /// A repository whose `*.slow` files pass through a clean filter that takes `seconds`.
    #[cfg(unix)]
    fn slow_repo(ws: &Path, seconds: u32) {
        init_repo(ws);
        git(
            ws,
            &[
                "config",
                "filter.slow.clean",
                &format!("sleep {seconds}; cat"),
            ],
        );
        fs::write(ws.join(".gitattributes"), "*.slow filter=slow\n").expect("attributes");
        fs::write(ws.join("data.slow"), "payload\n").expect("write slow file");
    }

    #[cfg(unix)]
    #[test]
    fn git_capture_in_one_workspace_does_not_wait_for_another() {
        let dir = tempdir().expect("tempdir");
        let slow_ws = dir.path().join("slow");
        slow_repo(&slow_ws, 3);
        let fast_ws = dir.path().join("fast");
        init_repo(&fast_ws);
        fs::write(fast_ws.join("app.rs"), "v1\n").expect("write app");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let slow_tid = seed_thread(&sessions, &slow_ws);
        let fast_tid = seed_thread(&sessions, &fast_ws);

        std::thread::scope(|scope| {
            let slow = scope.spawn(|| checkpoints.record(&slow_tid, 0, &slow_ws));
            std::thread::sleep(Duration::from_millis(300));
            let started = Instant::now();
            checkpoints
                .record(&fast_tid, 0, &fast_ws)
                .expect("fast capture");
            let waited = started.elapsed();
            assert!(
                waited < Duration::from_millis(1500),
                "capture in an unrelated workspace waited {waited:?}"
            );
            slow.join().expect("join").expect("slow capture");
        });
    }

    #[cfg(unix)]
    #[test]
    fn git_capture_gives_up_at_the_deadline_and_recovers() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        slow_repo(&ws, 30);

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_secs(1));
        let tid = seed_thread(&sessions, &ws);
        let started = Instant::now();
        let err = checkpoints
            .record(&tid, 0, &ws)
            .expect_err("a stalled git must not hold the capture");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert!(err.to_string().contains("capture deadline"), "{err}");
        assert!(checkpoints.get(&tid, 0).expect("get").is_none());
        let leftovers: Vec<_> = fs::read_dir(checkpoints.root_dir().join("indexes"))
            .expect("indexes dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("snapshot-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        git(&ws, &["config", "--unset", "filter.slow.clean"]);
        let restarted = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let info = restarted
            .record(&tid, 0, &ws)
            .expect("capture after a restart");
        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn git_capture_skips_a_timed_out_workspace_until_restart() {
        let dir = tempdir().expect("tempdir");
        let slow_ws = dir.path().join("slow");
        slow_repo(&slow_ws, 30);
        let other_ws = dir.path().join("other");
        init_repo(&other_ws);
        fs::write(other_ws.join("app.rs"), "v1\n").expect("write app");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_secs(1));
        let slow_tid = seed_thread(&sessions, &slow_ws);
        let other_tid = seed_thread(&sessions, &other_ws);
        checkpoints
            .record(&slow_tid, 0, &slow_ws)
            .expect_err("first capture times out");

        // The next turn must not wait out the deadline again.
        let started = Instant::now();
        let err = checkpoints
            .record(&slow_tid, 1, &slow_ws)
            .expect_err("timed-out workspace is skipped");
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "{:?}",
            started.elapsed()
        );
        assert!(err.to_string().contains("until restart"), "{err}");

        // Only that workspace is skipped.
        checkpoints
            .record(&other_tid, 0, &other_ws)
            .expect("other workspace still captures");
    }
}
