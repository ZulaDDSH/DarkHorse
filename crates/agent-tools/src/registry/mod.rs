use std::sync::Arc;

use agent_core::ToolRegistry;

use crate::fs::{EditFileTool, GlobFilesTool, GrepSearchTool, ReadFileTool, WriteFileTool};
use crate::git::{GitDiffTool, GitStatusTool};
use crate::memory::{
    MemoryCommitmentsTool, MemoryDeleteTool, MemoryPinTool, MemoryReadTool, MemorySaveTool,
    MemorySearchTool,
};
use crate::shell::{ExecutionBackend, ShellExecTool};

pub fn register_builtin_tools(registry: &mut ToolRegistry) {
    register_builtin_tools_with_backend(registry, None);
}

pub fn register_builtin_tools_with_backend(
    registry: &mut ToolRegistry,
    backend: Option<Arc<dyn ExecutionBackend>>,
) {
    registry.register(Arc::new(ReadFileTool::new()));
    registry.register(Arc::new(WriteFileTool::new()));
    registry.register(Arc::new(EditFileTool::new()));
    registry.register(Arc::new(GlobFilesTool::new()));
    registry.register(Arc::new(GrepSearchTool::new()));
    registry.register(Arc::new(GitStatusTool::new()));
    registry.register(Arc::new(GitDiffTool::new()));
    let shell = match backend {
        Some(b) => ShellExecTool::new().with_backend(b),
        None => ShellExecTool::new(),
    };
    registry.register(Arc::new(shell));
    registry.register(Arc::new(MemorySearchTool::new()));
    registry.register(Arc::new(MemoryReadTool::new()));
    registry.register(Arc::new(MemoryCommitmentsTool::new()));
    registry.register(Arc::new(MemorySaveTool::new()));
    registry.register(Arc::new(MemoryDeleteTool::new()));
    registry.register(Arc::new(MemoryPinTool::new()));
}
