use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use agent_protocol::{CheckpointInfo, CheckpointStorageKind, ThreadId};
use chrono::Utc;
use uuid::Uuid;

use crate::error::CoreError;
use crate::session::checkpoint::CheckpointManifest;
use crate::session::checkpoint::CheckpointStore;
use crate::session::checkpoint::git_util::{
    collect_workspace_files, is_git_worktree, list_git_tree_files, safe_thread_segment, sha256_hex,
};

impl CheckpointStore {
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

    pub(crate) fn capture_git_tree(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
    ) -> Result<CheckpointManifest, CoreError> {
        fs::create_dir_all(self.root_dir())?;
        let tmp_index = self
            .root_dir()
            .join(format!("index-{}.tmp", Uuid::new_v4()));

        let add_output = Command::new("git")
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

        let tree_output = Command::new("git")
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

    pub(crate) fn capture_file_backup(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
        workspace_dir: &Path,
    ) -> Result<CheckpointManifest, CoreError> {
        let blobs_dir = self.blobs_dir();
        fs::create_dir_all(&blobs_dir)?;

        let mut files = BTreeMap::new();
        let canonical_store = fs::canonicalize(self.root_dir()).ok();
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
}
