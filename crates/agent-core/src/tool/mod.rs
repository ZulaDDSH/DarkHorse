use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_protocol::{ApprovalKind, ThreadId, ToolOutputEnvelope, TurnId};
use async_trait::async_trait;
use serde_json::Value;

use crate::error::CoreError;
use crate::provider::ToolSpec;

#[derive(Debug, Clone)]
pub struct ToolContext {
    pub workspace_dir: PathBuf,
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub timeout: Duration,
    pub model: Option<String>,
}

impl ToolContext {
    pub fn new(workspace_dir: PathBuf, thread_id: ThreadId, turn_id: TurnId) -> Self {
        Self {
            workspace_dir,
            thread_id,
            turn_id,
            timeout: Duration::from_secs(60),
            model: None,
        }
    }
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn input_schema(&self) -> Value;
    fn approval_kind(&self) -> Option<ApprovalKind>;

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError>;
}

#[derive(Default, Clone)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl std::fmt::Debug for ToolRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolRegistry")
            .field("tools", &self.tools.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Option<Arc<dyn Tool>> {
        self.tools.insert(tool.name().to_owned(), tool)
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    pub fn remove(&mut self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.remove(name)
    }

    pub fn names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub fn list_specs(&self) -> Vec<ToolSpec> {
        self.tools
            .values()
            .map(|tool| ToolSpec {
                name: tool.name().to_owned(),
                description: tool.description().to_owned(),
                input_schema: tool.input_schema(),
            })
            .collect()
    }

    pub async fn execute(
        &self,
        name: &str,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let tool = self
            .get(name)
            .ok_or_else(|| CoreError::ToolNotFound(name.to_owned()))?;
        tool.execute(input, ctx).await
    }
}
