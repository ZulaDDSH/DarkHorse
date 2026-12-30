use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Read, Write as _};
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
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
use crate::session::confined::{parents_are_real_dirs, remove_entry, write_confined};

pub const MAX_CHECKPOINT_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CHECKPOINT_FILES: usize = 10_000;
/// Longest a workspace capture may take before it is abandoned. Captures run before every
/// turn, so a capture that stalls (a slow clean filter, a hung file system) must not hold the
/// turn indefinitely.
pub const GIT_CAPTURE_TIMEOUT: Duration = Duration::from_mins(1);
/// How long past the deadline the caller still waits for the capture worker to stop its git
/// process and clean up after itself.
const CAPTURE_GRACE: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(2);
const MAX_HASH_ARG_BYTES: usize = 8 * 1024;
const MAX_LFS_POINTER_BYTES: u64 = 1024;
/// Stat data newer than this is not trusted: a file changed again within the clock's
/// resolution can keep the same stamp.
const SETTLE_MARGIN: Duration = Duration::from_secs(2);
/// Git-tree manifests from this version on use workspace-relative keys and `links`.
const MANIFEST_VERSION: u32 = 1;
const INDEX_CACHE_MAGIC: &[u8] = b"darkhorse-index-cache v1\n";
/// Part of every cache fingerprint. Change it whenever cached index entries are produced
/// differently, so caches written under the old rules are never reused. v2: git compares
/// change times and full stat data, so caches written when the repository relaxed that are
/// not trusted.
const CACHE_POLICY: &str = "index-cache v2";
/// Settings every checkpoint git call runs with. Hooks and fsmonitor run programs and add
/// nothing to a snapshot, and the index settings must not let cached entries skip a check.
const GIT_SETTINGS: [&str; 7] = [
    "core.fsmonitor=false",
    "core.ignoreStat=false",
    "core.untrackedCache=false",
    "core.splitIndex=false",
    "core.autocrlf=false",
    "core.trustctime=true",
    "core.checkStat=default",
];
/// Config keys in a repository's own config that make checkpoints refuse it: filters run
/// programs, and includes pull in config files the copy made for a capture would not cover.
const REFUSED_REPOSITORY_CONFIG: &str =
    r"^(filter\..*\.(clean|smudge|process)|include\..*|includeif\..*)$";
/// The private git directory's stand-in for the user's global and system config.
const USER_CONFIG: &str = "user-config";
/// The store holds copies of git config, so no git listing or snapshot may see any of it.
const STORE_IGNORE: &[u8] = b"*\n";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CheckpointManifest {
    info: CheckpointInfo,
    /// SHA-256 of each entry the way older builds compute and check it: a file's raw bytes, or
    /// for a symlink the bytes of the regular file it points to ("" when there is none). Its
    /// meaning never changes, so an older build can still rewind a newer checkpoint.
    files: BTreeMap<String, String>,
    /// 0 for manifests older builds wrote. From [`MANIFEST_VERSION`] on, git-tree keys are
    /// relative to the workspace directory and symlinks are checked through `links`.
    #[serde(default, skip_serializing_if = "is_zero")]
    version: u32,
    /// SHA-256 of each symlink's own target bytes, which is what git stores for it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    links: BTreeMap<String, String>,
    /// Tracked files the capture left out because the ignore rules matched them then. A
    /// rewind keeps them even when the rules have changed since.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    omitted: BTreeSet<String>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &u32) -> bool {
    *value == 0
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
    /// Creation time and attributes, where the platform has no change time or inode.
    created: u64,
    attributes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedHash {
    stamp: FileStamp,
    /// Blob id git recorded for the entry. Git rehashes a file it does not trust, so a
    /// changed blob id catches a change the stamp alone misses.
    oid: String,
    link: bool,
    sha256: String,
    /// For a symlink, the regular file it points to as older builds hash it.
    #[serde(default)]
    referent: Option<CachedReferent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedReferent {
    stamp: FileStamp,
    sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryKind {
    File,
    Symlink,
    Gitlink,
}

impl EntryKind {
    fn from_mode(mode: &str) -> Self {
        match mode {
            "120000" => Self::Symlink,
            "160000" => Self::Gitlink,
            _ => Self::File,
        }
    }
}

/// Where a workspace sits in its repository.
#[derive(Debug, Clone)]
struct RepoLocation {
    toplevel: PathBuf,
    /// The workspace directory relative to `toplevel`, with a trailing slash, or "".
    prefix: String,
    git_dir: PathBuf,
    common_dir: PathBuf,
    objects_dir: PathBuf,
}

/// A private git directory for one capture or rewind. Git reads the repository's own config
/// and rule files from copies made once, after they were checked, so a change to the
/// repository later in the run cannot hand git a program to run. Objects are still read from
/// and written to the repository.
#[derive(Debug)]
struct BoundRepo {
    dir: PathBuf,
    work_tree: PathBuf,
    objects_dir: PathBuf,
    /// The repository's `info/attributes` as copied, which is what git reads.
    info_attributes: Option<Vec<u8>>,
}

impl Drop for BoundRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The rules fingerprint of an index, and whether every rule file had settled before the run.
#[derive(Debug, PartialEq, Eq)]
struct Rules {
    digest: String,
    settled: bool,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestPoint {
    RepositoryBound,
    CacheLoaded,
    FileRead,
}

/// Runs test code at a [`TestPoint`], standing in for something that changes the workspace
/// while a capture runs.
#[cfg(test)]
#[derive(Clone)]
struct TestHook(Arc<dyn Fn(TestPoint) + Send + Sync>);

#[cfg(test)]
impl std::fmt::Debug for TestHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TestHook")
    }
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
    /// Workspaces whose capture ran past the deadline. They are skipped until the process
    /// restarts, so a workspace that cannot be captured in time does not make every turn wait
    /// out the full deadline again. The lock is never held across git.
    timed_out: Arc<Mutex<HashSet<PathBuf>>>,
    /// Environment added to every checkpoint git call. Only tests set it.
    git_env: Arc<[(OsString, OsString)]>,
    /// Makes the capture worker stall before it starts, standing in for a hung file system.
    #[cfg(test)]
    stall: Option<Duration>,
    #[cfg(test)]
    hook: Option<TestHook>,
}

impl CheckpointStore {
    pub fn new(root_dir: PathBuf) -> Self {
        Self {
            root_dir,
            capture_timeout: GIT_CAPTURE_TIMEOUT,
            timed_out: Arc::default(),
            git_env: Arc::from(default_git_env()),
            #[cfg(test)]
            stall: None,
            #[cfg(test)]
            hook: None,
        }
    }

    /// Replaces the capture deadline, [`GIT_CAPTURE_TIMEOUT`] by default.
    #[must_use]
    pub fn with_capture_timeout(mut self, timeout: Duration) -> Self {
        self.capture_timeout = timeout;
        self
    }

    #[cfg(test)]
    fn with_git_env(mut self, env: Vec<(OsString, OsString)>) -> Self {
        self.git_env = self.git_env.iter().cloned().chain(env).collect();
        self
    }

    #[cfg(test)]
    fn with_stall(mut self, stall: Duration) -> Self {
        self.stall = Some(stall);
        self
    }

    #[cfg(test)]
    fn with_hook(mut self, hook: impl Fn(TestPoint) + Send + Sync + 'static) -> Self {
        self.hook = Some(TestHook(Arc::new(hook)));
        self
    }

    #[cfg(test)]
    fn reached(&self, point: TestPoint) {
        if let Some(hook) = &self.hook {
            (hook.0)(point);
        }
    }

    pub fn from_sessions_dir(sessions_root: &Path) -> Self {
        let root = sessions_root.join("checkpoints");
        // An older build's store may not be ignored yet; captures retry and report failures.
        if root.is_dir() {
            let _ = ignore_store(&root);
        }
        Self::new(root)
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
        let thread_dir = self.thread_dir(thread_id);
        fs::create_dir_all(&thread_dir)?;

        let manifest = self.capture_within_deadline(thread_id, frame_id, workspace_dir)?;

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
        // Frame ids are raw line positions, which compaction leaves behind; refuse before any write.
        if sessions.has_compaction(thread_id)? {
            return Err(CoreError::InvalidConfig(
                "rewinding is not available on a compacted thread yet".to_owned(),
            ));
        }
        sessions.validate_frame_range(thread_id, frame_id)?;
        let raw = fs::read_to_string(&manifest_path)?;
        let mut manifest: CheckpointManifest = serde_json::from_str(&raw)?;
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

        // Older snapshots can hold the store itself, which a rewind must not write back.
        let store = store_prefix(&self.root_dir, &workspace_dir);
        if let Some(store) = &store {
            manifest.files.retain(|rel, _| !rel.starts_with(store));
        }

        let restored_files = match manifest.info.storage_kind {
            CheckpointStorageKind::GitTree => {
                self.restore_git_tree(&workspace_dir, &manifest, store.as_deref(), force)?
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

    /// Runs the whole capture, repository detection and file reads included, on a worker
    /// thread, and waits for it only until the deadline. A capture stuck where no git process
    /// can be killed (a hung file system) then still releases the turn.
    fn capture_within_deadline(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
    ) -> Result<CheckpointManifest, CoreError> {
        let key = workspace_dir.to_path_buf();
        if self.has_timed_out(&key) {
            return Err(CoreError::InvalidConfig(format!(
                "workspace checkpoint skipped: an earlier capture of {} ran past the capture \
                 deadline, so checkpoints for it are off until restart",
                workspace_dir.display()
            )));
        }
        let deadline = Instant::now() + self.capture_timeout;
        let (sender, receiver) = mpsc::channel();
        let store = self.clone();
        let worker_thread = thread_id.clone();
        let worker_dir = key.clone();
        thread::Builder::new()
            .name("checkpoint-capture".to_owned())
            .spawn(move || {
                let result = store.capture(&worker_thread, frame_id, &worker_dir, deadline);
                let _ = sender.send((result, Instant::now()));
            })?;

        // The grace period is for the worker to stop git and clean up. A capture that only
        // finished during it still missed the deadline.
        let wait = deadline.saturating_duration_since(Instant::now()) + CAPTURE_GRACE;
        let (result, ran_late) = settle_capture(receiver.recv_timeout(wait), deadline);
        if ran_late {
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
        result
    }

    fn capture(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
        deadline: Instant,
    ) -> Result<CheckpointManifest, CoreError> {
        #[cfg(test)]
        if let Some(stall) = self.stall {
            thread::sleep(stall);
        }
        if !workspace_dir.is_dir() {
            return Err(CoreError::InvalidConfig(format!(
                "workspace directory does not exist: {}",
                workspace_dir.display()
            )));
        }
        let git = self.git(workspace_dir, Some(deadline));
        match locate_worktree(&git)? {
            Some(location) => self.capture_git_tree(thread_id, frame_id, &git, &location),
            None => self.capture_file_backup(thread_id, frame_id, workspace_dir, deadline),
        }
    }

    fn git<'a>(&'a self, workspace_dir: &'a Path, deadline: Option<Instant>) -> Git<'a> {
        Git {
            workspace_dir,
            deadline,
            hooks_dir: self.root_dir.join("no-hooks"),
            env: &self.git_env,
            bound: None,
            #[cfg(test)]
            hook: self.hook.as_ref(),
        }
    }

    fn capture_git_tree(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        git: &Git<'_>,
        location: &RepoLocation,
    ) -> Result<CheckpointManifest, CoreError> {
        let bound = bind_repository(
            &self.root_dir,
            git,
            location,
            "workspace checkpoint skipped",
        )?;
        let bound_git = git.bound_to(&bound);
        #[cfg(test)]
        self.reached(TestPoint::RepositoryBound);
        let cache = self.index_cache_path(git.workspace_dir)?;
        let tree_oid = snapshot_git_tree(&bound_git, location, &cache)?;
        let (files, links) = hash_tree_entries(&bound_git, location, &tree_oid, &cache)?;
        // A tracked file that is on disk but not in the tree was left out by the rules the tree
        // was staged under, whatever the ignore rules say by now. Listing runs no program.
        let omitted = list_paths(git, &["ls-files", "-z"])?
            .into_iter()
            .filter(|rel| {
                !files.contains_key(rel)
                    && fs::symlink_metadata(git.workspace_dir.join(rel)).map_or_else(
                        |err| err.kind() != ErrorKind::NotFound,
                        |meta| !meta.is_dir(),
                    )
            })
            .collect();

        let info = CheckpointInfo {
            thread_id: thread_id.clone(),
            frame_id,
            workspace_dir: git.workspace_dir.to_string_lossy().into_owned(),
            storage_kind: CheckpointStorageKind::GitTree,
            snapshot_ref: tree_oid,
            file_count: files.len(),
            created_at: Utc::now(),
        };

        Ok(CheckpointManifest {
            info,
            files,
            version: MANIFEST_VERSION,
            links,
            omitted,
        })
    }

    fn has_timed_out(&self, key: &Path) -> bool {
        self.timed_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key)
    }

    /// Cached index reused across checkpoints of one workspace. Its hash cache sits beside it.
    fn index_cache_path(&self, workspace_dir: &Path) -> Result<PathBuf, CoreError> {
        let indexes_dir = self.root_dir.join("indexes");
        fs::create_dir_all(&indexes_dir)?;
        let canonical =
            fs::canonicalize(workspace_dir).unwrap_or_else(|_| workspace_dir.to_path_buf());
        let key = sha256_hex(canonical.to_string_lossy().as_bytes());
        // Earlier builds kept the index and its fingerprint in two files.
        for stale in ["index", "attrs"] {
            let _ = fs::remove_file(indexes_dir.join(format!("{key}.{stale}")));
        }
        Ok(indexes_dir.join(format!("{key}.cache")))
    }

    fn restore_git_tree(
        &self,
        workspace_dir: &Path,
        manifest: &CheckpointManifest,
        store: Option<&str>,
        force: bool,
    ) -> Result<usize, CoreError> {
        let git = self.git(workspace_dir, None);
        let location = locate_worktree(&git)?.ok_or_else(|| {
            CoreError::InvalidConfig(format!(
                "checkpoint workspace is no longer a git work tree: {}",
                workspace_dir.display()
            ))
        })?;
        // Checkout runs smudge filters, so a rewind holds the repository to the same rules a
        // capture does.
        let bound = bind_repository(&self.root_dir, &git, &location, "rewind refused")?;
        let bound_git = git.bound_to(&bound);
        verify_git_snapshot_objects(&bound_git, &manifest.info.snapshot_ref)?;
        let kinds = snapshot_entry_kinds(&bound_git, &location, manifest)?;
        let kind_of = |rel: &str| kinds.get(rel).copied().unwrap_or(EntryKind::File);
        let untracked = list_paths(&git, &["ls-files", "-z", "--others", "--exclude-standard"])?;
        let snapshot_paths: BTreeSet<&String> = manifest.files.keys().collect();
        // Captures leave out tracked files the ignore rules match, so they are not part of
        // the snapshot either and a rewind must not take them away. The capture lists the ones
        // it left out, since the rules may have changed since; older manifests only have the
        // rules in force now.
        let mut kept: BTreeSet<String> = manifest.omitted.clone();
        kept.extend(list_paths(
            &git,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--ignored",
                "--exclude-standard",
            ],
        )?);
        // Tracked since the capture, or otherwise absent from it: the rewind removes these.
        let removable: Vec<String> = list_paths(&git, &["ls-files", "-z"])?
            .into_iter()
            .filter(|rel| !snapshot_paths.contains(rel) && !kept.contains(rel))
            .collect();
        if !force {
            let mut conflicts = unstaged_edits(&git, workspace_dir, &removable)?;
            for rel in &untracked {
                let full_path = workspace_dir.join(rel);
                let unchanged_snapshot_file = manifest.files.contains_key(rel)
                    && entry_unchanged(manifest, rel, kind_of(rel), &full_path);
                if !unchanged_snapshot_file {
                    conflicts.push(rel.clone());
                }
            }
            for rel in manifest.files.keys() {
                let full_path = workspace_dir.join(rel);
                if !entry_unchanged(manifest, rel, kind_of(rel), &full_path) {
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
        for rel in &removable {
            restored = restored.saturating_add(remove_entry(workspace_dir, rel)?);
        }

        if force {
            for rel in &untracked {
                if !snapshot_paths.contains(rel) {
                    restored = restored.saturating_add(remove_entry(workspace_dir, rel)?);
                }
            }
        }

        if !manifest.files.is_empty() {
            fs::create_dir_all(&self.root_dir)?;
            let tmp_index = self.root_dir.join(format!("index-{}.tmp", Uuid::new_v4()));
            let checked_out =
                read_and_check_out(&bound_git, &tmp_index, &manifest.info.snapshot_ref, store);
            let _ = fs::remove_file(&tmp_index);
            let _ = fs::remove_file(index_lock_path(&tmp_index));
            checked_out?;
            restored = restored.saturating_add(manifest.files.len());
        }

        Ok(restored)
    }

    fn capture_file_backup(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
        deadline: Instant,
    ) -> Result<CheckpointManifest, CoreError> {
        // Blobs are copies of workspace files, ignored ones included.
        ignore_store(&self.root_dir)?;
        let blobs_dir = self.blobs_dir();
        fs::create_dir_all(&blobs_dir)?;

        let mut files = BTreeMap::new();
        let canonical_store = fs::canonicalize(&self.root_dir).ok();
        let workspace_files = collect_workspace_files(workspace_dir, canonical_store.as_deref())?;

        for (rel, full_path) in workspace_files {
            if Instant::now() >= deadline {
                return Err(capture_timed_out("copying workspace files"));
            }
            #[cfg(test)]
            self.reached(TestPoint::FileRead);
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
            version: 0,
            links: BTreeMap::new(),
            omitted: BTreeSet::new(),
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

        // Runs with `force` too: a path outside the workspace must fail before anything is
        // removed.
        for rel in manifest.files.keys() {
            // A directory replaced by a symlink would send the restored file elsewhere.
            if !parents_are_real_dirs(workspace_dir, rel)? && !force {
                modified_files.push(rel.clone());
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
                restored = restored.saturating_add(remove_entry(workspace_dir, rel)?);
            }
        }

        let blobs_dir = self.blobs_dir();
        for (rel, hash) in &manifest.files {
            // Rewriting an identical file would only lose its permissions and access rules.
            let path = workspace_dir.join(rel);
            if parents_are_real_dirs(workspace_dir, rel)?
                && fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file())
                && sha256_file(&path).is_ok_and(|actual| actual == *hash)
            {
                restored = restored.saturating_add(1);
                continue;
            }
            let blob_path = blobs_dir.join(hash);
            let bytes = fs::read(&blob_path)?;
            write_confined(workspace_dir, rel, &bytes)?;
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

/// Tests pin the attribute lookup, so a `GIT_ATTR_NOSYSTEM` where they run cannot turn off the
/// cache they exercise.
fn default_git_env() -> Vec<(OsString, OsString)> {
    if cfg!(test) {
        vec![("GIT_ATTR_NOSYSTEM".into(), "0".into())]
    } else {
        Vec::new()
    }
}

/// A capture's result, and whether the capture ran past `deadline`. A result is judged by when
/// the worker finished it, not by when the caller got round to reading it.
fn settle_capture<T>(
    received: Result<(Result<T, CoreError>, Instant), mpsc::RecvTimeoutError>,
    deadline: Instant,
) -> (Result<T, CoreError>, bool) {
    match received {
        Ok((Ok(_), finished)) if finished > deadline => {
            (Err(capture_timed_out("workspace capture")), true)
        }
        Ok((result, finished)) => {
            let ran_late = result.is_err() && finished >= deadline;
            (result, ran_late)
        }
        Err(mpsc::RecvTimeoutError::Timeout) => (Err(capture_timed_out("workspace capture")), true),
        Err(mpsc::RecvTimeoutError::Disconnected) => (
            Err(CoreError::InvalidConfig(
                "workspace checkpoint capture stopped unexpectedly".to_owned(),
            )),
            Instant::now() >= deadline,
        ),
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

/// Finds the repository the workspace is in. `None` when it is not inside a git work tree,
/// or git cannot run at all. Each path comes from its own call, so a newline inside a path
/// is kept rather than read as the end of it.
fn locate_worktree(git: &Git<'_>) -> Result<Option<RepoLocation>, CoreError> {
    if git
        .line(&["rev-parse", "--is-inside-work-tree"])?
        .as_deref()
        != Some("true")
    {
        return Ok(None);
    }
    let Some(toplevel) = git
        .line(&["rev-parse", "--show-toplevel"])?
        .filter(|path| !path.is_empty())
    else {
        return Ok(None);
    };
    let Some(prefix) = git.line(&["rev-parse", "--show-prefix"])? else {
        return Ok(None);
    };
    let Some(git_dir) = git.line(&["rev-parse", "--absolute-git-dir"])? else {
        return Ok(None);
    };
    let Some(common_dir) =
        git.line(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?
    else {
        return Ok(None);
    };
    let Some(objects_dir) = git.line(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "objects",
    ])?
    else {
        return Ok(None);
    };
    Ok(Some(RepoLocation {
        toplevel: PathBuf::from(toplevel),
        prefix,
        git_dir: PathBuf::from(git_dir),
        common_dir: PathBuf::from(common_dir),
        objects_dir: PathBuf::from(objects_dir),
    }))
}

/// Copies the repository's own config and rule files into a private git directory under
/// `root`, and refuses the repository when that config sets up a filter or includes other
/// files. Checkpoints run git on their own, in whatever workspace a thread names, so a
/// program the repository chose is never run. Filters in the user's global or system config
/// (git-lfs installs itself there) are the user's own and still run.
fn bind_repository(
    root: &Path,
    git: &Git<'_>,
    location: &RepoLocation,
    action: &str,
) -> Result<BoundRepo, CoreError> {
    ignore_store(root)?;
    let dir = root.join("repos").join(Uuid::new_v4().to_string());
    fs::create_dir_all(dir.join("refs"))?;
    fs::create_dir_all(dir.join("info"))?;
    let mut bound = BoundRepo {
        dir,
        work_tree: location.toplevel.clone(),
        objects_dir: location.objects_dir.clone(),
        info_attributes: None,
    };
    let mut config = fs::read(location.common_dir.join("config"))?;
    if let Some(worktree_config) = read_if_present(&location.git_dir.join("config.worktree"))? {
        config.push(b'\n');
        config.extend_from_slice(&worktree_config);
    }
    fs::write(bound.dir.join("config"), config)?;
    write_user_config(git, location, &bound.dir.join(USER_CONFIG))?;
    fs::write(bound.dir.join("HEAD"), "ref: refs/heads/checkpoint\n")?;
    let info = location.common_dir.join("info");
    if let Some(exclude) = read_if_present(&info.join("exclude"))? {
        fs::write(bound.dir.join("info").join("exclude"), exclude)?;
    }
    if let Some(attributes) = read_if_present(&info.join("attributes"))? {
        fs::write(bound.dir.join("info").join("attributes"), &attributes)?;
        bound.info_attributes = Some(attributes);
    }

    // The copy is checked, and it is the only repository config git reads from here on.
    let copy = Git {
        workspace_dir: &bound.dir,
        ..git.clone()
    };
    let output = copy.run(
        None,
        &[
            "config",
            "--file",
            "config",
            "-z",
            "--get-regexp",
            REFUSED_REPOSITORY_CONFIG,
        ],
        None,
    )?;
    // Status 1 means no key matched.
    if !output.status.success() && output.status.code() != Some(1) {
        return Err(git_failed("config", &output));
    }
    if let Some(entry) = output
        .stdout
        .split(|&b| b == 0)
        .find(|entry| !entry.is_empty())
    {
        let key = entry.split(|&b| b == b'\n').next().unwrap_or_default();
        return Err(CoreError::InvalidConfig(format!(
            "{action}: the repository at {} sets {} in its own config. Checkpoints do not run \
             a git filter a repository sets up for itself or follow its config includes; move \
             that setting to your global git config to checkpoint this workspace",
            git.workspace_dir.display(),
            String::from_utf8_lossy(key)
        )));
    }
    // The private directory keeps its refs as plain files. Status 5 means none was set.
    let output = copy.run(
        None,
        &[
            "config",
            "--file",
            "config",
            "--unset-all",
            "extensions.refstorage",
        ],
        None,
    )?;
    if !output.status.success() && output.status.code() != Some(5) {
        return Err(git_failed("config", &output));
    }
    Ok(bound)
}

/// Makes git ignore everything under `root`, which may sit inside the workspace. It is in
/// place before any config is copied there.
fn ignore_store(root: &Path) -> Result<(), CoreError> {
    let path = root.join(".gitignore");
    let in_place = || {
        fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() == 2)
            && fs::read(&path).is_ok_and(|bytes| bytes == STORE_IGNORE)
    };
    if in_place() {
        return Ok(());
    }
    fs::create_dir_all(root)?;
    // Renamed into place: git never reads a partial file, and a link is replaced, not followed.
    let tmp = root.join(format!("gitignore-{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, STORE_IGNORE)?;
    if let Err(err) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        // A concurrent run may have put it there first.
        if !in_place() {
            return Err(err.into());
        }
    }
    Ok(())
}

/// The store's path inside the workspace, in manifest form with a trailing slash, or `None`
/// when the workspace does not contain it.
fn store_prefix(root: &Path, workspace_dir: &Path) -> Option<String> {
    let root = fs::canonicalize(root).ok()?;
    let workspace = fs::canonicalize(workspace_dir).ok()?;
    let rel = normalize_relative_path(&workspace, &root).ok()?;
    (!rel.is_empty()).then(|| format!("{rel}/"))
}

/// Writes the user's and system's settings, as git resolves them for the repository itself, to
/// `path`. A `includeIf "gitdir:..."` in them would not match the private git directory.
fn write_user_config(git: &Git<'_>, location: &RepoLocation, path: &Path) -> Result<(), CoreError> {
    let output = git.run(None, &["config", "--list", "--show-scope", "-z"], None)?;
    if !output.status.success() {
        return Err(git_failed("config", &output));
    }
    // git-lfs keeps objects under the git directory by default, and the private one is deleted
    // after the run. This comes first so that the user's own setting still wins.
    let mut config = b"[lfs]\n\tstorage = ".to_vec();
    let lfs = location.common_dir.join("lfs");
    push_quoted(&mut config, lfs.to_string_lossy().as_bytes(), true);
    config.push(b'\n');

    let mut fields = output.stdout.split(|&b| b == 0);
    while let (Some(scope), Some(entry)) = (fields.next(), fields.next()) {
        if scope != b"system" && scope != b"global" {
            continue;
        }
        let mut parts = entry.splitn(2, |&b| b == b'\n');
        let key = parts.next().unwrap_or_default();
        let value = parts.next();
        let (Some(first), Some(last)) = (
            key.iter().position(|&b| b == b'.'),
            key.iter().rposition(|&b| b == b'.'),
        ) else {
            continue;
        };
        let section = &key[..first];
        // Their contents are already part of the list.
        if section == b"include" || section == b"includeif" {
            continue;
        }
        config.push(b'[');
        config.extend_from_slice(section);
        if first < last {
            config.push(b' ');
            push_quoted(&mut config, &key[first + 1..last], false);
        }
        config.extend_from_slice(b"]\n\t");
        config.extend_from_slice(&key[last + 1..]);
        if let Some(value) = value {
            config.extend_from_slice(b" = ");
            push_quoted(&mut config, value, true);
        }
        config.push(b'\n');
    }

    // Global config can hold credentials.
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)?.write_all(&config)?;
    Ok(())
}

/// Quotes a config value or subsection name. Only values understand control-character escapes.
fn push_quoted(out: &mut Vec<u8>, text: &[u8], value: bool) {
    out.push(b'"');
    for &byte in text {
        match byte {
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', byte]),
            b'\n' if value => out.extend_from_slice(b"\\n"),
            b'\t' if value => out.extend_from_slice(b"\\t"),
            _ => out.push(byte),
        }
    }
    out.push(b'"');
}

fn read_if_present(path: &Path) -> Result<Option<Vec<u8>>, CoreError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

/// Writes a tree object holding the workspace's current non-ignored files, the same tree
/// `git add -A -- .` into an empty index produces. A cached index per workspace lets git skip
/// unchanged files by stat data. Each run works on its own copy of that cache, so concurrent
/// runs never share a lock and an interrupted run never leaves one behind.
fn snapshot_git_tree(
    git: &Git<'_>,
    location: &RepoLocation,
    cache: &Path,
) -> Result<String, CoreError> {
    let work = cache.with_file_name(format!("snapshot-{}.index", Uuid::new_v4()));
    let result = snapshot_with_cached_index(git, location, cache, &work);
    let _ = fs::remove_file(&work);
    let _ = fs::remove_file(index_lock_path(&work));
    result
}

fn snapshot_with_cached_index(
    git: &Git<'_>,
    location: &RepoLocation,
    cache: &Path,
    work: &Path,
) -> Result<String, CoreError> {
    let loaded = load_cached_index(git, location, cache, work)?;
    #[cfg(test)]
    git.reached(TestPoint::CacheLoaded);
    let config_before = conversion_config(git)?;
    let started = SystemTime::now();
    let mut reused = loaded.is_some();
    let mut tree_oid = match stage_and_write_tree(git, work, cache, reused) {
        Ok(tree_oid) => tree_oid,
        // The cached entries can name objects `git gc` has since pruned. An empty index
        // rehashes every file, so it never depends on them.
        Err(_) if reused && !git.past_deadline() => {
            reused = false;
            remove_if_present(work)?;
            stage_and_write_tree(git, work, cache, false)?
        }
        Err(err) => return Err(err),
    };
    let mut rules = rules_fingerprint(git, location, work, Some(started))?;
    // A rule that changed after the cache was checked may have left cached entries in the
    // tree that an empty index would convert differently, so the tree is built again.
    if reused && rules.as_ref().map(|rules| &rules.digest) != loaded.as_ref() {
        remove_if_present(work)?;
        tree_oid = stage_and_write_tree(git, work, cache, false)?;
        rules = rules_fingerprint(git, location, work, Some(started))?;
    }
    // Only rules that held for the whole run, and were not edited moments before it, describe
    // the entries this run cached. Otherwise the next run starts from an empty index.
    if conversion_config(git)? == config_before
        && let Some(rules) = rules
        && rules.settled
    {
        save_index_cache(cache, &rules.digest, work);
    }
    Ok(tree_oid)
}

/// Copies the cached index to `work` when it was written under the rules in force now, and
/// returns their fingerprint.
fn load_cached_index(
    git: &Git<'_>,
    location: &RepoLocation,
    cache: &Path,
    work: &Path,
) -> Result<Option<String>, CoreError> {
    let Some((fingerprint, index)) = read_index_cache(cache) else {
        return Ok(None);
    };
    if fs::write(work, index).is_err() {
        remove_if_present(work)?;
        return Ok(None);
    }
    // A damaged cache fails here as well, and is then simply not used.
    match rules_fingerprint(git, location, work, None) {
        Ok(Some(current)) if current.digest == fingerprint => return Ok(Some(fingerprint)),
        Err(err) if git.past_deadline() => return Err(err),
        _ => {}
    }
    // Normalization rules changed, so matching stat data no longer proves a cached blob is
    // what `git add` would store today.
    remove_if_present(work)?;
    Ok(None)
}

fn stage_and_write_tree(
    git: &Git<'_>,
    work: &Path,
    cache: &Path,
    reused: bool,
) -> Result<String, CoreError> {
    if reused {
        drop_ignored_entries(git, work)?;
        drop_unvouched_entries(git, work, cache)?;
    }
    stage_all(git, work)?;
    write_tree(git, work)
}

/// The cache file holds the fingerprint and the index together, so both are replaced in one
/// rename and a reader never pairs an index with another run's fingerprint.
fn read_index_cache(cache: &Path) -> Option<(String, Vec<u8>)> {
    let raw = fs::read(cache).ok()?;
    let rest = raw.strip_prefix(INDEX_CACHE_MAGIC)?;
    let newline = rest.iter().position(|&b| b == b'\n')?;
    let fingerprint = std::str::from_utf8(&rest[..newline]).ok()?.to_owned();
    let index = rest[newline + 1..].to_vec();
    (!fingerprint.is_empty() && !index.is_empty()).then_some((fingerprint, index))
}

/// The cache only speeds up the next run, so failing to save it is not an error.
fn save_index_cache(cache: &Path, fingerprint: &str, work: &Path) {
    let Ok(index) = fs::read(work) else {
        return;
    };
    let mut bytes = INDEX_CACHE_MAGIC.to_vec();
    bytes.extend_from_slice(fingerprint.as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(&index);
    let tmp = cache.with_file_name(format!("cache-{}.tmp", Uuid::new_v4()));
    if fs::write(&tmp, bytes).is_err() || fs::rename(&tmp, cache).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

fn remove_if_present(path: &Path) -> Result<(), CoreError> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(err.into()),
        _ => Ok(()),
    }
}

fn index_lock_path(index_path: &Path) -> PathBuf {
    let mut raw = index_path.as_os_str().to_owned();
    raw.push(".lock");
    PathBuf::from(raw)
}

/// Stages the workspace directory and nothing outside it.
fn stage_all(git: &Git<'_>, index_path: &Path) -> Result<(), CoreError> {
    let output = git.run(Some(index_path), &["add", "-A", "--", "."], None)?;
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

/// Removes cached entries for files the last capture did not hash after they settled, or
/// whose stat data has changed since. Git's own check can miss an edit made within the same
/// second as the cached entry, or one the repository's stat settings overlook; with the entry
/// gone, `git add` hashes the file again, so the tree holds what the manifest hashes.
fn drop_unvouched_entries(git: &Git<'_>, index_path: &Path, cache: &Path) -> Result<(), CoreError> {
    let hashed = read_hash_cache(cache);
    let listed = git.run(Some(index_path), &["ls-files", "-z"], None)?;
    if !listed.status.success() {
        return Err(git_failed("ls-files", &listed));
    }
    let mut unvouched = Vec::new();
    for raw in listed
        .stdout
        .split(|&b| b == 0)
        .filter(|raw| !raw.is_empty())
    {
        git.check_deadline("checking cached entries")?;
        let rel = String::from_utf8_lossy(raw);
        let vouched = hashed.get(rel.as_ref()).is_some_and(|entry| {
            fs::symlink_metadata(git.workspace_dir.join(rel.as_ref()))
                .ok()
                .and_then(|meta| file_stamp(&meta))
                == Some(entry.stamp)
        });
        if !vouched {
            unvouched.extend_from_slice(raw);
            unvouched.push(0);
        }
    }
    if unvouched.is_empty() {
        return Ok(());
    }
    let output = git.run(
        Some(index_path),
        &["update-index", "--force-remove", "-z", "--stdin"],
        Some(&unvouched),
    )?;
    if !output.status.success() {
        return Err(git_failed("update-index", &output));
    }
    Ok(())
}

/// The hashes the last capture of a workspace cached, keyed relative to the workspace.
fn read_hash_cache(cache: &Path) -> BTreeMap<String, CachedHash> {
    fs::read(cache.with_extension("hashes"))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// The config that decides how `git add` converts content. Status 1 means none is set.
fn conversion_config(git: &Git<'_>) -> Result<Vec<u8>, CoreError> {
    let output = git.run(
        None,
        &[
            "config",
            "-z",
            "--get-regexp",
            r"^(filter\..*|core\.(eol|safecrlf|checkroundtripencoding|filemode|symlinks))$",
        ],
        None,
    )?;
    if output.status.success() {
        Ok(output.stdout)
    } else if output.status.code() == Some(1) {
        Ok(Vec::new())
    } else {
        Err(git_failed("config", &output))
    }
}

/// Identifies the rules that decide how `git add` normalizes the files in `index_path`: the
/// `.gitattributes` in every directory that holds them or sits above the workspace, whether
/// tracked, ignored or untracked, the repository, global and system attribute files, and the
/// config that affects conversion. A change means cached blobs may no longer match. `None`
/// when git cannot say where its global or system attributes are, so no cache is trusted.
///
/// With `started`, [`Rules::settled`] is false when a rule file changed shortly before that
/// time or after it, since entries staged then may have been converted under earlier rules.
fn rules_fingerprint(
    git: &Git<'_>,
    location: &RepoLocation,
    index_path: &Path,
    started: Option<SystemTime>,
) -> Result<Option<Rules>, CoreError> {
    let mut hasher = Sha256::new();
    hasher.update(CACHE_POLICY.as_bytes());
    hasher.update([0]);

    let in_index = git.run(
        Some(index_path),
        &[
            "ls-files",
            "-s",
            "-z",
            "--full-name",
            "--",
            ":(top,glob)**/.gitattributes",
        ],
        None,
    )?;
    if !in_index.status.success() {
        return Err(git_failed("ls-files", &in_index));
    }
    hasher.update(&in_index.stdout);

    let listed = git.run(
        Some(index_path),
        &["ls-files", "-z", "--full-name", "--", ":(top)"],
        None,
    )?;
    if !listed.status.success() {
        return Err(git_failed("ls-files", &listed));
    }
    let mut dirs = BTreeSet::from([String::new()]);
    for path in split_nul(&listed.stdout)
        .iter()
        .map(String::as_str)
        .chain([location.prefix.as_str()])
    {
        for (end, _) in path.match_indices('/') {
            dirs.insert(path[..=end].to_owned());
        }
    }
    let mut rule_files: Vec<PathBuf> = dirs
        .iter()
        .map(|dir| location.toplevel.join(dir).join(".gitattributes"))
        .collect();
    // Git reads the repository's own attributes from the copy the capture made.
    match git.bound.map(|bound| bound.info_attributes.as_deref()) {
        Some(copied) => {
            hasher.update(b"info/attributes\0");
            hasher.update(copied.unwrap_or_default());
            hasher.update([0]);
        }
        None => {
            if let Some(path) = git.line(&[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "info/attributes",
            ])? {
                rule_files.push(PathBuf::from(path));
            }
        }
    }
    let Some(user_files) = user_attribute_files(git, location)? else {
        return Ok(None);
    };
    rule_files.extend(user_files);

    let settled_before = started.map(settle_cutoff);
    let mut settled = true;
    for path in rule_files {
        git.check_deadline("reading attribute files")?;
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if let Some(settled_before) = settled_before
            && !file_stamp(&meta).is_some_and(|stamp| stamp_is_settled(stamp, settled_before))
        {
            settled = false;
        }
        hasher.update(path.to_string_lossy().as_bytes());
        hasher.update([0]);
        hasher.update(fs::read(&path).unwrap_or_default());
        hasher.update([0]);
    }
    hasher.update(conversion_config(git)?);
    Ok(Some(Rules {
        digest: sha256_digest_hex(hasher),
        settled,
    }))
}

/// The global and system attribute files git reads, or `None` when git cannot say where
/// they are.
fn user_attribute_files(
    git: &Git<'_>,
    location: &RepoLocation,
) -> Result<Option<Vec<PathBuf>>, CoreError> {
    let mut files = Vec::new();
    for source in ["GIT_ATTR_GLOBAL", "GIT_ATTR_SYSTEM"] {
        let Some(path) = git.line(&["var", source])?.filter(|path| !path.is_empty()) else {
            return Ok(None);
        };
        // Git opens a relative path from the top of the work tree.
        files.push(location.toplevel.join(path));
    }
    Ok(Some(files))
}

/// SHA-256 of every entry in `tree_oid` as it is on disk, keyed relative to the workspace.
/// Returns the older-build `files` map and the symlink `links` map of a manifest. A cache
/// keyed by stat data and blob id means only entries changed since the last capture are read
/// again.
#[allow(clippy::type_complexity)]
fn hash_tree_entries(
    git: &Git<'_>,
    location: &RepoLocation,
    tree_oid: &str,
    cache: &Path,
) -> Result<(BTreeMap<String, String>, BTreeMap<String, String>), CoreError> {
    let entries = list_tree(git, tree_oid, true)?;
    let hashes_path = cache.with_extension("hashes");
    let previous = read_hash_cache(cache);
    let settled_before = settle_cutoff(SystemTime::now());

    let mut files = BTreeMap::new();
    let mut links = BTreeMap::new();
    let mut next = BTreeMap::new();
    for (path, kind, oid) in entries {
        git.check_deadline("hashing workspace files")?;
        let Some(rel) = path.strip_prefix(&location.prefix) else {
            continue;
        };
        let rel = rel.to_owned();
        let full_path = git.workspace_dir.join(&rel);
        if kind == EntryKind::Gitlink {
            // A nested repository: git records its commit, and older builds stored "".
            files.insert(rel, String::new());
            continue;
        }
        let link = kind == EntryKind::Symlink;
        let stamp = fs::symlink_metadata(&full_path)
            .ok()
            .and_then(|meta| file_stamp(&meta));
        let cached = stamp.and_then(|stamp| {
            previous
                .get(&rel)
                .filter(|entry| entry.stamp == stamp && entry.oid == oid && entry.link == link)
                .map(|entry| entry.sha256.clone())
        });
        let hash = match cached {
            Some(hash) => hash,
            None if link => link_digest(&full_path).unwrap_or_default(),
            None => sha256_file(&full_path).unwrap_or_default(),
        };
        let (referent, referent_cache) = if link {
            let previous = previous.get(&rel).and_then(|entry| entry.referent.as_ref());
            referent_digest(&full_path, previous, settled_before)
        } else {
            (String::new(), None)
        };
        if let Some(stamp) = stamp
            && !hash.is_empty()
            && stamp_is_settled(stamp, settled_before)
        {
            next.insert(
                rel.clone(),
                CachedHash {
                    stamp,
                    oid,
                    link,
                    sha256: hash.clone(),
                    referent: referent_cache,
                },
            );
        }
        if link {
            files.insert(rel.clone(), referent);
            links.insert(rel, hash);
        } else {
            files.insert(rel, hash);
        }
    }

    // The cache only speeds up the next capture, so failing to save it is not an error.
    if let Ok(serialized) = serde_json::to_vec(&next) {
        let tmp = hashes_path.with_file_name(format!("hashes-{}.tmp", Uuid::new_v4()));
        if fs::write(&tmp, serialized).is_err() || fs::rename(&tmp, &hashes_path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }
    Ok((files, links))
}

/// Paths, kinds and blob ids of every entry in a tree. With `full_tree` the paths are
/// relative to the repository root; without it git lists them the way older builds did.
fn list_tree(
    git: &Git<'_>,
    tree_oid: &str,
    full_tree: bool,
) -> Result<Vec<(String, EntryKind, String)>, CoreError> {
    let mut args = vec!["ls-tree", "-r", "-z"];
    if full_tree {
        args.push("--full-tree");
    }
    args.push(tree_oid);
    let output = git.run(None, &args, None)?;
    if !output.status.success() {
        return Err(git_failed("ls-tree", &output));
    }
    let mut entries = Vec::new();
    for record in output.stdout.split(|&b| b == 0) {
        let Some(tab) = record.iter().position(|&b| b == b'\t') else {
            continue;
        };
        let meta = String::from_utf8_lossy(&record[..tab]);
        let mut fields = meta.split_whitespace();
        let (Some(mode), Some(_), Some(oid)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        entries.push((
            String::from_utf8_lossy(&record[tab + 1..]).into_owned(),
            EntryKind::from_mode(mode),
            oid.to_owned(),
        ));
    }
    Ok(entries)
}

/// Kind of every snapshot entry, keyed the way the manifest keys them.
fn snapshot_entry_kinds(
    git: &Git<'_>,
    location: &RepoLocation,
    manifest: &CheckpointManifest,
) -> Result<BTreeMap<String, EntryKind>, CoreError> {
    let tree_oid = &manifest.info.snapshot_ref;
    if manifest.version < MANIFEST_VERSION {
        return Ok(list_tree(git, tree_oid, false)?
            .into_iter()
            .map(|(path, kind, _)| (path, kind))
            .collect());
    }
    Ok(list_tree(git, tree_oid, true)?
        .into_iter()
        .filter_map(|(path, kind, _)| {
            path.strip_prefix(&location.prefix)
                .map(|rel| (rel.to_owned(), kind))
        })
        .collect())
}

/// Confirms the snapshot tree and every object it references still exist in
/// the repository. Snapshot trees are not referenced by any ref, so `git gc`
/// may prune them; rewinding must fail before any workspace file is removed.
fn verify_git_snapshot_objects(git: &Git<'_>, tree_oid: &str) -> Result<(), CoreError> {
    if tree_oid.is_empty() || !tree_oid.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(CoreError::InvalidConfig(format!(
            "invalid git checkpoint snapshot ref `{tree_oid}`"
        )));
    }
    let output = git.run(None, &["rev-list", "--objects", "--quiet", tree_oid], None)?;
    if !output.status.success() {
        return Err(CoreError::InvalidConfig(format!(
            "git checkpoint snapshot {tree_oid} is no longer available: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

/// Whether a snapshot entry is still on disk exactly as captured, kind included.
fn entry_unchanged(
    manifest: &CheckpointManifest,
    rel: &str,
    kind: EntryKind,
    full_path: &Path,
) -> bool {
    let Ok(meta) = fs::symlink_metadata(full_path) else {
        return false;
    };
    let file_matches = |expected: Option<&String>| {
        expected
            .is_some_and(|expected| sha256_file(full_path).is_ok_and(|actual| &actual == expected))
    };
    match kind {
        // A nested repository is restored by its own git, never by a rewind, but something
        // other than a directory in its place is a change checkout would overwrite.
        EntryKind::Gitlink => meta.is_dir(),
        EntryKind::Symlink if manifest.version >= MANIFEST_VERSION => {
            meta.file_type().is_symlink()
                && manifest.links.get(rel).is_some_and(|expected| {
                    link_digest(full_path).is_ok_and(|actual| &actual == expected)
                })
        }
        // Older builds hashed the regular file a symlink points to.
        EntryKind::Symlink => {
            meta.file_type().is_symlink()
                && fs::metadata(full_path).is_ok_and(|target| target.is_file())
                && file_matches(manifest.files.get(rel))
        }
        EntryKind::File => meta.is_file() && file_matches(manifest.files.get(rel)),
    }
}

/// The paths among `rels` whose bytes on disk are not what the index holds, so deleting them
/// would lose an edit git cannot give back.
fn unstaged_edits(
    git: &Git<'_>,
    workspace_dir: &Path,
    rels: &[String],
) -> Result<Vec<String>, CoreError> {
    let mut edited = Vec::new();
    if rels.is_empty() {
        return Ok(edited);
    }
    let output = git.run(None, &["ls-files", "-s", "-z"], None)?;
    if !output.status.success() {
        return Err(git_failed("ls-files", &output));
    }
    // `<mode> <blob> <stage>\t<path>`. A conflicted path has no stage 0, so it counts as edited.
    let staged: BTreeMap<String, String> = split_nul(&output.stdout)
        .into_iter()
        .filter_map(|record| {
            let (meta, path) = record.split_once('\t')?;
            let mut fields = meta.split(' ').skip(1);
            let (oid, stage) = (fields.next()?, fields.next()?);
            (stage == "0").then(|| (path.to_owned(), oid.to_owned()))
        })
        .collect();
    let mut present = Vec::new();
    for rel in rels {
        if !parents_are_real_dirs(workspace_dir, rel)? {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(workspace_dir.join(rel)) else {
            continue;
        };
        if !meta.is_dir() {
            present.push((rel, meta.file_type().is_symlink()));
        }
    }
    let files: Vec<&str> = present
        .iter()
        .filter(|(_, is_link)| !is_link)
        .map(|(rel, _)| rel.as_str())
        .collect();
    let hashes = raw_hashes(git, &files)?;
    for (rel, is_link) in present {
        let path = workspace_dir.join(rel);
        let oid = if is_link {
            let target = fs::read_link(&path)?;
            let output = git.run(
                None,
                &["hash-object", "--no-filters", "--stdin"],
                Some(target.as_os_str().as_encoded_bytes()),
            )?;
            if !output.status.success() {
                return Err(git_failed("hash-object", &output));
            }
            Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        } else {
            hashes.get(rel.as_str()).cloned()
        };
        let unedited = match (staged.get(rel), oid) {
            (Some(blob), Some(oid)) => {
                *blob == oid || (!is_link && matches_lfs_pointer(git, workspace_dir, &path, blob)?)
            }
            _ => false,
        };
        if !unedited {
            edited.push(rel.clone());
        }
    }
    Ok(edited)
}

/// `--no-filters` blob ids for regular files, many to a process: a line-ending change is
/// still the user's bytes.
fn raw_hashes<'r>(git: &Git<'_>, rels: &[&'r str]) -> Result<BTreeMap<&'r str, String>, CoreError> {
    let mut hashes = BTreeMap::new();
    let mut rest = rels;
    while !rest.is_empty() {
        let mut bytes = 0;
        let count = rest
            .iter()
            .take_while(|rel| {
                bytes += rel.len() + 1;
                bytes <= MAX_HASH_ARG_BYTES
            })
            .count()
            .max(1);
        let (batch, tail) = rest.split_at(count);
        let mut args = vec!["hash-object", "--no-filters", "--"];
        args.extend_from_slice(batch);
        let output = git.run(None, &args, None)?;
        if !output.status.success() {
            return Err(git_failed("hash-object", &output));
        }
        let oids = String::from_utf8_lossy(&output.stdout);
        hashes.extend(
            batch
                .iter()
                .copied()
                .zip(oids.lines().map(|oid| oid.trim().to_owned())),
        );
        rest = tail;
    }
    Ok(hashes)
}

/// Whether `blob` is a git-lfs pointer to exactly the bytes at `path` and the repository's
/// LFS store still holds them.
fn matches_lfs_pointer(
    git: &Git<'_>,
    workspace_dir: &Path,
    path: &Path,
    blob: &str,
) -> Result<bool, CoreError> {
    let size = git.line(&["cat-file", "-s", blob])?;
    if size
        .and_then(|size| size.parse::<u64>().ok())
        .is_none_or(|size| size >= MAX_LFS_POINTER_BYTES)
    {
        return Ok(false);
    }
    let content = git.run(None, &["cat-file", "blob", blob], None)?;
    let pointer = String::from_utf8_lossy(&content.stdout);
    if !content.status.success()
        || !pointer.starts_with("version https://git-lfs.github.com/spec/v1\n")
    {
        return Ok(false);
    }
    let Some(oid) = pointer
        .lines()
        .find_map(|line| line.strip_prefix("oid sha256:"))
        .filter(|oid| oid.len() == 64 && oid.bytes().all(|b| b.is_ascii_hexdigit()))
    else {
        return Ok(false);
    };
    let Some(objects) = git.line(&["rev-parse", "--git-path", "objects"])? else {
        return Ok(false);
    };
    let stored = workspace_dir
        .join(objects)
        .with_file_name("lfs")
        .join("objects")
        .join(&oid[..2])
        .join(&oid[2..4])
        .join(oid);
    Ok(stored.is_file() && sha256_file(path)? == oid)
}

fn read_and_check_out(
    git: &Git<'_>,
    tmp_index: &Path,
    tree_oid: &str,
    skip_prefix: Option<&str>,
) -> Result<(), CoreError> {
    let read = git.run(Some(tmp_index), &["read-tree", tree_oid], None)?;
    if !read.status.success() {
        return Err(git_failed("read-tree", &read));
    }
    if let Some(prefix) = skip_prefix {
        drop_entries_under(git, tmp_index, prefix)?;
    }
    let checkout = git.run(Some(tmp_index), &["checkout-index", "-a", "-f"], None)?;
    if !checkout.status.success() {
        return Err(git_failed("checkout-index", &checkout));
    }
    Ok(())
}

/// Removes the entries under `prefix`, relative to the workspace, from the index.
fn drop_entries_under(git: &Git<'_>, index_path: &Path, prefix: &str) -> Result<(), CoreError> {
    let listed = git.run(Some(index_path), &["ls-files", "-z"], None)?;
    if !listed.status.success() {
        return Err(git_failed("ls-files", &listed));
    }
    let mut dropped = Vec::new();
    for raw in listed
        .stdout
        .split(|&b| b == 0)
        .filter(|raw| raw.starts_with(prefix.as_bytes()))
    {
        dropped.extend_from_slice(raw);
        dropped.push(0);
    }
    if dropped.is_empty() {
        return Ok(());
    }
    let output = git.run(
        Some(index_path),
        &["update-index", "--force-remove", "-z", "--stdin"],
        Some(&dropped),
    )?;
    if !output.status.success() {
        return Err(git_failed("update-index", &output));
    }
    Ok(())
}

fn list_paths(git: &Git<'_>, args: &[&str]) -> Result<Vec<String>, CoreError> {
    let output = git.run(None, args, None)?;
    if !output.status.success() {
        return Err(git_failed("ls-files", &output));
    }
    Ok(split_nul(&output.stdout))
}

fn settle_cutoff(now: SystemTime) -> Duration {
    now.checked_sub(SETTLE_MARGIN)
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default()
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
        created: 0,
        attributes: 0,
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        stamp.ctime_secs = meta.ctime();
        stamp.ctime_nanos = meta.ctime_nsec();
        stamp.inode = meta.ino();
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        stamp.created = meta.creation_time();
        stamp.attributes = meta.file_attributes();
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

/// Runs git for checkpoints in one workspace, with [`GIT_SETTINGS`], hooks turned off and,
/// for captures, a deadline every call shares. A call still running when it passes is killed
/// together with any program it started.
#[derive(Clone)]
struct Git<'a> {
    workspace_dir: &'a Path,
    deadline: Option<Instant>,
    /// A directory that does not exist, so git finds no hooks to run.
    hooks_dir: PathBuf,
    env: &'a [(OsString, OsString)],
    /// The private git directory to run against instead of the repository's own.
    bound: Option<&'a BoundRepo>,
    #[cfg(test)]
    hook: Option<&'a TestHook>,
}

impl<'a> Git<'a> {
    fn bound_to<'b>(&'b self, bound: &'b BoundRepo) -> Git<'b>
    where
        'a: 'b,
    {
        Git {
            bound: Some(bound),
            ..self.clone()
        }
    }

    #[cfg(test)]
    fn reached(&self, point: TestPoint) {
        if let Some(hook) = self.hook {
            (hook.0)(point);
        }
    }

    fn past_deadline(&self) -> bool {
        self.deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
    }

    fn check_deadline(&self, step: &str) -> Result<(), CoreError> {
        if self.past_deadline() {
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
        cmd.arg("-C").arg(self.workspace_dir);
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(&self.hooks_dir);
        cmd.arg("-c").arg(hooks);
        for setting in GIT_SETTINGS {
            cmd.args(["-c", setting]);
        }
        cmd.args(args);
        cmd.envs(self.env.iter().map(|(key, value)| (key, value)));
        if let Some(index_path) = index_path {
            cmd.env("GIT_INDEX_FILE", index_path);
        }
        if let Some(bound) = self.bound {
            cmd.env("GIT_DIR", &bound.dir)
                .env("GIT_WORK_TREE", &bound.work_tree)
                .env("GIT_OBJECT_DIRECTORY", &bound.objects_dir)
                .env("GIT_CONFIG_GLOBAL", bound.dir.join(USER_CONFIG))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env_remove("GIT_COMMON_DIR");
        }
        cmd.stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        // Its own process group, so a timeout can stop the filters git starts too.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn()?;

        // Pipes are drained and fed on their own threads so a full pipe can never stop the
        // deadline from being enforced.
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
            if self.past_deadline() {
                kill_process_tree(&mut child);
                return Err(capture_timed_out(&step));
            }
            thread::sleep(POLL_INTERVAL);
        };
        // Git has exited, but a program it started may still hold its pipes open. Wait for
        // them only until the deadline; a timed-out reader is left to finish on its own.
        while !(feeder.as_ref().is_none_or(thread::JoinHandle::is_finished)
            && stdout.as_ref().is_none_or(thread::JoinHandle::is_finished)
            && stderr.as_ref().is_none_or(thread::JoinHandle::is_finished))
        {
            if self.past_deadline() {
                return Err(capture_timed_out(&format!("{step} output")));
            }
            thread::sleep(POLL_INTERVAL);
        }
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

    /// Stdout of a git command that prints one value, without the newline that ends it, or
    /// `None` when it fails. Only that one newline is removed: a path can hold others. Running
    /// out of time is still an error.
    fn line(&self, args: &[&str]) -> Result<Option<String>, CoreError> {
        let output = match self.run(None, args, None) {
            Ok(output) => output,
            Err(err) if self.past_deadline() => return Err(err),
            Err(_) => return Ok(None),
        };
        if !output.status.success() {
            return Ok(None);
        }
        let mut value = output.stdout;
        if value.last() == Some(&b'\n') {
            value.pop();
            if value.last() == Some(&b'\r') {
                value.pop();
            }
        }
        Ok(Some(String::from_utf8_lossy(&value).into_owned()))
    }
}

/// Stops git and every program it started, then reaps git.
fn kill_process_tree(child: &mut Child) {
    let pid = child.id().to_string();
    #[cfg(unix)]
    {
        // Git leads its own process group, and it has not been reaped yet, so the group id
        // still names only git and its helpers.
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = pid;
    let _ = child.kill();
    let _ = child.wait();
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
            // A symlink is neither followed nor backed up: a restore writes only inside the
            // workspace, so it could not put back what lies behind one.
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            let meta = entry.metadata()?;
            if file_type.is_dir() {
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

/// SHA-256 of a symlink's own target bytes, exactly as the file system stores them.
fn link_digest(path: &Path) -> Result<String, CoreError> {
    let target = fs::read_link(path)?;
    Ok(sha256_hex(target.as_os_str().as_encoded_bytes()))
}

/// SHA-256 of the regular file a symlink points to, as older builds hash a symlink, or ""
/// when it points to anything else. The digest is reused while the file's stamp is unchanged,
/// and returned with that stamp when it has settled, so a large file is not read every time.
fn referent_digest(
    path: &Path,
    previous: Option<&CachedReferent>,
    settled_before: Duration,
) -> (String, Option<CachedReferent>) {
    let Ok(meta) = fs::metadata(path) else {
        return (String::new(), None);
    };
    if !meta.is_file() {
        return (String::new(), None);
    }
    let stamp = file_stamp(&meta);
    if let (Some(stamp), Some(previous)) = (stamp, previous)
        && previous.stamp == stamp
    {
        return (previous.sha256.clone(), Some(previous.clone()));
    }
    let Ok(sha256) = sha256_file(path) else {
        return (String::new(), None);
    };
    let cached = stamp
        .filter(|stamp| stamp_is_settled(*stamp, settled_before))
        .map(|stamp| CachedReferent {
            stamp,
            sha256: sha256.clone(),
        });
    (sha256, cached)
}

/// SHA-256 of a file's bytes, read in pieces so a large file does not fill memory.
fn sha256_file(path: &Path) -> Result<String, CoreError> {
    struct HashWriter(Sha256);
    impl std::io::Write for HashWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = HashWriter(Sha256::new());
    std::io::copy(&mut fs::File::open(path)?, &mut writer)?;
    Ok(sha256_digest_hex(writer.0))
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
            .env("GIT_ATTR_NOSYSTEM", "0")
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
        let index_path = checkpoints.index_cache_path(&ws).expect("index path");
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
    /// Waits until files written so far count as settled, so a capture caches their hashes
    /// and the next one reuses their index entries.
    fn let_files_settle() {
        thread::sleep(SETTLE_MARGIN + Duration::from_millis(200));
    }

    fn backdate(path: &Path) {
        let past = std::time::SystemTime::now() - std::time::Duration::from_hours(1);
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

    #[test]
    fn git_rewind_with_pruned_snapshot_leaves_workspace_untouched() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write v1");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints
            .record(&tid, 0, &ws)
            .expect("record git checkpoint");
        assert_eq!(info.storage_kind, CheckpointStorageKind::GitTree);

        fs::write(ws.join("later.rs"), "added after checkpoint\n").expect("write later");
        git(&ws, &["add", "later.rs"]);

        // A blob, not the tree: listing the tree still works, so only verification sees it.
        let oid = git(&ws, &["hash-object", "app.rs"]);
        let object = ws.join(".git/objects").join(&oid[..2]).join(&oid[2..]);
        fs::remove_file(&object).expect("remove snapshot blob");

        let err = checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect_err("rewind must fail when the snapshot is gone");
        assert!(err.to_string().contains("is no longer available"), "{err}");
        assert!(ws.join("later.rs").is_file());
        assert!(ws.join("app.rs").is_file());
    }

    #[test]
    fn file_backup_rewind_refuses_an_outside_path_before_removing_anything() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        fs::create_dir_all(&ws).expect("create ws");
        fs::write(ws.join("main.txt"), "v1").expect("write v1");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let path = checkpoints.manifest_path(&tid, 0);
        let raw = fs::read_to_string(&path).expect("manifest");
        let mut manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        manifest
            .files
            .insert("../escape.txt".to_owned(), sha256_hex(b"v1"));
        fs::write(&path, serde_json::to_string(&manifest).expect("serialize")).expect("rewrite");
        fs::write(ws.join("extra.txt"), "added later").expect("write extra");

        let err = checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect_err("must refuse a path outside the workspace");
        assert!(matches!(err, CoreError::InvalidConfig(_)));
        assert!(ws.join("extra.txt").is_file());
        assert!(!dir.path().join("escape.txt").exists());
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
        let cache = checkpoints.index_cache_path(&ws).expect("index path");
        fs::write(index_lock_path(&cache), b"").expect("write stale lock");
        fs::write(ws.join("app.rs"), "v2\n").expect("modify");
        let info = checkpoints
            .record(&tid, 1, &ws)
            .expect("capture despite stale lock");
        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    /// The manifest layout older builds deserialize. Like theirs, it ignores fields it does
    /// not know.
    #[derive(Deserialize)]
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
    fn git_rewind_accepts_a_staged_lfs_file_the_store_holds() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let content = b"layered image bytes";
        let oid = sha256_hex(content);
        fs::write(ws.join("big.psd"), content).expect("write big");
        let pointer = dir.path().join("pointer");
        fs::write(
            &pointer,
            format!(
                "version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {}\n",
                content.len()
            ),
        )
        .expect("write pointer");
        let blob = git(
            &ws,
            &[
                "hash-object",
                "-w",
                "--no-filters",
                pointer.to_str().expect("utf-8 path"),
            ],
        );
        let entry = format!("100644,{blob},big.psd");
        git(&ws, &["update-index", "--add", "--cacheinfo", &entry]);
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");

        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("without the stored object the bytes are unrecoverable");

        let stored = ws.join(".git/lfs/objects").join(&oid[..2]).join(&oid[2..4]);
        fs::create_dir_all(&stored).expect("create lfs store");
        fs::write(stored.join(&oid), content).expect("write lfs object");
        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("a clean lfs file needs no force");
        assert!(!ws.join("big.psd").exists());
    }

    #[test]
    fn git_rewind_checks_staged_files_across_hash_batches() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let names: Vec<String> = (0..300)
            .map(|n| format!("added-file-with-a-long-name-{n:04}.txt"))
            .collect();
        for name in &names {
            fs::write(ws.join(name), name).expect("write");
        }
        git(&ws, &["add", "-A", "--", "added-file-with-a-long-name-*"]);
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");

        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("staged files need no force");
        assert!(names.iter().all(|name| !ws.join(name).exists()));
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
            .index_cache_path(&ws)
            .expect("index path")
            .with_extension("hashes");
        let stamp = file_stamp(&fs::metadata(ws.join("same.rs")).expect("stat")).expect("stamp");
        let mut cache = BTreeMap::new();
        cache.insert(
            "same.rs".to_owned(),
            CachedHash {
                stamp,
                oid: git(&ws, &["hash-object", "same.rs"]),
                link: false,
                sha256: "cached".to_owned(),
                referent: None,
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

    // These names are not valid on Windows.
    #[cfg(unix)]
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

    /// A repository whose `*.slow` files pass through the clean filter `clean`. The filter
    /// lives in a global config file, since checkpoints never run a repository's own filters;
    /// returns the environment that points git at that file.
    #[cfg(unix)]
    fn slow_repo(ws: &Path, clean: &str) -> Vec<(OsString, OsString)> {
        init_repo(ws);
        fs::write(ws.join(".gitattributes"), "*.slow filter=slow\n").expect("attributes");
        fs::write(ws.join("data.slow"), "payload\n").expect("write slow file");
        let config = ws
            .parent()
            .expect("parent")
            .join(format!("global-{}.gitconfig", Uuid::new_v4()));
        let out = git_command()
            .args(["config", "--file"])
            .arg(&config)
            .args(["filter.slow.clean", clean])
            .output()
            .expect("git config");
        assert!(out.status.success());
        vec![(OsString::from("GIT_CONFIG_GLOBAL"), config.into_os_string())]
    }

    #[cfg(unix)]
    #[test]
    fn git_capture_in_one_workspace_does_not_wait_for_another() {
        let dir = tempdir().expect("tempdir");
        let slow_ws = dir.path().join("slow");
        let env = slow_repo(&slow_ws, "sleep 3; cat");
        let fast_ws = dir.path().join("fast");
        init_repo(&fast_ws);
        fs::write(fast_ws.join("app.rs"), "v1\n").expect("write app");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir()).with_git_env(env);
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
        let env = slow_repo(&ws, "sleep 30; cat");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_secs(1))
            .with_git_env(env);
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

        // Without the global filter the capture is quick again.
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
        let env = slow_repo(&slow_ws, "sleep 30; cat");
        let other_ws = dir.path().join("other");
        init_repo(&other_ws);
        fs::write(other_ws.join("app.rs"), "v1\n").expect("write app");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_secs(1))
            .with_git_env(env);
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

    #[cfg(unix)]
    fn read_manifest(
        checkpoints: &CheckpointStore,
        tid: &ThreadId,
        frame: u64,
    ) -> CheckpointManifest {
        let raw = fs::read_to_string(checkpoints.manifest_path(tid, frame)).expect("manifest");
        serde_json::from_str(&raw).expect("parse manifest")
    }

    fn expect_conflict(err: CoreError, expected: &[&str]) {
        match err {
            CoreError::DirtyWorkspaceConflict {
                conflicting_files, ..
            } => assert_eq!(conflicting_files, expected),
            other => panic!("expected a dirty-workspace conflict, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn git_rewind_flags_a_file_replaced_by_a_symlink_with_the_same_text() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        // The file's bytes match both the text of the link that replaces it and the bytes of
        // the file that link points to.
        fs::write(ws.join("other.txt"), "other.txt").expect("write other");
        fs::write(ws.join("pointer"), "other.txt").expect("write pointer");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        fs::remove_file(ws.join("pointer")).expect("remove file");
        std::os::unix::fs::symlink("other.txt", ws.join("pointer")).expect("symlink");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("a file turned into a symlink must conflict");
        expect_conflict(err, &["pointer"]);
    }

    #[test]
    fn git_rewind_keeps_tracked_files_the_repository_ignores() {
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
        checkpoints.record(&tid, 0, &ws).expect("capture");

        // The snapshot leaves the file out, so a rewind has nothing to restore it from.
        fs::write(ws.join("local.env"), "SECRET=2\n").expect("edit local config");
        for force in [false, true] {
            sessions
                .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
                .expect("append");
            checkpoints
                .rewind(&sessions, &tid, 0, force)
                .expect("an ignored file is no conflict");
            assert_eq!(
                fs::read_to_string(ws.join("local.env")).expect("local config kept"),
                "SECRET=2\n"
            );
        }
    }

    /// Rewrites a checkpoint the way older builds wrote it: no version or links, and every
    /// symlink hashed by the file it points to.
    #[cfg(unix)]
    fn downgrade_manifest(
        checkpoints: &CheckpointStore,
        tid: &ThreadId,
        frame: u64,
        link: &str,
        referent: &[u8],
    ) {
        let path = checkpoints.manifest_path(tid, frame);
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("manifest")).expect("json");
        let object = value.as_object_mut().expect("object");
        object.remove("version");
        object.remove("links");
        object["files"][link] = serde_json::Value::String(sha256_hex(referent));
        fs::write(&path, serde_json::to_string(&value).expect("encode")).expect("write");
    }

    #[cfg(unix)]
    #[test]
    fn git_rewind_accepts_symlinks_in_checkpoints_from_older_builds() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("target.txt"), "real\n").expect("write target");
        std::os::unix::fs::symlink("target.txt", ws.join("link.txt")).expect("symlink");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");
        downgrade_manifest(&checkpoints, &tid, 0, "link.txt", b"real\n");

        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("an unchanged symlink in an older checkpoint must not conflict");
    }

    #[cfg(unix)]
    #[test]
    fn git_manifest_hashes_symlinks_the_way_older_builds_check_them() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("target.txt"), "real\n").expect("write target");
        std::os::unix::fs::symlink("target.txt", ws.join("link.txt")).expect("symlink");
        std::os::unix::fs::symlink("missing.txt", ws.join("dangling.txt")).expect("symlink");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 0)).expect("manifest");
        let older: OlderBuildManifest =
            serde_json::from_str(&raw).expect("older builds must parse the manifest");
        // Older builds check a symlink by hashing the file it points to.
        assert_eq!(older.files.get("link.txt"), Some(&sha256_hex(b"real\n")));
        assert_eq!(older.files.get("dangling.txt"), Some(&String::new()));
        let manifest = read_manifest(&checkpoints, &tid, 0);
        assert_eq!(
            manifest.links.get("link.txt"),
            Some(&sha256_hex(b"target.txt"))
        );
    }

    #[test]
    fn git_checkpoint_rehashes_a_file_whose_blob_changed() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("same.rs"), "same\n").expect("write same");
        backdate(&ws.join("same.rs"));

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        // Matching stat data, as a file system without change times can show after an edit,
        // but git recorded other content: the cached hash must not be used.
        let cache_path = checkpoints
            .index_cache_path(&ws)
            .expect("index path")
            .with_extension("hashes");
        let stamp = file_stamp(&fs::metadata(ws.join("same.rs")).expect("stat")).expect("stamp");
        let mut cache = BTreeMap::new();
        cache.insert(
            "same.rs".to_owned(),
            CachedHash {
                stamp,
                oid: "0".repeat(40),
                link: false,
                sha256: "cached".to_owned(),
                referent: None,
            },
        );
        fs::write(&cache_path, serde_json::to_vec(&cache).expect("encode")).expect("write");

        checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(
            manifest_files(&checkpoints, &tid, 1).get("same.rs"),
            Some(&sha256_hex(b"same\n"))
        );
    }

    #[test]
    fn git_checkpoint_recovers_from_a_damaged_index_cache() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        backdate(&ws.join("app.rs"));

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        // Damage the cached index's header, as a bad sector or a stray write would. Git
        // refuses to read an index whose signature is wrong.
        let cache = checkpoints.index_cache_path(&ws).expect("index path");
        let mut bytes = fs::read(&cache).expect("read cache");
        let header = bytes
            .windows(4)
            .position(|window| window == b"DIRC")
            .expect("index header");
        bytes[header..header + 4].copy_from_slice(b"XXXX");
        fs::write(&cache, &bytes).expect("damage cache");
        fs::write(ws.join("app.rs"), "v2\n").expect("modify");
        let info = checkpoints
            .record(&tid, 1, &ws)
            .expect("capture despite a damaged cache");
        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    #[test]
    fn git_checkpoint_recovers_when_cached_objects_were_pruned() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "kept\n").expect("write app");
        backdate(&ws.join("app.rs"));
        let_files_settle();

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let first = checkpoints.record(&tid, 0, &ws).expect("first capture");

        // No ref names the snapshot, so `git gc` may prune its tree and blobs. The cached
        // index still names the blob for the unchanged file and the tree it last wrote.
        let blob = git(&ws, &["hash-object", "app.rs"]);
        for oid in [blob.as_str(), first.snapshot_ref.as_str()] {
            fs::remove_file(ws.join(".git/objects").join(&oid[..2]).join(&oid[2..]))
                .expect("prune object");
        }
        let info = checkpoints
            .record(&tid, 1, &ws)
            .expect("capture after objects were pruned");
        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    #[test]
    fn git_checkpoint_ignores_the_repository_ignorestat_setting() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        git(&ws, &["config", "core.ignoreStat", "true"]);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        backdate(&ws.join("app.rs"));
        let_files_settle();

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        fs::write(ws.join("app.rs"), "version two\n").expect("modify");
        backdate(&ws.join("app.rs"));
        let info = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(info.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    #[test]
    fn git_checkpoint_rebuilds_cache_when_an_ignored_attributes_file_appears() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join(".gitignore"), ".gitattributes\n").expect("write gitignore");
        fs::write(ws.join("notes.txt"), "one\r\ntwo\r\n").expect("write crlf");
        backdate(&ws.join("notes.txt"));
        backdate(&ws.join(".gitignore"));
        let_files_settle();

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let first = checkpoints.record(&tid, 0, &ws).expect("first capture");

        // Git applies a working-tree attributes file whether or not it is ignored.
        fs::write(ws.join(".gitattributes"), "*.txt text\n").expect("write attributes");
        let second = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(second.snapshot_ref, fresh_index_tree(&ws, dir.path()));
        assert_ne!(first.snapshot_ref, second.snapshot_ref);
    }

    #[test]
    fn git_checkpoint_keeps_index_and_fingerprint_in_one_file() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        backdate(&ws.join("app.rs"));

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let cache = checkpoints.index_cache_path(&ws).expect("index path");
        let (fingerprint, index) = read_index_cache(&cache).expect("one readable cache file");
        assert_eq!(fingerprint.len(), 64);
        assert!(index.starts_with(b"DIRC"));
        let mut names: Vec<String> = fs::read_dir(cache.parent().expect("indexes dir"))
            .expect("list")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let stem = cache.file_stem().expect("stem").to_string_lossy();
        assert_eq!(
            names,
            vec![format!("{stem}.cache"), format!("{stem}.hashes")]
        );
    }

    #[test]
    fn rules_fingerprint_follows_conversion_config() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        let checkpoints = CheckpointStore::from_sessions_dir(&dir.path().join("sessions"));
        let index = dir.path().join("probe.index");
        let git_runner = checkpoints.git(&ws, None);
        let location = locate_worktree(&git_runner)
            .expect("locate")
            .expect("work tree");
        stage_all(&git_runner, &index).expect("stage");
        let fingerprint = || {
            rules_fingerprint(&git_runner, &location, &index, None)
                .expect("fingerprint")
                .expect("present")
        };

        let base = fingerprint();
        assert_eq!(fingerprint(), base);
        git(&ws, &["config", "core.eol", "crlf"]);
        let with_eol = fingerprint();
        assert_ne!(with_eol, base);
        git(&ws, &["config", "filter.probe.smudge", "cat"]);
        let with_filter = fingerprint();
        assert_ne!(with_filter, with_eol);
        git(&ws, &["config", "core.filemode", "true"]);
        let executable_bits = fingerprint();
        git(&ws, &["config", "core.filemode", "false"]);
        assert_ne!(fingerprint(), executable_bits);
    }

    #[test]
    fn attribute_files_are_unknown_when_git_has_no_system_file() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let checkpoints = CheckpointStore::from_sessions_dir(&dir.path().join("sessions"))
            .with_git_env(vec![("GIT_ATTR_NOSYSTEM".into(), "1".into())]);
        let git_runner = checkpoints.git(&ws, None);
        let location = locate_worktree(&git_runner)
            .expect("locate")
            .expect("work tree");
        assert_eq!(
            user_attribute_files(&git_runner, &location).expect("lookup"),
            None
        );
    }

    #[test]
    fn an_early_capture_error_read_after_the_deadline_is_not_a_timeout() {
        let finished = Instant::now();
        let deadline = finished + Duration::from_millis(1);
        thread::sleep(Duration::from_millis(5));
        let failed = || Err::<(), _>(CoreError::InvalidConfig("early".to_owned()));

        let (result, ran_late) = settle_capture(Ok((failed(), finished)), deadline);
        assert!(result.is_err());
        assert!(!ran_late);

        let (_, ran_late) = settle_capture(Ok((failed(), deadline)), deadline);
        assert!(ran_late);
    }

    #[test]
    fn git_capture_records_an_omission_made_under_rules_that_change_mid_run() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let exclude = ws.join(".git/info/exclude");
        fs::create_dir_all(exclude.parent().expect("info dir")).expect("info dir");
        fs::write(&exclude, "local.env\n").expect("exclude");
        fs::write(ws.join("local.env"), "SECRET=1\n").expect("write env");
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        git(&ws, &["add", "-f", "local.env"]);

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let hook_exclude = exclude.clone();
        let checkpoints =
            CheckpointStore::from_sessions_dir(sessions.root_dir()).with_hook(move |point| {
                if point == TestPoint::RepositoryBound {
                    fs::write(&hook_exclude, "").expect("clear exclude");
                }
            });
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let raw = fs::read_to_string(checkpoints.manifest_path(&tid, 0)).expect("manifest");
        let manifest: CheckpointManifest = serde_json::from_str(&raw).expect("parse manifest");
        assert!(!manifest.files.contains_key("local.env"));
        assert!(manifest.omitted.contains("local.env"), "{manifest:?}");
    }

    #[test]
    fn git_rewind_keeps_an_unstaged_edit_to_a_file_tracked_after_the_capture() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        git(&ws, &["add", "app.rs"]);
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        fs::write(ws.join("new.rs"), "staged\n").expect("write new");
        fs::write(ws.join("same.rs"), "staged\n").expect("write same");
        git(&ws, &["add", "new.rs", "same.rs"]);
        fs::write(ws.join("new.rs"), "edited\n").expect("edit new");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");

        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("an unstaged edit would be lost");
        expect_conflict(err, &["new.rs"]);
        assert!(ws.join("same.rs").exists());

        // What the index still holds can go without force.
        git(&ws, &["add", "new.rs"]);
        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("nothing left to lose");
        assert!(!ws.join("new.rs").exists());
        assert!(!ws.join("same.rs").exists());
    }

    #[test]
    fn git_checkpoint_honors_config_included_for_the_repository_directory() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        fs::write(ws.join("local.env"), "SECRET=1\n").expect("write env");
        let global = dir.path().join("global.gitconfig");
        let scoped = dir.path().join("scoped.gitconfig");
        let ignore = dir.path().join("scoped.ignore");
        fs::write(&ignore, "local.env\n").expect("write ignore");
        git(
            &ws,
            &[
                "config",
                "--file",
                &scoped.to_string_lossy(),
                "core.excludesFile",
                &ignore.to_string_lossy(),
            ],
        );
        git(
            &ws,
            &[
                "config",
                "--file",
                &global.to_string_lossy(),
                "includeIf.gitdir:repo/.git.path",
                &scoped.to_string_lossy(),
            ],
        );

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_git_env(vec![("GIT_CONFIG_GLOBAL".into(), global.into_os_string())]);
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let files = manifest_files(&checkpoints, &tid, 0);
        assert_eq!(files.keys().collect::<Vec<_>>(), ["app.rs"]);
    }

    #[cfg(unix)]
    #[test]
    fn git_capture_keeps_lfs_storage_in_the_repository() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        let seen = dir.path().join("lfs-storage");
        let env = slow_repo(
            &ws,
            &format!("git config lfs.storage > '{}'; cat", seen.display()),
        );
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir()).with_git_env(env);
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let storage = fs::read_to_string(&seen).expect("the filter ran");
        assert!(storage.trim().ends_with("repo/.git/lfs"), "{storage:?}");
    }

    #[cfg(unix)]
    #[test]
    fn file_backup_rewind_keeps_file_permissions() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        fs::create_dir_all(&ws).expect("create ws");
        let files = [("secret.txt", 0o600), ("run.sh", 0o750)];
        for (name, mode) in files {
            fs::write(ws.join(name), "v1").expect("write");
            fs::set_permissions(ws.join(name), fs::Permissions::from_mode(mode)).expect("chmod");
        }
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        for force in [false, true] {
            if force {
                for (name, _) in files {
                    fs::write(ws.join(name), "v2").expect("edit");
                }
            }
            sessions
                .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
                .expect("append");
            checkpoints
                .rewind(&sessions, &tid, 0, force)
                .expect("rewind");
            for (name, mode) in files {
                let meta = fs::metadata(ws.join(name)).expect("stat");
                assert_eq!(meta.permissions().mode() & 0o777, mode, "{name}");
                assert_eq!(fs::read_to_string(ws.join(name)).expect("read"), "v1");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn git_checkpoint_does_not_run_filters_the_repository_configures() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let marker = dir.path().join("filter-ran");
        git(
            &ws,
            &[
                "config",
                "filter.probe.clean",
                &format!("touch '{}'; cat", marker.display()),
            ],
        );
        fs::write(ws.join(".gitattributes"), "*.txt filter=probe\n").expect("attributes");
        fs::write(ws.join("notes.txt"), "hi\n").expect("write notes");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let err = checkpoints
            .record(&tid, 0, &ws)
            .expect_err("a repository's own filter is not run");
        assert!(err.to_string().contains("in its own config"), "{err}");
        assert!(!marker.exists(), "the repository's filter ran");
    }

    #[cfg(unix)]
    #[test]
    fn git_checkpoint_does_not_run_repository_hooks() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let marker = dir.path().join("hook-ran");
        // The repository's config names its hooks directory, so the copy a checkpoint binds
        // to still points at it.
        let hooks_dir = dir.path().join("hooks");
        git(
            &ws,
            &["config", "core.hooksPath", &hooks_dir.to_string_lossy()],
        );
        let hook = hooks_dir.join("post-index-change");
        fs::create_dir_all(&hooks_dir).expect("hooks dir");
        fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).expect("hook");
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("chmod");
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");
        assert!(!marker.exists(), "a repository hook ran during capture");
    }

    #[test]
    fn git_checkpoint_of_a_subdirectory_covers_only_that_directory() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join("repo");
        init_repo(&root);
        let ws = root.join("sub");
        fs::create_dir_all(&ws).expect("create sub");
        fs::write(root.join("outside.txt"), "o1\n").expect("write outside");
        fs::write(ws.join("inside.txt"), "i1\n").expect("write inside");
        git(&root, &["add", "outside.txt", "sub/inside.txt"]);

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints.record(&tid, 0, &ws).expect("capture");
        assert_eq!(info.file_count, 1);
        assert_eq!(
            manifest_files(&checkpoints, &tid, 0),
            BTreeMap::from([("inside.txt".to_owned(), sha256_hex(b"i1\n"))])
        );

        // Work outside the thread's directory is not part of its checkpoint.
        fs::write(root.join("outside.txt"), "o2\n").expect("edit outside");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("edits outside the workspace do not conflict");
        assert_eq!(
            fs::read_to_string(root.join("outside.txt")).expect("read outside"),
            "o2\n"
        );

        fs::write(ws.join("inside.txt"), "i2\n").expect("edit inside");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("again")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("an edit inside the workspace conflicts");
        expect_conflict(err, &["inside.txt"]);
        checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect("force rewind");
        assert_eq!(
            fs::read_to_string(ws.join("inside.txt")).expect("read"),
            "i1\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("outside.txt")).expect("read outside"),
            "o2\n"
        );
    }

    #[test]
    fn capture_gives_up_on_a_stalled_workspace_at_the_deadline() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_secs(1))
            .with_stall(Duration::from_secs(30));
        let tid = seed_thread(&sessions, &ws);
        let started = Instant::now();
        let err = checkpoints
            .record(&tid, 0, &ws)
            .expect_err("a stalled capture must not hold the turn");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert!(err.to_string().contains("capture deadline"), "{err}");
        assert!(checkpoints.get(&tid, 0).expect("get").is_none());
    }

    /// Whether a process still runs. A zombie has stopped and only waits to be reaped.
    #[cfg(target_os = "linux")]
    fn process_alive(pid: &str) -> bool {
        fs::read_to_string(format!("/proc/{pid}/status")).is_ok_and(|status| {
            status
                .lines()
                .find(|line| line.starts_with("State:"))
                .is_some_and(|line| !line.contains('Z'))
        })
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn git_capture_timeout_stops_the_filters_git_started() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        let pid_file = dir.path().join("filter.pid");
        let env = slow_repo(
            &ws,
            &format!("echo $$ > '{}'; sleep 30; cat", pid_file.display()),
        );

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_secs(1))
            .with_git_env(env);
        let tid = seed_thread(&sessions, &ws);
        checkpoints
            .record(&tid, 0, &ws)
            .expect_err("the filter outlasts the deadline");
        let pid = fs::read_to_string(&pid_file).expect("filter pid");
        let pid = pid.trim();
        let stopped_by = Instant::now() + Duration::from_secs(2);
        while process_alive(pid) && Instant::now() < stopped_by {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !process_alive(pid),
            "filter {pid} still runs after the timeout"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn git_run_does_not_wait_past_the_deadline_for_pipes_a_detached_helper_holds() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        let env = slow_repo(&ws, "(setsid sleep 10 >/dev/null &); cat");
        let index = dir.path().join("probe.index");
        let checkpoints =
            CheckpointStore::from_sessions_dir(&dir.path().join("sessions")).with_git_env(env);
        let started = Instant::now();
        let git_runner = checkpoints.git(&ws, Some(started + Duration::from_secs(1)));
        let err = stage_all(&git_runner, &index).expect_err("output that never ends");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(err.to_string().contains("capture deadline"), "{err}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn git_capture_does_not_wait_for_pipes_a_detached_helper_holds() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        // The helper leaves git's process group and keeps git's stderr open after git exits.
        let env = slow_repo(&ws, "(setsid sleep 10 >/dev/null &); cat");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_secs(1))
            .with_git_env(env);
        let tid = seed_thread(&sessions, &ws);
        let started = Instant::now();
        let err = checkpoints
            .record(&tid, 0, &ws)
            .expect_err("output that never ends must not hold the capture");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert!(err.to_string().contains("capture deadline"), "{err}");
    }

    fn commit_all(ws: &Path) {
        git(ws, &["add", "-A"]);
        git(
            ws,
            &[
                "-c",
                "user.name=checkpoint",
                "-c",
                "user.email=checkpoint@example.com",
                "commit",
                "-qm",
                "init",
            ],
        );
    }

    #[cfg(unix)]
    #[test]
    fn git_capture_does_not_run_a_filter_added_after_the_check() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("notes.txt"), "hi\n").expect("write notes");
        let marker = dir.path().join("filter-ran");

        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let hook_ws = ws.clone();
        let hook_marker = marker.clone();
        let checkpoints =
            CheckpointStore::from_sessions_dir(sessions.root_dir()).with_hook(move |point| {
                if point == TestPoint::RepositoryBound {
                    git(
                        &hook_ws,
                        &[
                            "config",
                            "filter.probe.clean",
                            &format!("touch '{}'; cat", hook_marker.display()),
                        ],
                    );
                    fs::write(hook_ws.join(".gitattributes"), "*.txt filter=probe\n")
                        .expect("attributes");
                }
            });
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");
        assert!(!marker.exists(), "a filter added after the check ran");
    }

    #[cfg(unix)]
    #[test]
    fn git_rewind_does_not_run_a_smudge_filter_the_repository_configures() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("notes.txt"), "hi\n").expect("write notes");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let marker = dir.path().join("smudge-ran");
        git(
            &ws,
            &[
                "config",
                "filter.probe.smudge",
                &format!("touch '{}'; cat", marker.display()),
            ],
        );
        fs::write(ws.join(".git/info/attributes"), "*.txt filter=probe\n").expect("attributes");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("a repository's own smudge filter is not run");
        assert!(err.to_string().contains("rewind refused"), "{err}");
        assert!(!marker.exists(), "the repository's smudge filter ran");
    }

    #[cfg(unix)]
    #[test]
    fn file_backup_rewind_does_not_write_through_symlinks() {
        use std::os::unix::fs::symlink;

        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        fs::create_dir_all(ws.join("sub")).expect("create ws");
        fs::write(ws.join("sub/a.txt"), "a1").expect("write a");
        fs::write(ws.join("b.txt"), "b1").expect("write b");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        let info = checkpoints.record(&tid, 0, &ws).expect("capture");
        assert_eq!(info.storage_kind, CheckpointStorageKind::FileBackup);

        let outside = dir.path().join("outside");
        fs::create_dir_all(&outside).expect("outside dir");
        fs::write(outside.join("a.txt"), "outside a").expect("outside a");
        fs::write(outside.join("b.txt"), "outside b").expect("outside b");
        fs::remove_dir_all(ws.join("sub")).expect("remove sub");
        symlink(&outside, ws.join("sub")).expect("link sub");
        fs::remove_file(ws.join("b.txt")).expect("remove b");
        symlink(outside.join("b.txt"), ws.join("b.txt")).expect("link b");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");

        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("links in place of captured paths are changes");
        assert!(matches!(err, CoreError::DirtyWorkspaceConflict { .. }));
        checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect("force rewind");
        assert_eq!(
            fs::read_to_string(outside.join("a.txt")).expect("a"),
            "outside a"
        );
        assert_eq!(
            fs::read_to_string(outside.join("b.txt")).expect("b"),
            "outside b"
        );
        assert!(
            !fs::symlink_metadata(ws.join("sub"))
                .expect("sub")
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(ws.join("sub/a.txt")).expect("a"), "a1");
        assert!(
            !fs::symlink_metadata(ws.join("b.txt"))
                .expect("b")
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(ws.join("b.txt")).expect("b"), "b1");
    }

    #[cfg(unix)]
    #[test]
    fn git_rewind_does_not_delete_through_a_symlinked_directory() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::create_dir_all(ws.join("sub")).expect("create sub");
        fs::write(ws.join("sub/gone.txt"), "tracked\n").expect("write gone");
        fs::write(ws.join("top.txt"), "top\n").expect("write top");
        git(&ws, &["add", "-A"]);
        fs::remove_dir_all(ws.join("sub")).expect("remove sub");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        let outside = dir.path().join("outside");
        fs::create_dir_all(&outside).expect("outside dir");
        fs::write(outside.join("gone.txt"), "not the workspace's\n").expect("outside file");
        std::os::unix::fs::symlink(&outside, ws.join("sub")).expect("link sub");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        checkpoints
            .rewind(&sessions, &tid, 0, true)
            .expect("force rewind");
        assert!(
            outside.join("gone.txt").exists(),
            "the rewind deleted a file outside the workspace"
        );
    }

    #[test]
    fn git_rewind_keeps_a_tracked_file_the_capture_left_out_as_ignored() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let exclude = ws.join(".git/info/exclude");
        fs::create_dir_all(exclude.parent().expect("info dir")).expect("info dir");
        fs::write(&exclude, "local.env\n").expect("exclude");
        fs::write(ws.join("local.env"), "SECRET=1\n").expect("write env");
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        git(&ws, &["add", "-f", "local.env"]);
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        // The rule goes away and the file is edited.
        fs::write(&exclude, "").expect("clear exclude");
        fs::write(ws.join("local.env"), "SECRET=2\n").expect("edit env");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        let _ = checkpoints.rewind(&sessions, &tid, 0, false);
        assert_eq!(
            fs::read_to_string(ws.join("local.env")).expect("local.env survives"),
            "SECRET=2\n"
        );
    }

    #[test]
    fn git_rewind_flags_a_file_in_place_of_a_nested_repository() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let nested = ws.join("vendor");
        init_repo(&nested);
        fs::write(nested.join("lib.rs"), "lib\n").expect("write lib");
        commit_all(&nested);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        fs::remove_dir_all(&nested).expect("remove nested repo");
        fs::write(&nested, "my notes\n").expect("file in its place");
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        let err = checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect_err("a file in place of the nested repository is a change");
        expect_conflict(err, &["vendor"]);
        assert_eq!(
            fs::read_to_string(&nested).expect("file kept"),
            "my notes\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn git_manifest_hashes_a_large_symlink_target_for_older_builds() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let len = usize::try_from(MAX_CHECKPOINT_FILE_BYTES).expect("size") + 1;
        let big = vec![b'x'; len];
        fs::write(ws.join("big.bin"), &big).expect("write big");
        std::os::unix::fs::symlink("big.bin", ws.join("link")).expect("symlink");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");
        let manifest = read_manifest(&checkpoints, &tid, 0);
        assert_eq!(manifest.files["link"], sha256_hex(&big));
    }

    #[cfg(unix)]
    #[test]
    fn git_checkpoint_sees_an_edit_the_repository_stat_settings_would_hide() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        git(&ws, &["config", "core.trustctime", "false"]);
        git(&ws, &["config", "core.checkStat", "minimal"]);
        let file = ws.join("notes.txt");
        fs::write(&file, "v1\n").expect("write v1");
        backdate(&file);
        let mtime = fs::metadata(&file)
            .expect("stat")
            .modified()
            .expect("mtime");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        // Same size and the same modification time: only the change time moves.
        fs::write(&file, "v2\n").expect("write v2");
        fs::File::options()
            .write(true)
            .open(&file)
            .expect("open")
            .set_modified(mtime)
            .expect("restore mtime");
        let second = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(second.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    #[test]
    fn git_checkpoint_reads_a_relative_attributes_file_from_the_repository_root() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        git(&ws, &["config", "core.attributesFile", "rules.attr"]);
        fs::write(ws.join("notes.txt"), "one\r\ntwo\r\n").expect("write crlf");
        backdate(&ws.join("notes.txt"));
        let_files_settle();
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        fs::write(ws.join("rules.attr"), "*.txt text\n").expect("write rules");
        let second = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert_eq!(second.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    #[test]
    fn rules_fingerprint_covers_the_system_attributes_file() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        let checkpoints = CheckpointStore::from_sessions_dir(&dir.path().join("sessions"));
        let git_runner = checkpoints.git(&ws, None);
        let location = locate_worktree(&git_runner)
            .expect("locate")
            .expect("work tree");
        let system = git(&ws, &["var", "GIT_ATTR_SYSTEM"]);
        let files = user_attribute_files(&git_runner, &location)
            .expect("lookup")
            .expect("git reports its attribute files");
        assert!(
            files.contains(&PathBuf::from(&system)),
            "{files:?} leaves out {system}"
        );
    }

    #[test]
    fn git_checkpoint_rebuilds_when_attributes_change_after_the_cache_is_checked() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("notes.txt"), "one\r\ntwo\r\n").expect("write crlf");
        backdate(&ws.join("notes.txt"));
        let_files_settle();
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let armed = Arc::new(AtomicBool::new(false));
        let hook_armed = Arc::clone(&armed);
        let hook_ws = ws.clone();
        let checkpoints =
            CheckpointStore::from_sessions_dir(sessions.root_dir()).with_hook(move |point| {
                if point == TestPoint::CacheLoaded && hook_armed.swap(false, Ordering::SeqCst) {
                    fs::write(hook_ws.join(".gitattributes"), "*.txt text\n")
                        .expect("write attributes");
                }
            });
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("first capture");

        armed.store(true, Ordering::SeqCst);
        let second = checkpoints.record(&tid, 1, &ws).expect("second capture");
        assert!(!armed.load(Ordering::SeqCst), "the hook did not run");
        assert_eq!(second.snapshot_ref, fresh_index_tree(&ws, dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn git_checkpoint_keeps_newlines_in_the_workspace_path() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join("repo");
        init_repo(&root);
        let ws = root.join("line\nbreak");
        fs::create_dir_all(&ws).expect("create ws");
        fs::write(ws.join("a.txt"), "a\n").expect("write a");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");
        let manifest = read_manifest(&checkpoints, &tid, 0);
        assert_eq!(manifest.files.keys().collect::<Vec<_>>(), ["a.txt"]);
        sessions
            .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
            .expect("append");
        checkpoints
            .rewind(&sessions, &tid, 0, false)
            .expect("unchanged workspace must rewind without force");
    }

    #[test]
    fn capture_that_finishes_after_the_deadline_is_not_kept() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("workspace");
        fs::create_dir_all(&ws).expect("create ws");
        fs::write(ws.join("main.txt"), "v1").expect("write");
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_capture_timeout(Duration::from_millis(300))
            .with_hook(|point| {
                if point == TestPoint::FileRead {
                    thread::sleep(Duration::from_secs(1));
                }
            });
        let tid = seed_thread(&sessions, &ws);
        let err = checkpoints
            .record(&tid, 0, &ws)
            .expect_err("a capture that ends after the deadline is late");
        assert!(err.to_string().contains("capture deadline"), "{err}");
        assert!(checkpoints.get(&tid, 0).expect("get").is_none());
        let err = checkpoints
            .record(&tid, 1, &ws)
            .expect_err("the workspace is skipped from then on");
        assert!(err.to_string().contains("until restart"), "{err}");
    }

    #[test]
    fn file_backup_store_stays_out_of_a_later_git_repository() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("plain");
        fs::create_dir_all(&ws).expect("create workspace");
        fs::write(ws.join(".gitignore"), ".env\n").expect("write ignore rules");
        fs::write(ws.join(".env"), "TOKEN=secret-token\n").expect("write env");

        let sessions = JsonlSessionStore::new(ws.join(".darkhorse").join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        checkpoints.record(&tid, 0, &ws).expect("capture");

        git(&ws, &["init", "-q"]);
        git(&ws, &["add", "-A"]);
        let staged = git(&ws, &["ls-files"]);
        assert!(!staged.contains("checkpoints/"), "{staged}");
    }

    #[test]
    fn opening_an_existing_store_ignores_it() {
        let dir = tempdir().expect("tempdir");
        let sessions = dir.path().join("sessions");
        fs::create_dir_all(sessions.join("checkpoints")).expect("create old store");

        let checkpoints = CheckpointStore::from_sessions_dir(&sessions);

        let rules = fs::read(checkpoints.root_dir().join(".gitignore")).expect("ignore file");
        assert_eq!(rules, STORE_IGNORE);
    }

    #[test]
    fn git_capture_keeps_a_store_inside_the_workspace_out_of_the_repository() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        git(
            &ws,
            &[
                "config",
                "remote.origin.url",
                "https://repo-secret-token@example.invalid/repo.git",
            ],
        );
        let global = dir.path().join("global.gitconfig");
        git(
            &ws,
            &[
                "config",
                "--file",
                &global.to_string_lossy(),
                "http.extraheader",
                "Authorization: Bearer user-secret-token",
            ],
        );

        let sessions = JsonlSessionStore::new(ws.join(".darkhorse").join("sessions"));
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir())
            .with_git_env(vec![("GIT_CONFIG_GLOBAL".into(), global.into_os_string())]);
        let tid = seed_thread(&sessions, &ws);
        // The second capture reuses the cached index.
        for frame in [0, 1] {
            checkpoints.record(&tid, frame, &ws).expect("capture");
            let files = manifest_files(&checkpoints, &tid, frame);
            assert!(files.contains_key("app.rs"), "{files:?}");
            assert!(
                !files
                    .keys()
                    .any(|rel| rel.starts_with(".darkhorse/sessions/checkpoints/")),
                "{files:?}"
            );
        }

        let objects = git(&ws, &["cat-file", "--batch-all-objects", "--batch"]);
        assert!(!objects.contains("secret-token"), "{objects}");
    }

    #[test]
    fn git_rewind_leaves_out_a_store_an_older_snapshot_holds() {
        let dir = tempdir().expect("tempdir");
        let ws = dir.path().join("repo");
        init_repo(&ws);
        fs::write(ws.join("app.rs"), "v1\n").expect("write app");
        let store_dir = ws.join(".darkhorse").join("sessions").join("checkpoints");
        let held = store_dir.join("repos").join("old").join("user-config");
        fs::create_dir_all(store_dir.join("repos").join("old")).expect("create old repo dir");
        fs::write(&held, "secret\n").expect("write old config");

        // A store outside the workspace captures these as ordinary files, as older builds did.
        let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
        let outside = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let tid = seed_thread(&sessions, &ws);
        outside.record(&tid, 0, &ws).expect("capture");
        let checkpoints = CheckpointStore::new(store_dir);
        fs::create_dir_all(checkpoints.thread_dir(&tid)).expect("create thread dir");
        fs::copy(
            outside.manifest_path(&tid, 0),
            checkpoints.manifest_path(&tid, 0),
        )
        .expect("copy manifest");
        assert!(
            manifest_files(&checkpoints, &tid, 0)
                .contains_key(".darkhorse/sessions/checkpoints/repos/old/user-config")
        );
        fs::remove_file(&held).expect("remove old config");

        for force in [false, true] {
            sessions
                .append(&tid, &SessionRecord::Message(ChatMessage::user("hi")))
                .expect("append");
            checkpoints
                .rewind(&sessions, &tid, 0, force)
                .expect("rewind");
            assert!(!held.exists(), "force={force}");
        }
    }
}
