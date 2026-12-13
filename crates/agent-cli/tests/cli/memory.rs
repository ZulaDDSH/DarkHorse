#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use agent_cli::commands::execute_memory;
use agent_cli::{
    Cli, CliPaths, Commands, MemoryAddArgs, MemoryCommands, MemoryDeleteArgs, MemoryListArgs,
    MemoryPinArgs, MemoryScopeArg, MemorySearchArgs,
};
use clap::Parser;
use tempfile::TempDir;

fn run(memory: &MemoryCommands, paths: &CliPaths) -> String {
    let mut out = Vec::new();
    execute_memory(memory, paths, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn run_err(memory: &MemoryCommands, paths: &CliPaths) -> String {
    let mut out = Vec::new();
    execute_memory(memory, paths, &mut out)
        .unwrap_err()
        .to_string()
}

fn add_args(
    workspace: PathBuf,
    scope: MemoryScopeArg,
    id: &str,
    title: &str,
    content: &str,
    tags: Vec<String>,
    pinned: bool,
) -> MemoryAddArgs {
    MemoryAddArgs {
        title: title.to_owned(),
        content: content.to_owned(),
        scope,
        workspace,
        id: Some(id.to_owned()),
        tags,
        pinned,
    }
}

fn list_args(workspace: PathBuf, scope: Option<MemoryScopeArg>) -> MemoryListArgs {
    MemoryListArgs {
        scope,
        workspace,
        tag: None,
        pinned_only: false,
        limit: None,
    }
}

fn pin_args(workspace: PathBuf, scope: Option<MemoryScopeArg>, id: &str) -> MemoryPinArgs {
    MemoryPinArgs {
        id: id.to_owned(),
        scope,
        workspace,
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn memory_global_lifecycle_add_list_search_pin_unpin_delete() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    std::fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();

    let empty = run(
        &MemoryCommands::List(list_args(workspace.clone(), Some(MemoryScopeArg::Global))),
        &paths,
    );
    assert!(empty.contains("No memory entries"), "{empty}");

    let saved = run(
        &MemoryCommands::Add(add_args(
            workspace.clone(),
            MemoryScopeArg::Global,
            "mem-global-1",
            "Global Rust Preference",
            "Prefer strict clippy warnings for rust crates",
            vec!["rust".to_owned(), "lint".to_owned()],
            false,
        )),
        &paths,
    );
    assert!(saved.contains("Saved memory"), "{saved}");
    assert!(saved.contains("mem-global-1"), "{saved}");
    assert!(saved.contains("global"), "{saved}");
    assert!(saved.contains("unpinned"), "{saved}");
    assert!(paths.global_memory_dir().join("mem-global-1.md").is_file());

    let list = run(
        &MemoryCommands::List(list_args(workspace.clone(), Some(MemoryScopeArg::Global))),
        &paths,
    );
    assert!(list.contains("mem-global-1"), "{list}");
    assert!(list.contains("Global Rust Preference"), "{list}");
    assert!(list.contains("global"), "{list}");

    let by_tag = run(
        &MemoryCommands::List(MemoryListArgs {
            scope: Some(MemoryScopeArg::Global),
            workspace: workspace.clone(),
            tag: Some("rust".to_owned()),
            pinned_only: false,
            limit: None,
        }),
        &paths,
    );
    assert!(by_tag.contains("mem-global-1"), "{by_tag}");

    let search = run(
        &MemoryCommands::Search(MemorySearchArgs {
            query: "clippy".to_owned(),
            scope: Some(MemoryScopeArg::Global),
            workspace: workspace.clone(),
            limit: None,
        }),
        &paths,
    );
    assert!(search.contains("mem-global-1"), "{search}");
    assert!(search.contains("Global Rust Preference"), "{search}");

    let pinned = run(
        &MemoryCommands::Pin(pin_args(
            workspace.clone(),
            Some(MemoryScopeArg::Global),
            "mem-global-1",
        )),
        &paths,
    );
    assert!(pinned.contains("mem-global-1"), "{pinned}");
    assert!(pinned.contains("pinned=true"), "{pinned}");
    assert!(pinned.contains("global"), "{pinned}");

    let pinned_only = run(
        &MemoryCommands::List(MemoryListArgs {
            scope: Some(MemoryScopeArg::Global),
            workspace: workspace.clone(),
            tag: None,
            pinned_only: true,
            limit: None,
        }),
        &paths,
    );
    assert!(pinned_only.contains("mem-global-1"), "{pinned_only}");

    let unpinned = run(
        &MemoryCommands::Unpin(pin_args(
            workspace.clone(),
            Some(MemoryScopeArg::Global),
            "mem-global-1",
        )),
        &paths,
    );
    assert!(unpinned.contains("pinned=false"), "{unpinned}");

    let still_listed = run(
        &MemoryCommands::List(list_args(workspace.clone(), Some(MemoryScopeArg::Global))),
        &paths,
    );
    assert!(still_listed.contains("mem-global-1"), "{still_listed}");

    let deleted = run(
        &MemoryCommands::Delete(MemoryDeleteArgs {
            id: "mem-global-1".to_owned(),
            scope: Some(MemoryScopeArg::Global),
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(deleted.contains("Deleted memory"), "{deleted}");
    assert!(deleted.contains("mem-global-1"), "{deleted}");
    assert!(!paths.global_memory_dir().join("mem-global-1.md").exists());

    let gone = run(
        &MemoryCommands::List(list_args(workspace.clone(), Some(MemoryScopeArg::Global))),
        &paths,
    );
    assert!(gone.contains("No memory entries"), "{gone}");
}

#[test]
#[allow(clippy::too_many_lines)]
fn memory_project_scope_isolated_from_global() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    std::fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();

    let saved_global = run(
        &MemoryCommands::Add(add_args(
            workspace.clone(),
            MemoryScopeArg::Global,
            "shared-token",
            "Global Shared",
            "global shared content with needleword",
            vec![],
            true,
        )),
        &paths,
    );
    assert!(saved_global.contains("global"), "{saved_global}");

    let saved_project = run(
        &MemoryCommands::Add(add_args(
            workspace.clone(),
            MemoryScopeArg::Project,
            "shared-token",
            "Project Shared",
            "project shared content with needleword",
            vec!["local".to_owned()],
            false,
        )),
        &paths,
    );
    assert!(saved_project.contains("project"), "{saved_project}");
    assert!(saved_project.contains("unpinned"), "{saved_project}");
    assert!(
        paths
            .project_memory_dir(&workspace)
            .join("shared-token.md")
            .is_file()
    );
    assert!(paths.global_memory_dir().join("shared-token.md").is_file());

    let project_list = run(
        &MemoryCommands::List(list_args(workspace.clone(), Some(MemoryScopeArg::Project))),
        &paths,
    );
    assert!(project_list.contains("Project Shared"), "{project_list}");
    assert!(project_list.contains("project"), "{project_list}");
    assert!(!project_list.contains("Global Shared"), "{project_list}");

    let global_list = run(
        &MemoryCommands::List(list_args(workspace.clone(), Some(MemoryScopeArg::Global))),
        &paths,
    );
    assert!(global_list.contains("Global Shared"), "{global_list}");
    assert!(!global_list.contains("Project Shared"), "{global_list}");

    let project_search = run(
        &MemoryCommands::Search(MemorySearchArgs {
            query: "needleword".to_owned(),
            scope: Some(MemoryScopeArg::Project),
            workspace: workspace.clone(),
            limit: None,
        }),
        &paths,
    );
    assert!(
        project_search.contains("Project Shared"),
        "{project_search}"
    );
    assert!(project_search.contains("project"), "{project_search}");

    let pinned = run(
        &MemoryCommands::Pin(pin_args(
            workspace.clone(),
            Some(MemoryScopeArg::Project),
            "shared-token",
        )),
        &paths,
    );
    assert!(pinned.contains("pinned=true"), "{pinned}");
    assert!(pinned.contains("project"), "{pinned}");

    let unpinned = run(
        &MemoryCommands::Unpin(pin_args(
            workspace.clone(),
            Some(MemoryScopeArg::Project),
            "shared-token",
        )),
        &paths,
    );
    assert!(unpinned.contains("pinned=false"), "{unpinned}");

    let deleted = run(
        &MemoryCommands::Delete(MemoryDeleteArgs {
            id: "shared-token".to_owned(),
            scope: Some(MemoryScopeArg::Project),
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(deleted.contains("Deleted memory"), "{deleted}");
    assert!(
        !paths
            .project_memory_dir(&workspace)
            .join("shared-token.md")
            .exists()
    );
    assert!(paths.global_memory_dir().join("shared-token.md").is_file());

    let global_after = run(
        &MemoryCommands::List(list_args(workspace.clone(), Some(MemoryScopeArg::Global))),
        &paths,
    );
    assert!(global_after.contains("Global Shared"), "{global_after}");
}

#[test]
fn memory_missing_entries_and_search_misses_report_errors() {
    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("ws");
    std::fs::create_dir_all(&workspace).unwrap();
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();

    let search = run(
        &MemoryCommands::Search(MemorySearchArgs {
            query: "absent-token".to_owned(),
            scope: Some(MemoryScopeArg::Global),
            workspace: workspace.clone(),
            limit: None,
        }),
        &paths,
    );
    assert!(search.contains("No memory entries matching"), "{search}");
    assert!(search.contains("absent-token"), "{search}");

    let pin_err = run_err(
        &MemoryCommands::Pin(pin_args(
            workspace.clone(),
            Some(MemoryScopeArg::Global),
            "missing-id",
        )),
        &paths,
    );
    assert!(pin_err.contains("missing-id"), "{pin_err}");

    let delete_err = run_err(
        &MemoryCommands::Delete(MemoryDeleteArgs {
            id: "missing-id".to_owned(),
            scope: Some(MemoryScopeArg::Project),
            workspace: workspace.clone(),
        }),
        &paths,
    );
    assert!(delete_err.contains("missing-id"), "{delete_err}");
    assert!(delete_err.contains("not found"), "{delete_err}");
}

#[test]
#[allow(clippy::too_many_lines)]
fn clap_parses_memory_subcommands_with_scope() {
    let ws = "/tmp/darkhorse-memory-ws";

    let add = Cli::try_parse_from([
        "darkhorse",
        "memory",
        "add",
        "Title One",
        "Body content",
        "--scope",
        "project",
        "--workspace",
        ws,
        "--id",
        "mem-1",
        "--tag",
        "rust,lint",
        "--pinned",
    ])
    .unwrap();
    match add.command {
        Commands::Memory {
            command: MemoryCommands::Add(args),
        } => {
            assert_eq!(args.title, "Title One");
            assert_eq!(args.content, "Body content");
            assert_eq!(args.scope, MemoryScopeArg::Project);
            assert_eq!(args.workspace, PathBuf::from(ws));
            assert_eq!(args.id.as_deref(), Some("mem-1"));
            assert_eq!(args.tags, vec!["rust".to_owned(), "lint".to_owned()]);
            assert!(args.pinned);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let list = Cli::try_parse_from([
        "darkhorse",
        "memory",
        "list",
        "--scope",
        "global",
        "--workspace",
        ws,
        "--tag",
        "rust",
        "--pinned-only",
    ])
    .unwrap();
    match list.command {
        Commands::Memory {
            command: MemoryCommands::List(args),
        } => {
            assert_eq!(args.scope, Some(MemoryScopeArg::Global));
            assert_eq!(args.tag.as_deref(), Some("rust"));
            assert!(args.pinned_only);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let search = Cli::try_parse_from([
        "darkhorse",
        "memory",
        "search",
        "clippy",
        "--scope",
        "project",
        "--workspace",
        ws,
        "--limit",
        "5",
    ])
    .unwrap();
    match search.command {
        Commands::Memory {
            command: MemoryCommands::Search(args),
        } => {
            assert_eq!(args.query, "clippy");
            assert_eq!(args.scope, Some(MemoryScopeArg::Project));
            assert_eq!(args.limit, Some(5));
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let pin = Cli::try_parse_from([
        "darkhorse",
        "memory",
        "pin",
        "mem-1",
        "--scope",
        "global",
        "--workspace",
        ws,
    ])
    .unwrap();
    assert!(matches!(
        pin.command,
        Commands::Memory {
            command: MemoryCommands::Pin(_)
        }
    ));

    let unpin = Cli::try_parse_from([
        "darkhorse",
        "memory",
        "unpin",
        "mem-1",
        "--scope",
        "project",
        "--workspace",
        ws,
    ])
    .unwrap();
    assert!(matches!(
        unpin.command,
        Commands::Memory {
            command: MemoryCommands::Unpin(_)
        }
    ));

    let delete = Cli::try_parse_from([
        "darkhorse",
        "memory",
        "delete",
        "mem-1",
        "--scope",
        "global",
        "--workspace",
        ws,
    ])
    .unwrap();
    match delete.command {
        Commands::Memory {
            command: MemoryCommands::Delete(args),
        } => {
            assert_eq!(args.id, "mem-1");
            assert_eq!(args.scope, Some(MemoryScopeArg::Global));
        }
        other => panic!("unexpected command: {other:?}"),
    }
}
