use std::path::Path;

use agent_core::{DEFAULT_MAX_SEARCH_RESULTS, MemoryStore, SaveMemoryRequest, project_memory_dir};
use agent_protocol::{
    MemoryDeleteParams, MemoryDeleteResult, MemoryListParams, MemoryListResult, MemoryPinParams,
    MemoryPinResult, MemorySaveParams, MemorySaveResult, MemoryScope, MemorySearchParams,
    MemorySearchResult, ProjectId, ThreadId,
};
use tracing::warn;

use crate::error::HarnessError;
use crate::policy::PolicyDecision;
use crate::runtime::HarnessRuntime;

impl HarnessRuntime {
    pub(crate) fn resolve_memory_store(
        &self,
        project_id: Option<&ProjectId>,
    ) -> Result<MemoryStore, HarnessError> {
        let Some(pid) = project_id else {
            return Ok(self.memory.clone());
        };
        let Some(hierarchy) = self.hierarchy() else {
            return Err(HarnessError::InvalidState(format!(
                "cannot resolve memory store for project `{pid}` because the hierarchy store is not configured"
            )));
        };
        match hierarchy.store().load_project(pid) {
            Ok(project) => Ok(MemoryStore::new(
                self.memory.global_dir().to_path_buf(),
                Some(project_memory_dir(Path::new(&project.workspace_root))),
            )),
            Err(err) => Err(HarnessError::Core(err)),
        }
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

    pub fn memory_list(&self, params: &MemoryListParams) -> Result<MemoryListResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref())?;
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
        let store = self.resolve_memory_store(params.project_id.as_ref())?;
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
            &serde_json::json!({
                "id": params.id,
                "scope": params.scope.as_str(),
                "title": params.title,
                "project_id": params.project_id.as_ref().map(ToString::to_string),
            }),
        )?;
        let store = self.resolve_memory_store(params.project_id.as_ref())?;
        let mut req = SaveMemoryRequest::new(params.scope, params.title, params.content)
            .with_tags(params.tags)
            .with_pinned(params.pinned);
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
        let store = self.resolve_memory_store(params.project_id.as_ref())?;
        let scope = Self::effective_scope(&store, params.scope, &params.id);
        self.ensure_memory_write_allowed(
            "memory_delete",
            scope,
            &serde_json::json!({
                "id": params.id,
                "scope": scope.as_str(),
                "project_id": params.project_id.as_ref().map(ToString::to_string),
            }),
        )?;
        let deleted = store.delete(params.scope, &params.id)?;
        Ok(MemoryDeleteResult { deleted })
    }

    pub fn memory_pin(&self, params: &MemoryPinParams) -> Result<MemoryPinResult, HarnessError> {
        let store = self.resolve_memory_store(params.project_id.as_ref())?;
        let scope = Self::effective_scope(&store, params.scope, &params.id);
        self.ensure_memory_write_allowed(
            "memory_pin",
            scope,
            &serde_json::json!({
                "id": params.id,
                "pinned": params.pinned,
                "scope": scope.as_str(),
                "project_id": params.project_id.as_ref().map(ToString::to_string),
            }),
        )?;
        let entry = store.set_pinned(params.scope, &params.id, params.pinned)?;
        Ok(MemoryPinResult { entry })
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
