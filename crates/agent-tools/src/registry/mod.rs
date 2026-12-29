use std::sync::Arc;

use agent_core::{BoardStore, ToolRegistry};

use crate::board::{
    TaskClaimTool, TaskCreateSubtaskTool, TaskSetPlanTool, TaskSubmitForReviewTool,
};
use crate::fs::{EditFileTool, GlobFilesTool, GrepSearchTool, ReadFileTool, WriteFileTool};
use crate::git::{
    GitBranchListTool, GitDiffTool, GitStatusTool, GitWorktreeAddTool, GitWorktreeListTool,
};
use crate::memory::{
    MemoryCommitmentsTool, MemoryDeleteTool, MemoryPinTool, MemoryReadTool, MemorySaveTool,
    MemorySearchTool,
};
use crate::plugins::SkillReadTool;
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
    registry.register(Arc::new(GitBranchListTool::new()));
    registry.register(Arc::new(GitWorktreeListTool::new()));
    registry.register(Arc::new(GitWorktreeAddTool::new()));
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
    registry.register(Arc::new(SkillReadTool::new()));
    registry.register(Arc::new(TaskClaimTool::new()));
    registry.register(Arc::new(TaskSetPlanTool::new()));
    registry.register(Arc::new(TaskCreateSubtaskTool::new()));
    registry.register(Arc::new(TaskSubmitForReviewTool::new()));
}

pub fn register_board_tools(registry: &mut ToolRegistry, store: Arc<BoardStore>) {
    registry.register(Arc::new(TaskClaimTool::with_store(Arc::clone(&store))));
    registry.register(Arc::new(TaskSetPlanTool::with_store(Arc::clone(&store))));
    registry.register(Arc::new(TaskCreateSubtaskTool::with_store(Arc::clone(
        &store,
    ))));
    registry.register(Arc::new(TaskSubmitForReviewTool::with_store(store)));
}
