mod git_util;
mod rewind;
mod snapshot;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use agent_protocol::{CheckpointInfo, ThreadId};
use serde::{Deserialize, Serialize};

use crate::session::checkpoint::git_util::safe_thread_segment;

pub const MAX_CHECKPOINT_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CHECKPOINT_FILES: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CheckpointManifest {
    pub(crate) info: CheckpointInfo,
    pub(crate) files: BTreeMap<String, String>,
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

    pub(crate) fn blobs_dir(&self) -> PathBuf {
        self.root_dir.join("blobs")
    }

    pub(crate) fn thread_dir(&self, thread_id: &ThreadId) -> PathBuf {
        self.root_dir.join(safe_thread_segment(thread_id))
    }

    pub(crate) fn manifest_path(&self, thread_id: &ThreadId, frame_id: u64) -> PathBuf {
        self.thread_dir(thread_id)
            .join(format!("frame-{frame_id}.json"))
    }
}
