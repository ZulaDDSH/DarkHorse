use agent_protocol::{
    HarnessEvent, ProjectId, SessionId, ThreadForkParams, ThreadForkResult, ThreadId, ThreadInfo,
    ThreadRole, ThreadSetModelParams, ThreadSetModelResult,
};
use std::sync::Arc;

use chrono::Utc;

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreadModelState {
    pub active_model: Option<String>,
    pub pending_model: Option<String>,
}

fn count_turn_completed(path: &std::path::Path) -> u64 {
    let Ok(text) = std::fs::read_to_string(path) else {
        return 0;
    };
    let mut count = 0u64;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
            && val.get("type").and_then(serde_json::Value::as_str) == Some("turn_completed")
        {
            count = count.saturating_add(1);
        }
    }
    count
}

impl HarnessRuntime {
    pub fn rehydrate_thread_models_from_hierarchy(&self) {
        let Some(hierarchy) = self.hierarchy() else {
            return;
        };
        let Ok(snapshot) = hierarchy.snapshot(None) else {
            return;
        };
        if let Ok(mut guard) = self.thread_models.lock() {
            for project in &snapshot.projects {
                for session in &project.sessions {
                    for thread in &session.threads {
                        let entry = guard.entry(thread.id.clone()).or_default();
                        if thread.active_model.is_some() {
                            entry.active_model.clone_from(&thread.active_model);
                        }
                        if thread.pending_model.is_some() {
                            entry.pending_model.clone_from(&thread.pending_model);
                        }
                    }
                }
            }
        }
    }

    pub fn rehydrate_thread_model(&self, thread_id: &ThreadId) {
        let Some(hierarchy) = self.hierarchy() else {
            return;
        };
        let Ok(info) = hierarchy.thread_info(thread_id) else {
            return;
        };
        if let Ok(mut guard) = self.thread_models.lock() {
            let entry = guard.entry(thread_id.clone()).or_default();
            if info.active_model.is_some() {
                entry.active_model.clone_from(&info.active_model);
            }
            if info.pending_model.is_some() {
                entry.pending_model.clone_from(&info.pending_model);
            }
        }
    }

    pub fn is_thread_running(&self, thread_id: &ThreadId) -> bool {
        self.active_turns
            .lock()
            .is_ok_and(|guard| guard.values().any(|(tid, _)| tid == thread_id))
    }

    pub fn thread_model_state(&self, thread_id: &ThreadId) -> ThreadModelState {
        self.thread_models
            .lock()
            .ok()
            .and_then(|guard| guard.get(thread_id).cloned())
            .unwrap_or_default()
    }

    /// Forks an existing thread into a new `ThreadId` by copying parent JSONL
    /// frames byte-for-byte up through `fork_from_frame_id` (or all frames if `None`).
    #[allow(clippy::too_many_lines)]
    pub fn fork_thread(&self, params: ThreadForkParams) -> Result<ThreadForkResult, HarnessError> {
        let new_thread_id = ThreadId::new_v4();
        let parent_models = self.thread_model_state(&params.thread_id);
        let inherited_active = parent_models.active_model.clone();

        let hierarchy_parent = self.hierarchy().and_then(|hierarchy| {
            hierarchy
                .thread_info(&params.thread_id)
                .ok()
                .map(|info| (Arc::clone(hierarchy), info))
        });
        let use_hierarchy = hierarchy_parent.is_some();

        let mut hierarchy_result = None;
        if let Some((hierarchy, parent_info)) = &hierarchy_parent {
            let mut result = hierarchy.fork_thread(
                &params.thread_id,
                new_thread_id.clone(),
                params.fork_from_frame_id.clone(),
                params.title.clone(),
            )?;
            result.0.project_id = parent_info.project_id.clone();
            result.0.session_id = parent_info.session_id.clone();
            if result.0.active_model.is_none() {
                result.0.active_model.clone_from(&inherited_active);
            }
            if result.0.pending_model.is_none() {
                result
                    .0
                    .pending_model
                    .clone_from(&parent_models.pending_model);
            }
            result.0.turn_count = {
                let child_path = hierarchy.store().thread_path(&result.0);
                count_turn_completed(&child_path)
            };
            hierarchy_result = Some(result);
        }

        let session_result =
            if !use_hierarchy && self.sessions.thread_path(&params.thread_id).is_file() {
                Some(self.sessions.fork_thread(
                    &params.thread_id,
                    new_thread_id.clone(),
                    params.fork_from_frame_id.as_deref(),
                    params.title.clone(),
                )?)
            } else {
                None
            };

        let (mut thread_info, copied_frames) = match (hierarchy_result, session_result) {
            (Some((info, copied)), _) => (info, copied),
            (None, Some(forked)) => {
                let now = Utc::now();
                let title = forked
                    .summary
                    .title
                    .unwrap_or_else(|| format!("Fork of {}", params.thread_id));
                let (project_id, session_id, role) = if let Some(parent_info) = self
                    .hierarchy()
                    .and_then(|h| h.thread_info(&params.thread_id).ok())
                {
                    (
                        parent_info.project_id.clone(),
                        parent_info.session_id.clone(),
                        parent_info.role,
                    )
                } else {
                    let suffix = params.thread_id.as_str();
                    (
                        ProjectId::new(format!("flat-{suffix}")),
                        SessionId::new(format!("flat-{suffix}")),
                        ThreadRole::Master,
                    )
                };
                let mut info = ThreadInfo::new(project_id, session_id, role, title)
                    .with_fork(params.thread_id.clone(), params.fork_from_frame_id.clone())
                    .with_models(
                        inherited_active
                            .clone()
                            .or_else(|| parent_models.active_model.clone()),
                        parent_models.pending_model.clone(),
                    );
                info.id = new_thread_id.clone();
                info.created_at = now;
                info.updated_at = now;
                info.turn_count = forked.summary.turn_count;
                (info, forked.copied_frames)
            }
            (None, None) => {
                return Err(agent_core::CoreError::SessionNotFound(params.thread_id).into());
            }
        };

        if thread_info.active_model.is_none() {
            thread_info.active_model.clone_from(&inherited_active);
        }

        if let Ok(mut guard) = self.thread_models.lock() {
            guard.insert(
                thread_info.id.clone(),
                ThreadModelState {
                    active_model: thread_info.active_model.clone(),
                    pending_model: thread_info.pending_model.clone(),
                },
            );
        }

        let now = Utc::now();
        let _ = self.event_tx.send(HarnessEvent::ThreadCreated {
            thread_id: thread_info.id.clone(),
            title: Some(thread_info.title.clone()),
            created_at: now,
        });
        let _ = self.event_tx.send(HarnessEvent::ThreadUpdated {
            thread_id: thread_info.id.clone(),
            title: Some(thread_info.title.clone()),
            active_model: thread_info.active_model.clone(),
            pending_model: thread_info.pending_model.clone(),
            parent_thread_id: thread_info.parent_thread_id.clone(),
            fork_from_frame_id: thread_info.fork_from_frame_id.clone(),
            team_mode: None,
            updated_at: now,
        });

        Ok(ThreadForkResult {
            thread: thread_info,
            copied_frames,
        })
    }

    /// Updates a thread's model. If the thread is idle, updates `active_model`
    /// immediately; if a turn is currently running, sets `pending_model` without
    /// cancelling or disrupting the in-flight stream.
    pub fn set_thread_model(
        &self,
        params: ThreadSetModelParams,
    ) -> Result<ThreadSetModelResult, HarnessError> {
        let model = params.model.trim().to_owned();
        if model.is_empty() {
            return Err(HarnessError::InvalidState(
                "model name cannot be empty".to_owned(),
            ));
        }

        let is_running = self.is_thread_running(&params.thread_id);
        let (active_model, pending_model, applied_immediately) = {
            let mut guard = self.thread_models.lock().map_err(|_| {
                HarnessError::InvalidState("thread_models lock poisoned".to_owned())
            })?;
            let entry = guard.entry(params.thread_id.clone()).or_default();

            if is_running {
                if entry.active_model.is_none() {
                    entry.active_model = Some(self.config.default_model.clone());
                }
                entry.pending_model = Some(model);
                (
                    entry.active_model.clone(),
                    entry.pending_model.clone(),
                    false,
                )
            } else {
                entry.active_model = Some(model);
                entry.pending_model = None;
                (entry.active_model.clone(), None, true)
            }
        };

        if let Some(hierarchy) = self.hierarchy() {
            let _ = hierarchy.update_thread_models(
                &params.thread_id,
                active_model.clone(),
                pending_model.clone(),
            );
        }

        let _ = self.event_tx.send(HarnessEvent::ThreadUpdated {
            thread_id: params.thread_id.clone(),
            title: None,
            active_model: active_model.clone(),
            pending_model: pending_model.clone(),
            parent_thread_id: None,
            fork_from_frame_id: None,
            team_mode: None,
            updated_at: Utc::now(),
        });

        Ok(ThreadSetModelResult {
            thread_id: params.thread_id,
            active_model,
            pending_model,
            applied_immediately,
        })
    }

    /// Called at the start of a new turn: promotes `pending_model` -> `active_model`
    /// (clearing `pending_model` and emitting `ThreadUpdated`), then returns the
    /// effective model for this turn.
    pub(crate) fn promote_and_resolve_turn_model(
        &self,
        thread_id: &ThreadId,
        model_override: Option<String>,
    ) -> Result<String, HarnessError> {
        let (promoted, active_model) = {
            let mut guard = self.thread_models.lock().map_err(|_| {
                HarnessError::InvalidState("thread_models lock poisoned".to_owned())
            })?;
            let entry = guard.entry(thread_id.clone()).or_default();

            if let Some(pending) = entry.pending_model.take().filter(|m| !m.trim().is_empty()) {
                entry.active_model = Some(pending);
                (true, entry.active_model.clone())
            } else {
                let override_model = model_override
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned);
                let current_empty = entry
                    .active_model
                    .as_deref()
                    .is_none_or(|m| m.trim().is_empty());
                if current_empty {
                    let chosen = override_model
                        .clone()
                        .unwrap_or_else(|| self.config.default_model.clone());
                    entry.active_model = Some(chosen);
                    let updated = !entry
                        .active_model
                        .as_deref()
                        .is_none_or(|m| m.trim().is_empty());
                    (updated, entry.active_model.clone())
                } else if let Some(explicit) = override_model {
                    let changed = entry.active_model.as_deref() != Some(explicit.as_str());
                    entry.active_model = Some(explicit);
                    (changed, entry.active_model.clone())
                } else {
                    (false, entry.active_model.clone())
                }
            }
        };

        if promoted {
            if let Some(hierarchy) = self.hierarchy() {
                let _ = hierarchy.update_thread_models(thread_id, active_model.clone(), None);
            }
            let _ = self.event_tx.send(HarnessEvent::ThreadUpdated {
                thread_id: thread_id.clone(),
                title: None,
                active_model: active_model.clone(),
                pending_model: None,
                parent_thread_id: None,
                fork_from_frame_id: None,
                team_mode: None,
                updated_at: Utc::now(),
            });
        }

        if promoted {
            Ok(active_model.unwrap_or_else(|| self.config.default_model.clone()))
        } else {
            Ok(model_override
                .or(active_model)
                .unwrap_or_else(|| self.config.default_model.clone()))
        }
    }
}
