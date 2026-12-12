use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ids::ThreadId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CheckpointStorageKind {
    GitTree,
    FileBackup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointInfo {
    pub thread_id: ThreadId,
    pub frame_id: u64,
    pub workspace_dir: String,
    pub storage_kind: CheckpointStorageKind,
    pub snapshot_ref: String,
    pub file_count: usize,
    pub created_at: DateTime<Utc>,
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_info_round_trips() {
        let info = CheckpointInfo {
            thread_id: ThreadId::new_v4(),
            frame_id: 4,
            workspace_dir: "/tmp/work".to_owned(),
            storage_kind: CheckpointStorageKind::GitTree,
            snapshot_ref: "deadbeef".to_owned(),
            file_count: 3,
            created_at: Utc::now(),
        };
        let value = serde_json::to_value(&info).expect("serialize checkpoint info");
        assert_eq!(value["storage_kind"], "git_tree");
        assert_eq!(value["frame_id"], 4);
        let decoded: CheckpointInfo =
            serde_json::from_value(value).expect("deserialize checkpoint info");
        assert_eq!(decoded, info);
    }

    #[test]
    fn thread_rewind_rpc_and_event_round_trip() {
        use crate::{
            HarnessEvent, JsonRpcError, ThreadRewindParams, ThreadRewindResult, error_codes,
            methods::names,
        };

        assert_eq!(names::THREAD_REWIND, "thread/rewind");
        assert_eq!(error_codes::DIRTY_WORKSPACE_CONFLICT, -32010);

        let tid = ThreadId::new_v4();
        let params: ThreadRewindParams = serde_json::from_value(serde_json::json!({
            "thread_id": tid.as_str(),
            "frame_id": 7
        }))
        .expect("deserialize params with default force");
        assert!(!params.force);
        assert_eq!(params.frame_id, 7);

        let result = ThreadRewindResult {
            thread_id: tid.clone(),
            frame_id: 7,
            restored_files: 2,
            truncated_frames: 5,
        };
        let encoded_res = serde_json::to_value(&result).expect("serialize result");
        let decoded_res: ThreadRewindResult =
            serde_json::from_value(encoded_res).expect("deserialize result");
        assert_eq!(decoded_res, result);

        let event = HarnessEvent::ThreadRewound {
            thread_id: tid,
            frame_id: 7,
            restored_files: 2,
            truncated_frames: 5,
            rewound_at: Utc::now(),
        };
        let event_json = serde_json::to_value(&event).expect("serialize event");
        assert_eq!(event_json["type"], "thread_rewound");
        let decoded_event: HarnessEvent =
            serde_json::from_value(event_json).expect("deserialize event");
        assert_eq!(decoded_event, event);

        let err = JsonRpcError::dirty_workspace_conflict(
            "dirty untracked conflict",
            &["untracked.txt".to_owned()],
        );
        assert_eq!(err.code, error_codes::DIRTY_WORKSPACE_CONFLICT);
        assert_eq!(
            err.data
                .as_ref()
                .and_then(|d| d.get("code"))
                .and_then(|v| v.as_str()),
            Some("dirty_workspace_conflict")
        );
    }
}
