use std::path::PathBuf;

use agent_protocol::MemoryScope;

use crate::memory::error::MemoryError;
use crate::memory::index::DEFAULT_MAX_SNIPPET_BYTES;
use crate::memory::store::types::{
    DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_PINNED_BLOCK_BYTES, default_global_memory_dir,
    project_memory_dir,
};

#[derive(Debug, Clone)]
pub struct MemoryStore {
    global_dir: PathBuf,
    project_dir: Option<PathBuf>,
    max_content_bytes: usize,
    max_snippet_bytes: usize,
    max_pinned_block_bytes: usize,
}

impl MemoryStore {
    pub fn new(global_dir: PathBuf, project_dir: Option<PathBuf>) -> Self {
        Self {
            global_dir,
            project_dir,
            max_content_bytes: DEFAULT_MAX_CONTENT_BYTES,
            max_snippet_bytes: DEFAULT_MAX_SNIPPET_BYTES,
            max_pinned_block_bytes: DEFAULT_MAX_PINNED_BLOCK_BYTES,
        }
    }

    pub fn for_workspace(workspace_dir: &std::path::Path) -> Self {
        Self::new(
            default_global_memory_dir(),
            Some(project_memory_dir(workspace_dir)),
        )
    }

    pub const fn with_limits(
        mut self,
        max_content_bytes: usize,
        max_snippet_bytes: usize,
        max_pinned_block_bytes: usize,
    ) -> Self {
        self.max_content_bytes = max_content_bytes;
        self.max_snippet_bytes = max_snippet_bytes;
        self.max_pinned_block_bytes = max_pinned_block_bytes;
        self
    }

    pub fn global_dir(&self) -> &std::path::Path {
        &self.global_dir
    }

    pub fn project_dir(&self) -> Option<&std::path::Path> {
        self.project_dir.as_deref()
    }

    pub(crate) fn max_content_bytes(&self) -> usize {
        self.max_content_bytes
    }

    pub(crate) fn max_snippet_bytes(&self) -> usize {
        self.max_snippet_bytes
    }

    pub(crate) fn max_pinned_block_bytes(&self) -> usize {
        self.max_pinned_block_bytes
    }

    pub(crate) fn scope_dir(&self, scope: MemoryScope) -> Result<PathBuf, MemoryError> {
        match scope {
            MemoryScope::Global => Ok(self.global_dir.clone()),
            MemoryScope::Project => self
                .project_dir
                .clone()
                .ok_or(MemoryError::ProjectScopeUnavailable),
            other => Err(MemoryError::InvalidInput(format!(
                "unsupported memory scope `{}`",
                other.as_str()
            ))),
        }
    }

    pub(crate) fn resolve_scopes(
        &self,
        scope: Option<MemoryScope>,
    ) -> Result<Vec<(MemoryScope, PathBuf)>, MemoryError> {
        if let Some(sc) = scope {
            Ok(vec![(sc, self.scope_dir(sc)?)])
        } else {
            let mut out = vec![(MemoryScope::Global, self.global_dir.clone())];
            if let Some(proj) = &self.project_dir {
                out.push((MemoryScope::Project, proj.clone()));
            }
            Ok(out)
        }
    }

    pub(crate) fn resolve_lookup_order(
        &self,
        scope: Option<MemoryScope>,
    ) -> Result<Vec<(MemoryScope, PathBuf)>, MemoryError> {
        if let Some(sc) = scope {
            Ok(vec![(sc, self.scope_dir(sc)?)])
        } else {
            let mut out = Vec::new();
            if let Some(proj) = &self.project_dir {
                out.push((MemoryScope::Project, proj.clone()));
            }
            out.push((MemoryScope::Global, self.global_dir.clone()));
            Ok(out)
        }
    }
}
