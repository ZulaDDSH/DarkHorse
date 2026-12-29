use agent_protocol::{
    CheckpointInfo, HarnessEvent, ThreadId, ThreadRewindParams, ThreadRewindResult,
};
use chrono::Utc;
use tracing::warn;

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

impl HarnessRuntime {
    pub fn list_checkpoints(
        &self,
        thread_id: &ThreadId,
    ) -> Result<Vec<CheckpointInfo>, HarnessError> {
        Ok(self.checkpoints.list(thread_id)?)
    }

    pub fn record_checkpoint(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
    ) -> Result<CheckpointInfo, HarnessError> {
        let workspace_dir = self.resolve_thread_workspace(thread_id);
        Ok(self
            .checkpoints
            .record(thread_id, frame_id, &workspace_dir)?)
    }

    pub(crate) fn record_checkpoint_at_current_frame(&self, thread_id: &ThreadId) {
        let workspace_dir = self.resolve_thread_workspace(thread_id);
        if !workspace_dir.is_dir() {
            return;
        }
        let Ok(count) = self.sessions.frame_count(thread_id) else {
            return;
        };
        if count == 0 {
            return;
        }
        let frame_id = count.saturating_sub(1);
        if self
            .checkpoints
            .get(thread_id, frame_id)
            .ok()
            .flatten()
            .is_some()
        {
            return;
        }
        if let Err(err) = self.checkpoints.record(thread_id, frame_id, &workspace_dir) {
            warn!(
                thread_id = %thread_id,
                frame_id,
                error = %err,
                "failed to capture workspace checkpoint"
            );
        }
    }

    pub fn rewind_thread(
        &self,
        params: &ThreadRewindParams,
    ) -> Result<ThreadRewindResult, HarnessError> {
        if self.is_thread_running(&params.thread_id) {
            return Err(HarnessError::InvalidState(
                "cannot rewind thread while a turn is running".to_owned(),
            ));
        }

        let outcome = self.checkpoints.rewind(
            &self.sessions,
            &params.thread_id,
            params.frame_id,
            params.force,
        )?;
        self.forget_completed_items(&params.thread_id);

        let _ = self.event_tx.send(HarnessEvent::ThreadRewound {
            thread_id: outcome.thread_id.clone(),
            frame_id: outcome.frame_id,
            restored_files: outcome.restored_files,
            truncated_frames: outcome.truncated_frames,
            rewound_at: Utc::now(),
        });

        Ok(ThreadRewindResult {
            thread_id: outcome.thread_id,
            frame_id: outcome.frame_id,
            restored_files: outcome.restored_files,
            truncated_frames: outcome.truncated_frames,
        })
    }
}
