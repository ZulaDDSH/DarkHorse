#![forbid(unsafe_code)]

pub mod board;
pub mod error;
pub mod fs;
pub mod git;
pub mod mcp;
pub mod memory;
pub mod plugins;
pub mod process;
pub mod registry;
pub mod shell;

pub use board::{TaskClaimTool, TaskCreateSubtaskTool, TaskSetPlanTool, TaskSubmitForReviewTool};
pub use error::ToolsError;
pub use fs::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, DEFAULT_MAX_RESULTS, EditFileTool, GlobFilesTool,
    GrepSearchTool, ReadFileTool, WriteFileTool, resolve_workspace_path,
};
pub use git::{
    GitBranchListTool, GitDiffTool, GitStatusTool, GitWorktreeAddTool, GitWorktreeListTool,
};
pub use mcp::{
    DEFAULT_MCP_IDLE_TIMEOUT, MCP_OAUTH_PROVIDER_HEADER, McpCallResult, McpClient, McpContentBlock,
    McpManager, McpToolAdapter, McpToolInfo,
};
pub use memory::{
    DEFAULT_MEMORY_OUTPUT_BYTES, DEFAULT_MEMORY_OUTPUT_LINES, DEFAULT_MEMORY_SEARCH_LIMIT,
    MemoryCommitmentsTool, MemoryDeleteTool, MemoryPinTool, MemoryReadTool, MemorySaveTool,
    MemorySearchTool,
};
pub use plugins::{
    LoadedSkillPack, LoadedSkillPackFile, SkillReadTool, load_enabled_mcp_bundles,
    load_enabled_mcp_bundles_with_env, load_enabled_skill_packs, load_mcp_bundle_config,
    load_skill_packs_from_store, render_skill_pack_prompt_prefix,
};
pub use process::{
    MAX_CONCURRENT_WORKERS, ProcessTreeGuard, acquire_worker_permit, kill_process_tree,
    kill_process_tree_async, kill_tracked_process_trees,
};
pub use registry::{
    register_board_tools, register_builtin_tools, register_builtin_tools_with_backend,
};
pub use shell::{
    ContainerBackend, DEFAULT_SHELL_TIMEOUT_MS, DynamicBackend, ExecutionBackend, LocalBackend,
    ShellExecRequest, ShellExecTool, ShellRawOutput, SshBackend, backend_from_config,
};
