use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use agent_protocol::{CheckpointStorageKind, ThreadId};
use uuid::Uuid;

use crate::error::CoreError;
use crate::session::JsonlSessionStore;
use crate::session::checkpoint::CheckpointManifest;
use crate::session::checkpoint::CheckpointStore;
use crate::session::checkpoint::RewindOutcome;
use crate::session::checkpoint::git_util::{
    collect_workspace_files, list_git_tracked_files, list_git_untracked_files, sha256_file,
};

impl CheckpointStore {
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

    pub(crate) fn restore_git_tree(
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
            fs::create_dir_all(self.root_dir())?;
            let tmp_index = self
                .root_dir()
                .join(format!("index-{}.tmp", Uuid::new_v4()));
            let read_out = Command::new("git")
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

            let checkout_out = Command::new("git")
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

    pub(crate) fn restore_file_backup(
        &self,
        workspace_dir: &Path,
        manifest: &CheckpointManifest,
        force: bool,
    ) -> Result<usize, CoreError> {
        let canonical_store = fs::canonicalize(self.root_dir()).ok();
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

        let canonical_ws = fs::canonicalize(workspace_dir)?;
        let blobs_dir = self.blobs_dir();
        for (rel, hash) in &manifest.files {
            let blob_path = blobs_dir.join(hash);
            let bytes = fs::read(&blob_path)?;
            let target = verify_contained_restore_target(&canonical_ws, workspace_dir, rel)?;
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let verified_target =
                verify_contained_restore_target(&canonical_ws, workspace_dir, rel)?;
            if let Ok(meta) = fs::symlink_metadata(&verified_target) {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::InvalidConfig(format!(
                        "refusing to restore over symlink `{rel}`"
                    )));
                }
                if meta.is_dir() {
                    fs::remove_dir(&verified_target)?;
                }
            }
            fs::write(&verified_target, bytes)?;
            restored = restored.saturating_add(1);
        }

        Ok(restored)
    }
}

fn verify_contained_restore_target(
    canonical_ws: &Path,
    workspace_dir: &Path,
    rel: &str,
) -> Result<PathBuf, CoreError> {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return Err(CoreError::InvalidConfig(format!(
            "checkpoint path `{rel}` must be relative"
        )));
    }
    let mut cur = workspace_dir.to_path_buf();
    for component in rel_path.components() {
        match component {
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => {
                return Err(CoreError::InvalidConfig(format!(
                    "checkpoint path `{rel}` escapes workspace root"
                )));
            }
            std::path::Component::CurDir => {}
            std::path::Component::Normal(part) => {
                cur.push(part);
                if let Ok(meta) = fs::symlink_metadata(&cur) {
                    if meta.file_type().is_symlink() {
                        return Err(CoreError::InvalidConfig(format!(
                            "refusing to restore through symlink component in `{rel}`"
                        )));
                    }
                    let resolved = fs::canonicalize(&cur)?;
                    if !resolved.starts_with(canonical_ws) {
                        return Err(CoreError::InvalidConfig(format!(
                            "checkpoint path `{rel}` resolves outside workspace root"
                        )));
                    }
                }
            }
        }
    }
    if let Some(parent) = cur.parent() {
        let mut ancestor = parent;
        while !ancestor.exists() {
            let Some(next) = ancestor.parent() else {
                break;
            };
            ancestor = next;
        }
        if ancestor.exists() {
            let resolved = fs::canonicalize(ancestor)?;
            if !resolved.starts_with(canonical_ws) {
                return Err(CoreError::InvalidConfig(format!(
                    "checkpoint parent for `{rel}` escapes workspace root"
                )));
            }
        }
    }
    Ok(cur)
}
