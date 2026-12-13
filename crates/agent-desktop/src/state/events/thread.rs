use agent_protocol::{ThreadId, ThreadSummary};
use chrono::DateTime;
use chrono::Utc;

use crate::state::StudioStore;
use crate::state::types::{ThreadTelemetry, ThreadView};

impl StudioStore {
    pub(crate) fn on_thread_created(
        &mut self,
        thread_id: &ThreadId,
        title: Option<&str>,
        created_at: DateTime<Utc>,
    ) {
        let workspace = self.workspace.clone();
        let summary = ThreadSummary {
            thread_id: thread_id.clone(),
            title: title.map(str::to_owned),
            workspace_dir: workspace,
            created_at,
            updated_at: created_at,
            turn_count: 0,
        };
        self.threads
            .entry(thread_id.as_str().to_owned())
            .or_insert_with(|| ThreadView {
                summary,
                status_label: "Moving".to_owned(),
                active_turn_id: None,
                parent_thread_id: None,
                fork_from_frame_id: None,
                active_model: None,
                pending_model: None,
                recovery_state: None,
                telemetry: ThreadTelemetry::default(),
                items: Vec::new(),
            });
        if let Some(title) = title {
            title.clone_into(&mut self.goal.title);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn on_thread_updated(
        &mut self,
        thread_id: &ThreadId,
        title: Option<&str>,
        active_model: Option<&str>,
        pending_model: Option<&str>,
        parent_thread_id: Option<&ThreadId>,
        fork_from_frame_id: Option<&str>,
        updated_at: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, updated_at);
        thread.summary.updated_at = updated_at;
        if let Some(t) = title {
            thread.summary.title = Some(t.to_owned());
        }
        if let Some(m) = active_model {
            thread.active_model = Some(m.to_owned());
        }
        thread.pending_model = pending_model.map(str::to_owned);
        if let Some(p) = parent_thread_id {
            thread.parent_thread_id = Some(p.clone());
        }
        if let Some(f) = fork_from_frame_id {
            thread.fork_from_frame_id = Some(f.to_owned());
        }
    }

    pub(crate) fn on_thread_rewound(
        &mut self,
        thread_id: &ThreadId,
        frame_id: u64,
        restored_files: usize,
        truncated_frames: usize,
        rewound_at: DateTime<Utc>,
    ) {
        self.apply_thread_rewound(
            thread_id,
            frame_id,
            restored_files,
            truncated_frames,
            rewound_at,
        );
        self.push_board_message(
            "harness",
            "harness",
            format!(
                "Thread {thread_id} rewound to frame #{frame_id} ({restored_files} file(s) restored)"
            ),
        );
    }
}
