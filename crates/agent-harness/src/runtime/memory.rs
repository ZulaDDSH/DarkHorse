use std::collections::HashMap;
use std::path::{Path, PathBuf};

use agent_core::{
    ChatMessage, CompletionRequest, DEFAULT_MAX_SEARCH_RESULTS, MemoryError, MemoryStore,
    SaveMemoryRequest, StreamEvent, project_memory_dir,
};
use agent_protocol::{
    CommitmentStatus, MemoryAskParams, MemoryAskResult, MemoryCitation,
    MemoryCommitmentsListParams, MemoryCommitmentsListResult, MemoryCommitmentsUpdateParams,
    MemoryCommitmentsUpdateResult, MemoryDeleteParams, MemoryDeleteResult, MemoryGraphParams,
    MemoryGraphResult, MemoryKind, MemoryListParams, MemoryListResult, MemoryOrganizeParams,
    MemoryOrganizeResult, MemoryPinParams, MemoryPinResult, MemorySaveParams, MemorySaveResult,
    MemoryScope, MemorySearchParams, MemorySearchResult, MemoryVoiceIngestParams,
    MemoryVoiceIngestResult, ProjectId, ThreadId,
};
use base64::Engine as _;
use futures_util::StreamExt as _;
use serde_json::json;
use tokio::process::Command;
use tracing::warn;

use crate::error::HarnessError;
use crate::policy::PolicyDecision;
use crate::runtime::HarnessRuntime;

const MAX_VOICE_AUDIO_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttConfig {
    pub whisper_cli: Option<PathBuf>,
    pub endpoint_url: Option<String>,
    pub api_key: Option<String>,
    pub model: Option<String>,
}

impl SttConfig {
    pub fn from_env() -> Option<Self> {
        let whisper_cli = std::env::var("DARKHORSE_WHISPER_CLI")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let endpoint_url = std::env::var("DARKHORSE_STT_ENDPOINT")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if whisper_cli.is_none() && endpoint_url.is_none() {
            return None;
        }
        let api_key = std::env::var("DARKHORSE_STT_API_KEY")
            .or_else(|_| std::env::var("OPENAI_API_KEY"))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let model = std::env::var("DARKHORSE_STT_MODEL")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        Some(Self {
            whisper_cli,
            endpoint_url,
            api_key,
            model,
        })
    }
}

impl HarnessRuntime {
    pub(crate) fn resolve_memory_store(&self, project_id: Option<&ProjectId>) -> MemoryStore {
        let Some(pid) = project_id else {
            return self.memory.clone();
        };
        if let Some(hierarchy) = self.hierarchy()
            && let Ok(project) = hierarchy.store().load_project(pid)
        {
            return MemoryStore::new(
                self.memory.global_dir().to_path_buf(),
                Some(project_memory_dir(Path::new(&project.workspace_root))),
            );
        }
        self.memory.clone()
    }

    pub(crate) fn memory_store_for_thread(&self, thread_id: &ThreadId) -> MemoryStore {
        if let Some(hierarchy) = self.hierarchy()
            && let Ok(info) = hierarchy.thread_info(thread_id)
            && let Ok(project) = hierarchy.store().load_project(&info.project_id)
        {
            return MemoryStore::new(
                self.memory.global_dir().to_path_buf(),
                Some(project_memory_dir(Path::new(&project.workspace_root))),
            );
        }
        self.memory.clone()
    }

    fn ensure_memory_write_allowed(
        &self,
        tool_name: &str,
        scope: MemoryScope,
        details: &serde_json::Value,
    ) -> Result<(), HarnessError> {
        match self.policy.evaluate_memory_write(tool_name, scope, details) {
            PolicyDecision::Allow | PolicyDecision::RequireApproval { .. } => Ok(()),
            PolicyDecision::Deny { reason } => Err(HarnessError::PolicyDenied {
                action: tool_name.to_owned(),
                reason,
            }),
        }
    }

    fn effective_scope(store: &MemoryStore, scope: Option<MemoryScope>, id: &str) -> MemoryScope {
        if let Some(sc) = scope {
            return sc;
        }
        let in_project = store.get(MemoryScope::Project, id).ok().flatten().is_some();
        if in_project {
            return MemoryScope::Project;
        }
        MemoryScope::Global
    }

    fn project_name_map(&self) -> HashMap<ProjectId, String> {
        let mut names = HashMap::new();
        if let Some(h) = self.hierarchy()
            && let Ok(projects) = h.store().list_projects(None)
        {
            for p in projects {
                names.insert(p.id, p.name);
            }
        }
        names
    }

    pub fn memory_list(&self, params: &MemoryListParams) -> Result<MemoryListResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let entries = store.list_filtered(
            params.scope,
            params.tag.as_deref(),
            params.pinned_only,
            params.limit,
        )?;
        Ok(MemoryListResult { entries })
    }

    pub fn memory_search(
        &self,
        params: &MemorySearchParams,
    ) -> Result<MemorySearchResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let limit = params
            .limit
            .unwrap_or(DEFAULT_MAX_SEARCH_RESULTS)
            .min(DEFAULT_MAX_SEARCH_RESULTS);
        let hits = store.search(&params.query, params.scope, limit)?;
        Ok(MemorySearchResult { hits })
    }

    pub fn memory_save(&self, params: MemorySaveParams) -> Result<MemorySaveResult, HarnessError> {
        self.ensure_memory_write_allowed(
            "memory_save",
            params.scope,
            &json!({
                "id": params.id,
                "scope": params.scope.as_str(),
                "title": params.title,
                "project_id": params.project_id.as_ref().map(ToString::to_string),
            }),
        )?;
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let mut req = SaveMemoryRequest::new(params.scope, params.title, params.content)
            .with_tags(params.tags)
            .with_pinned(params.pinned)
            .with_kind(params.kind)
            .with_project_id(params.project_id)
            .with_topic(params.topic)
            .with_links(params.links)
            .with_supersedes(params.supersedes)
            .with_source_thread_id(params.source_thread_id);
        if let Some(id) = params.id {
            req = req.with_id(id);
        }
        let entry = store.save(req)?;
        Ok(MemorySaveResult { entry })
    }

    pub fn memory_delete(
        &self,
        params: &MemoryDeleteParams,
    ) -> Result<MemoryDeleteResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let scope = Self::effective_scope(&store, params.scope, &params.id);
        self.ensure_memory_write_allowed(
            "memory_delete",
            scope,
            &json!({
                "id": params.id,
                "scope": scope.as_str(),
                "project_id": params.project_id.as_ref().map(ToString::to_string),
            }),
        )?;
        let deleted = store.delete(params.scope, &params.id)?;
        Ok(MemoryDeleteResult { deleted })
    }

    pub fn memory_pin(&self, params: &MemoryPinParams) -> Result<MemoryPinResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let scope = Self::effective_scope(&store, params.scope, &params.id);
        self.ensure_memory_write_allowed(
            "memory_pin",
            scope,
            &json!({
                "id": params.id,
                "pinned": params.pinned,
                "scope": scope.as_str(),
                "project_id": params.project_id.as_ref().map(ToString::to_string),
            }),
        )?;
        let entry = store.set_pinned(params.scope, &params.id, params.pinned)?;
        Ok(MemoryPinResult { entry })
    }

    pub fn memory_graph(
        &self,
        params: &MemoryGraphParams,
    ) -> Result<MemoryGraphResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let hierarchy_store = self.hierarchy().map(|h| h.store());
        let snapshot = store.build_graph(hierarchy_store, params.project_id.as_ref())?;
        Ok(MemoryGraphResult { snapshot })
    }

    #[allow(clippy::too_many_lines)]
    pub async fn memory_ask(
        &self,
        params: &MemoryAskParams,
    ) -> Result<MemoryAskResult, HarnessError> {
        let question = params.question.trim();
        if question.is_empty() {
            return Err(HarnessError::Memory(MemoryError::InvalidInput(
                "question cannot be empty".to_owned(),
            )));
        }

        let store = self.resolve_memory_store(params.project_id.as_ref());
        let limit = params.limit.unwrap_or(8).clamp(1, 20);
        let hits =
            store.search_filtered(question, None, params.project_id.as_ref(), None, limit)?;

        let project_names = self.project_name_map();
        let mut citations = Vec::new();
        let mut context_blocks = Vec::new();

        if hits.is_empty() {
            let fallback = store.list_filtered(None, None, false, Some(limit))?;
            for entry in fallback {
                if let Some(pid) = &params.project_id
                    && entry.project_id.as_ref() != Some(pid)
                {
                    continue;
                }
                let date = entry.created_at.format("%Y-%m-%d").to_string();
                let project_name = entry
                    .project_id
                    .as_ref()
                    .and_then(|pid| project_names.get(pid).cloned());
                let excerpt = excerpt_text(&entry.content, 240);
                context_blocks.push(format!(
                    "[{} | {} | {}]\n{}",
                    entry.id, entry.title, date, entry.content
                ));
                citations.push(MemoryCitation {
                    note_id: entry.id,
                    title: entry.title,
                    project_name,
                    created_at: entry.created_at,
                    excerpt,
                });
            }
        } else {
            for hit in hits {
                let date = hit.entry.created_at.format("%Y-%m-%d").to_string();
                let project_name = hit
                    .entry
                    .project_id
                    .as_ref()
                    .and_then(|pid| project_names.get(pid).cloned());
                let excerpt = if hit.snippet.is_empty() {
                    excerpt_text(&hit.entry.content, 240)
                } else {
                    hit.snippet
                };
                context_blocks.push(format!(
                    "[{} | {} | {}]\n{}",
                    hit.entry.id, hit.entry.title, date, hit.entry.content
                ));
                citations.push(MemoryCitation {
                    note_id: hit.entry.id,
                    title: hit.entry.title,
                    project_name,
                    created_at: hit.entry.created_at,
                    excerpt,
                });
            }
        }

        if citations.is_empty() {
            return Ok(MemoryAskResult {
                answer: "No matching notes were found in your Second Brain for this question."
                    .to_owned(),
                citations,
            });
        }

        let system = "You are a read-only Second Brain assistant. Answer strictly from the provided notes. Cite supporting notes inline using their exact bracket handles `[note_id | title | date]`. If the notes do not contain the answer, say so clearly.".to_owned();
        let prompt = format!(
            "Question:\n{question}\n\nNotes:\n{}",
            context_blocks.join("\n\n---\n\n")
        );

        let req = CompletionRequest {
            model: self.config.default_model.clone(),
            system: Some(system),
            messages: vec![ChatMessage::user(prompt)],
            tools: Vec::new(),
            max_tokens: Some(1024),
            temperature: Some(0.1),
            reasoning_effort: None,
            session_id: None,
            access_mode: Some(agent_protocol::AccessMode::ReadOnly),
        };

        let mut stream = self.provider.stream_completion(req).await?;
        let mut answer = String::new();
        while let Some(item) = stream.next().await {
            if let StreamEvent::TextDelta(delta) = item? {
                answer.push_str(&delta);
            }
        }

        Ok(MemoryAskResult {
            answer: answer.trim().to_owned(),
            citations,
        })
    }

    pub async fn memory_organize(
        &self,
        params: &MemoryOrganizeParams,
    ) -> Result<MemoryOrganizeResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref());
        if let Some(snapshot_id) = params
            .undo_snapshot_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.ensure_memory_write_allowed(
                "memory_organize_undo",
                MemoryScope::Project,
                &json!({ "snapshot_id": snapshot_id }),
            )?;
            let undone_notes = store.organize_undo(snapshot_id)?;
            return Ok(MemoryOrganizeResult {
                applied: false,
                suggestions: Vec::new(),
                rollback_snapshot_id: None,
                undone_notes,
            });
        }

        let hierarchy_store = self.hierarchy().map(|h| h.store());
        let mut suggestions = store.organize_plan(hierarchy_store, params.project_id.as_ref())?;

        if params.use_llm {
            self.enrich_organize_with_llm(&store, &mut suggestions)
                .await?;
        }

        if !params.apply {
            return Ok(MemoryOrganizeResult {
                applied: false,
                suggestions,
                rollback_snapshot_id: None,
                undone_notes: 0,
            });
        }

        self.ensure_memory_write_allowed(
            "memory_organize_apply",
            MemoryScope::Project,
            &json!({ "suggestion_count": suggestions.len() }),
        )?;
        let snapshot = store.organize_apply(&suggestions)?;
        Ok(MemoryOrganizeResult {
            applied: true,
            suggestions,
            rollback_snapshot_id: Some(snapshot.snapshot_id),
            undone_notes: 0,
        })
    }

    #[allow(clippy::too_many_lines)]
    async fn enrich_organize_with_llm(
        &self,
        store: &MemoryStore,
        suggestions: &mut Vec<agent_protocol::OrganizeSuggestion>,
    ) -> Result<(), HarnessError> {
        let Some(hierarchy) = self.hierarchy() else {
            return Ok(());
        };
        let projects = hierarchy.store().list_projects(None)?;
        if projects.is_empty() {
            return Ok(());
        }
        let valid_projects: HashMap<String, (ProjectId, String)> = projects
            .iter()
            .map(|p| (p.id.as_str().to_owned(), (p.id.clone(), p.name.clone())))
            .collect();

        let suggested_projects: HashMap<String, bool> = suggestions
            .iter()
            .map(|s| (s.note_id.clone(), s.suggested_project_id.is_some()))
            .collect();

        let entries = store.list_filtered(None, None, false, Some(200))?;
        let uncategorized: Vec<_> = entries
            .into_iter()
            .filter(|e| {
                e.project_id.is_none() && !suggested_projects.get(&e.id).copied().unwrap_or(false)
            })
            .take(25)
            .collect();
        if uncategorized.is_empty() {
            return Ok(());
        }

        let project_list = projects
            .iter()
            .map(|p| {
                format!(
                    "- id: {} | name: {} | root: {}",
                    p.id, p.name, p.workspace_root
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let notes_list = uncategorized
            .iter()
            .map(|n| {
                format!(
                    "- id: {} | title: {} | excerpt: {}",
                    n.id,
                    n.title,
                    excerpt_text(&n.content, 160)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        let prompt = format!(
            "Classify each note into one of the real projects below if it clearly belongs, and suggest a short lowercase topic. Return ONLY a JSON array of objects: [{{\"note_id\":\"...\",\"project_id\":\"...\",\"topic\":\"...\",\"reason\":\"...\"}}]. Omit notes that do not match any project.\n\nProjects:\n{project_list}\n\nNotes:\n{notes_list}"
        );
        let req = CompletionRequest {
            model: self.config.default_model.clone(),
            system: Some(
                "You return strict JSON arrays classifying notes into valid project IDs only."
                    .to_owned(),
            ),
            messages: vec![ChatMessage::user(prompt)],
            tools: Vec::new(),
            max_tokens: Some(1024),
            temperature: Some(0.0),
            reasoning_effort: None,
            session_id: None,
            access_mode: Some(agent_protocol::AccessMode::ReadOnly),
        };

        let mut stream = self.provider.stream_completion(req).await?;
        let mut raw = String::new();
        while let Some(item) = stream.next().await {
            if let StreamEvent::TextDelta(delta) = item? {
                raw.push_str(&delta);
            }
        }

        let json_slice = extract_json_array(raw.trim());

        let Ok(items) = serde_json::from_str::<Vec<LlmOrganizeClassification>>(json_slice) else {
            return Ok(());
        };
        let note_titles: HashMap<String, String> =
            uncategorized.into_iter().map(|n| (n.id, n.title)).collect();

        for item in items {
            let Some(title) = note_titles.get(&item.note_id) else {
                continue;
            };
            let matched_project = item
                .project_id
                .as_deref()
                .and_then(|pid| valid_projects.get(pid).cloned());
            let clean_topic = item
                .topic
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_ascii_lowercase);
            if matched_project.is_none() && clean_topic.is_none() {
                continue;
            }
            let reason = item
                .reason
                .filter(|r| !r.trim().is_empty())
                .unwrap_or_else(|| "LLM project/topic classification".to_owned());
            if let Some(existing) = suggestions.iter_mut().find(|s| s.note_id == item.note_id) {
                if existing.suggested_project_id.is_none()
                    && let Some((pid, pname)) = matched_project
                {
                    existing.suggested_project_id = Some(pid);
                    existing.suggested_project_name = Some(pname);
                }
                if existing.suggested_topic.is_none() {
                    existing.suggested_topic = clean_topic;
                }
                if !existing.reason.is_empty() {
                    existing.reason.push_str("; ");
                }
                existing.reason.push_str(&reason);
            } else {
                let (suggested_project_id, suggested_project_name) = match matched_project {
                    Some((pid, pname)) => (Some(pid), Some(pname)),
                    None => (None, None),
                };
                suggestions.push(agent_protocol::OrganizeSuggestion {
                    note_id: item.note_id,
                    title: title.clone(),
                    current_project_id: None,
                    suggested_project_id,
                    suggested_project_name,
                    suggested_topic: clean_topic,
                    suggested_links: Vec::new(),
                    suggested_supersedes: None,
                    reason,
                });
            }
        }
        suggestions.sort_by(|a, b| a.note_id.cmp(&b.note_id));
        Ok(())
    }

    pub fn memory_commitments_list(
        &self,
        params: &MemoryCommitmentsListParams,
    ) -> Result<MemoryCommitmentsListResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let commitments = store.commitments_list(
            params.project_id.as_ref(),
            params.status,
            params.include_snoozed,
        )?;
        Ok(MemoryCommitmentsListResult { commitments })
    }

    pub fn memory_commitments_update(
        &self,
        params: &MemoryCommitmentsUpdateParams,
    ) -> Result<MemoryCommitmentsUpdateResult, HarnessError> {
        self.ensure_memory_write_allowed(
            "memory_commitments_update",
            MemoryScope::Project,
            &json!({ "id": params.id, "action": params.action }),
        )?;
        let store = self.resolve_memory_store(params.project_id.as_ref());
        let snooze_days = params.snooze_days.unwrap_or(3);
        let commitment = store.commitments_update(&params.id, params.action, snooze_days)?;
        Ok(MemoryCommitmentsUpdateResult { commitment })
    }

    pub async fn memory_voice_ingest(
        &self,
        params: MemoryVoiceIngestParams,
    ) -> Result<MemoryVoiceIngestResult, HarnessError> {
        let scope = if params.project_id.is_some() {
            MemoryScope::Project
        } else {
            MemoryScope::Global
        };
        self.ensure_memory_write_allowed(
            "memory_voice_ingest",
            scope,
            &json!({
                "project_id": params.project_id.as_ref().map(ToString::to_string),
                "has_path": params.audio_path.is_some(),
                "has_base64": params.audio_base64.is_some(),
            }),
        )?;

        let stt = self
            .config
            .stt
            .clone()
            .or_else(SttConfig::from_env)
            .ok_or_else(|| {
                HarnessError::Memory(MemoryError::SttNotConfigured(
                    "Configure DARKHORSE_WHISPER_CLI=/path/to/whisper or DARKHORSE_STT_ENDPOINT=https://... (with optional DARKHORSE_STT_API_KEY) to enable voice ingestion.".to_owned(),
                ))
            })?;

        let (audio_path, cleanup_temp) = materialize_audio_input(&params)?;
        let transcript_result =
            transcribe_audio(&stt, &audio_path, params.mime_type.as_deref()).await;
        if cleanup_temp {
            let _ = std::fs::remove_file(&audio_path);
        }
        let transcript = transcript_result?;
        let trimmed_transcript = transcript.trim().to_owned();
        if trimmed_transcript.is_empty() {
            return Err(HarnessError::Memory(MemoryError::InvalidInput(
                "STT returned an empty transcript".to_owned(),
            )));
        }

        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || {
                    let first_line = trimmed_transcript.lines().next().unwrap_or("Voice Note");
                    let snippet = excerpt_text(first_line, 64);
                    format!("Voice: {snippet}")
                },
                ToOwned::to_owned,
            );

        let store = self.resolve_memory_store(params.project_id.as_ref());
        let req = SaveMemoryRequest::new(scope, title, trimmed_transcript.clone())
            .with_kind(MemoryKind::Voice)
            .with_project_id(params.project_id.clone())
            .with_source_thread_id(params.source_thread_id)
            .with_tags(vec!["voice".to_owned()]);
        let entry = store.save(req)?;
        let note = entry.into_note();
        let all_commitments = store.commitments_list(
            params.project_id.as_ref(),
            Some(CommitmentStatus::Open),
            false,
        )?;
        let commitments = all_commitments
            .into_iter()
            .filter(|c| c.note_id == note.id)
            .collect();

        Ok(MemoryVoiceIngestResult {
            note,
            transcript: trimmed_transcript,
            commitments,
        })
    }

    pub(crate) fn distill_compaction_to_memory(&self, thread_id: &ThreadId, summary: &str) {
        if !self.config.distill_on_compaction {
            return;
        }
        let trimmed = summary.trim();
        if trimmed.is_empty() {
            return;
        }
        let project_id = self
            .hierarchy()
            .and_then(|h| h.thread_info(thread_id).ok())
            .map(|info| info.project_id);
        let store = self.memory_store_for_thread(thread_id);
        let scope = if store.project_dir().is_some() {
            MemoryScope::Project
        } else {
            MemoryScope::Global
        };
        let req = SaveMemoryRequest::new(
            scope,
            format!("Session Distill ({thread_id})"),
            trimmed.to_owned(),
        )
        .with_kind(MemoryKind::SessionDistill)
        .with_project_id(project_id)
        .with_source_thread_id(Some(thread_id.clone()))
        .with_tags(vec!["distill".to_owned()]);
        if let Err(err) = store.save(req) {
            warn!(error = %err, thread_id = %thread_id, "failed to save compaction distillation");
        }
    }

    pub(crate) fn pinned_memory_prefix_for_thread(&self, thread_id: &ThreadId) -> Option<String> {
        let store = self.memory_store_for_thread(thread_id);
        match store.pinned_memory_block() {
            Ok(block) if !block.trim().is_empty() => Some(block),
            Ok(_) => None,
            Err(err) => {
                warn!(error = %err, "failed to render pinned memory prefix");
                None
            }
        }
    }
}

fn materialize_audio_input(
    params: &MemoryVoiceIngestParams,
) -> Result<(PathBuf, bool), HarnessError> {
    if let Some(raw_path) = params
        .audio_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let path = PathBuf::from(raw_path);
        if !path.is_file() {
            return Err(HarnessError::Memory(MemoryError::InvalidInput(format!(
                "audio file not found: `{raw_path}`"
            ))));
        }
        let size = std::fs::metadata(&path)?.len();
        if size > u64::try_from(MAX_VOICE_AUDIO_BYTES).unwrap_or(u64::MAX) {
            return Err(HarnessError::Memory(MemoryError::ContentTooLarge {
                size: usize::try_from(size).unwrap_or(usize::MAX),
                max: MAX_VOICE_AUDIO_BYTES,
            }));
        }
        return Ok((path, false));
    }
    if let Some(b64) = params
        .audio_base64
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if b64.len() > (MAX_VOICE_AUDIO_BYTES / 3 + 2) * 4 {
            return Err(HarnessError::Memory(MemoryError::ContentTooLarge {
                size: b64.len(),
                max: MAX_VOICE_AUDIO_BYTES,
            }));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|err| {
                HarnessError::Memory(MemoryError::InvalidInput(format!(
                    "invalid audio_base64 payload: {err}"
                )))
            })?;
        if bytes.len() > MAX_VOICE_AUDIO_BYTES {
            return Err(HarnessError::Memory(MemoryError::ContentTooLarge {
                size: bytes.len(),
                max: MAX_VOICE_AUDIO_BYTES,
            }));
        }
        let ext = match params.mime_type.as_deref() {
            Some(m) if m.contains("wav") => "wav",
            Some(m) if m.contains("mp3") || m.contains("mpeg") => "mp3",
            Some(m) if m.contains("ogg") => "ogg",
            _ => "webm",
        };
        let temp_path =
            std::env::temp_dir().join(format!("darkhorse-voice-{}.{ext}", uuid::Uuid::new_v4()));
        std::fs::write(&temp_path, bytes)?;
        return Ok((temp_path, true));
    }
    Err(HarnessError::Memory(MemoryError::InvalidInput(
        "memory/voice/ingest requires either `audio_path` or `audio_base64`".to_owned(),
    )))
}

async fn transcribe_audio(
    stt: &SttConfig,
    audio_path: &Path,
    mime_type: Option<&str>,
) -> Result<String, HarnessError> {
    if let Some(whisper_bin) = &stt.whisper_cli {
        let out = Command::new(whisper_bin)
            .arg(audio_path)
            .arg("--output_format")
            .arg("txt")
            .output()
            .await
            .map_err(|err| {
                HarnessError::InvalidState(format!(
                    "failed to invoke whisper CLI `{}`: {err}",
                    whisper_bin.display()
                ))
            })?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(HarnessError::InvalidState(format!(
                "whisper CLI exited with {}: {stderr}",
                out.status
            )));
        }
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !stdout.is_empty() {
            return Ok(stdout);
        }
        let txt_path = audio_path.with_extension("txt");
        if txt_path.is_file() {
            let content = std::fs::read_to_string(&txt_path)?;
            let _ = std::fs::remove_file(&txt_path);
            return Ok(content);
        }
        return Err(HarnessError::InvalidState(
            "whisper CLI succeeded but produced no transcript output".to_owned(),
        ));
    }

    if let Some(endpoint) = &stt.endpoint_url {
        let bytes = std::fs::read(audio_path)?;
        let client = reqwest::Client::new();
        let mut req = client
            .post(endpoint)
            .header(
                reqwest::header::CONTENT_TYPE,
                mime_type.unwrap_or("application/octet-stream"),
            )
            .body(bytes);
        if let Some(key) = &stt.api_key {
            req = req.bearer_auth(key);
        }
        if let Some(model) = &stt.model {
            req = req.header("x-stt-model", model);
        }
        let resp = req.send().await.map_err(|err| {
            HarnessError::InvalidState(format!("STT endpoint request failed: {err}"))
        })?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(HarnessError::InvalidState(format!(
                "STT endpoint returned {status}: {body}"
            )));
        }
        let body = resp.text().await.map_err(|err| {
            HarnessError::InvalidState(format!("failed reading STT response: {err}"))
        })?;
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body)
            && let Some(text) = parsed
                .get("text")
                .or_else(|| parsed.get("transcript"))
                .and_then(serde_json::Value::as_str)
        {
            return Ok(text.to_owned());
        }
        return Ok(body);
    }

    Err(HarnessError::Memory(MemoryError::SttNotConfigured(
        "no STT backend configured".to_owned(),
    )))
}

#[derive(serde::Deserialize)]
struct LlmOrganizeClassification {
    note_id: String,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    topic: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn excerpt_text(text: &str, max_bytes: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.len() <= max_bytes {
        return collapsed;
    }
    let mut end = max_bytes;
    while end > 0 && !collapsed.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", collapsed[..end].trim_end())
}

fn extract_json_array(text: &str) -> &str {
    text.find('[')
        .and_then(|start| {
            text.rfind(']')
                .filter(|&end| end > start)
                .map(|end| &text[start..=end])
        })
        .unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::extract_json_array;

    #[test]
    fn json_array_extraction_tolerates_reversed_brackets() {
        assert_eq!(extract_json_array("x [1, 2] y"), "[1, 2]");
        assert_eq!(extract_json_array("] nothing ["), "] nothing [");
        assert_eq!(extract_json_array("no brackets"), "no brackets");
    }
}
