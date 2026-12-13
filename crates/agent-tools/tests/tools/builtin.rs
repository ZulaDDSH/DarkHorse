use agent_core::ToolRegistry;
use agent_tools::register_builtin_tools;

#[test]
fn register_builtin_tools_populates_registry() {
    let mut registry = ToolRegistry::new();
    register_builtin_tools(&mut registry);

    let names = registry.names();
    for expected in [
        "read_file",
        "write_file",
        "edit_file",
        "glob_files",
        "grep_search",
        "git_status",
        "git_diff",
        "shell_exec",
        "memory_search",
        "memory_save",
        "memory_delete",
        "memory_pin",
    ] {
        assert!(
            names.contains(&expected.to_owned()),
            "missing built-in tool: {expected}"
        );
    }
    assert_eq!(registry.len(), 12);
}
