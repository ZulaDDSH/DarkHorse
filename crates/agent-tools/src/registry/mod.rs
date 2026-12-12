use std::sync::Arc;

use agent_core::ToolRegistry;

use crate::fs::{EditFileTool, GlobFilesTool, GrepSearchTool, ReadFileTool, WriteFileTool};
use crate::git::{GitDiffTool, GitStatusTool};
use crate::shell::ShellExecTool;

pub fn register_builtin_tools(registry: &mut ToolRegistry) {
    registry.register(Arc::new(ReadFileTool::new()));
    registry.register(Arc::new(WriteFileTool::new()));
    registry.register(Arc::new(EditFileTool::new()));
    registry.register(Arc::new(GlobFilesTool::new()));
    registry.register(Arc::new(GrepSearchTool::new()));
    registry.register(Arc::new(GitStatusTool::new()));
    registry.register(Arc::new(GitDiffTool::new()));
    registry.register(Arc::new(ShellExecTool::new()));
}
