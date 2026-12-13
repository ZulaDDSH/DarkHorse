use agent_core::{CoreError, Tool};
use agent_protocol::ApprovalKind;
use agent_tools::{EditFileTool, GlobFilesTool, GrepSearchTool, ReadFileTool, WriteFileTool};
use serde_json::json;
use tempfile::TempDir;

use crate::common::make_ctx;

#[tokio::test]
async fn fs_write_read_line_range_and_truncation() {
    let tmp = TempDir::new().unwrap();
    let ctx = make_ctx(tmp.path());

    let writer = WriteFileTool::new();
    assert_eq!(writer.approval_kind(), Some(ApprovalKind::FileWrite));

    let body = (1..=30)
        .map(|i| format!("line-{i:02}: hello world"))
        .collect::<Vec<_>>()
        .join("\n");

    let write_env = writer
        .execute(
            json!({ "path": "nested/sample.txt", "content": body }),
            &ctx,
        )
        .await
        .unwrap();
    assert_eq!(write_env.exit_code, Some(0));
    assert!(write_env.stdout.contains("nested/sample.txt"));

    let reader = ReadFileTool::new();
    assert_eq!(reader.approval_kind(), None);

    let range_env = reader
        .execute(
            json!({ "path": "nested/sample.txt", "start_line": 5, "end_line": 7 }),
            &ctx,
        )
        .await
        .unwrap();
    assert_eq!(
        range_env.stdout,
        "line-05: hello world\nline-06: hello world\nline-07: hello world"
    );
    assert!(!range_env.truncated);

    let trunc_env = reader
        .execute(
            json!({ "path": "nested/sample.txt", "max_lines": 6, "max_bytes": 200 }),
            &ctx,
        )
        .await
        .unwrap();
    assert!(trunc_env.truncated);
    assert!(trunc_env.stdout.contains("omitted"));

    let escape_err = reader
        .execute(json!({ "path": "../outside.txt" }), &ctx)
        .await
        .unwrap_err();
    assert!(matches!(escape_err, CoreError::ToolExecution { .. }));
}

#[tokio::test]
async fn fs_edit_file_handles_single_missing_and_ambiguous_matches() {
    let tmp = TempDir::new().unwrap();
    let ctx = make_ctx(tmp.path());

    let writer = WriteFileTool::new();
    writer
        .execute(
            json!({ "path": "doc.txt", "content": "alpha\nbeta\nalpha\ngamma\n" }),
            &ctx,
        )
        .await
        .unwrap();

    let editor = EditFileTool::new();
    assert_eq!(editor.approval_kind(), Some(ApprovalKind::FileWrite));

    let missing = editor
        .execute(
            json!({ "path": "doc.txt", "old_text": "delta", "new_text": "DELTA" }),
            &ctx,
        )
        .await
        .unwrap_err();
    assert!(missing.to_string().contains("not found"));

    let ambiguous = editor
        .execute(
            json!({ "path": "doc.txt", "old_text": "alpha", "new_text": "ALPHA" }),
            &ctx,
        )
        .await
        .unwrap_err();
    assert!(ambiguous.to_string().contains("matched 2 times"));

    let single = editor
        .execute(
            json!({ "path": "doc.txt", "old_text": "beta", "new_text": "BETA" }),
            &ctx,
        )
        .await
        .unwrap();
    assert!(single.stdout.contains("replaced 1"));

    let all = editor
        .execute(
            json!({
                "path": "doc.txt",
                "old_text": "alpha",
                "new_text": "ALPHA",
                "replace_all": true
            }),
            &ctx,
        )
        .await
        .unwrap();
    assert!(all.stdout.contains("replaced 2"));

    let final_text = std::fs::read_to_string(tmp.path().join("doc.txt")).unwrap();
    assert_eq!(final_text, "ALPHA\nBETA\nALPHA\ngamma\n");
}

#[tokio::test]
async fn fs_glob_and_grep_respect_gitignore_and_bounds() {
    let tmp = TempDir::new().unwrap();
    let ctx = make_ctx(tmp.path());

    std::fs::write(tmp.path().join(".gitignore"), "ignored_dir/\n*.log\n").unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::create_dir_all(tmp.path().join("ignored_dir")).unwrap();

    std::fs::write(
        tmp.path().join("src/main.rs"),
        "fn main() {\n    let needle = 42;\n}\n",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("src/lib.rs"),
        "pub fn helper() -> &'static str { \"needle\" }\n",
    )
    .unwrap();
    std::fs::write(tmp.path().join("debug.log"), "needle in ignored log\n").unwrap();
    std::fs::write(
        tmp.path().join("ignored_dir/secret.rs"),
        "const SECRET: &str = \"needle\";\n",
    )
    .unwrap();

    let glob = GlobFilesTool::new();
    let glob_env = glob
        .execute(json!({ "pattern": "**/*.rs" }), &ctx)
        .await
        .unwrap();
    assert!(glob_env.stdout.contains("src/main.rs"));
    assert!(glob_env.stdout.contains("src/lib.rs"));
    assert!(!glob_env.stdout.contains("ignored_dir/secret.rs"));

    let bounded_glob = glob
        .execute(json!({ "pattern": "**/*.rs", "max_results": 1 }), &ctx)
        .await
        .unwrap();
    assert!(bounded_glob.truncated);
    assert_eq!(bounded_glob.stdout.lines().count(), 1);

    let grep = GrepSearchTool::new();
    let grep_env = grep
        .execute(json!({ "pattern": "needle" }), &ctx)
        .await
        .unwrap();
    assert!(grep_env.stdout.contains("src/main.rs:2:"));
    assert!(grep_env.stdout.contains("src/lib.rs:1:"));
    assert!(!grep_env.stdout.contains("debug.log"));
    assert!(!grep_env.stdout.contains("secret.rs"));
}
