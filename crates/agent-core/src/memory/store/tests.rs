use std::fs;

use agent_protocol::MemoryScope;
use tempfile::TempDir;

use crate::memory::error::MemoryError;
use crate::memory::store::scope::MemoryStore;
use crate::memory::store::types::SaveMemoryRequest;

fn test_store() -> (TempDir, TempDir, MemoryStore) {
    let global = TempDir::new().expect("global tempdir");
    let project = TempDir::new().expect("project tempdir");
    let store = MemoryStore::new(
        global.path().to_path_buf(),
        Some(project.path().to_path_buf()),
    );
    (global, project, store)
}

#[test]
fn crud_roundtrip_and_markdown_files_on_disk() {
    let (_g, proj, store) = test_store();

    let saved = store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "Workspace Build Rules",
                "Always run cargo clippy with -D warnings before merge.",
            )
            .with_id("build-rules")
            .with_tags(vec!["rust".to_owned(), "ci".to_owned()])
            .with_pinned(false),
        )
        .expect("save project memory");

    assert_eq!(saved.id, "build-rules");
    assert_eq!(saved.scope, MemoryScope::Project);
    assert!(!saved.pinned);
    assert!(proj.path().join("build-rules.md").exists());
    assert!(proj.path().join("index.sqlite").exists());

    let loaded = store
        .get(MemoryScope::Project, "build-rules")
        .expect("get")
        .expect("exists");
    assert_eq!(loaded.title, "Workspace Build Rules");
    assert_eq!(loaded.tags, vec!["rust", "ci"]);

    let pinned = store
        .set_pinned(Some(MemoryScope::Project), "build-rules", true)
        .expect("pin");
    assert!(pinned.pinned);

    let updated = store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "Workspace Build Rules",
                "Updated content: run fmt, clippy, and test.",
            )
            .with_id("build-rules")
            .with_pinned(true),
        )
        .expect("update");
    assert_eq!(updated.created_at, saved.created_at);
    assert!(updated.updated_at >= saved.updated_at);

    assert!(store.delete(None, "build-rules").expect("delete"));
    assert!(!store.delete(None, "build-rules").expect("delete again"));
    assert!(
        store
            .get(MemoryScope::Project, "build-rules")
            .expect("get after delete")
            .is_none()
    );
}

#[test]
fn fts5_search_and_external_markdown_auto_sync() {
    let (_g, proj, store) = test_store();

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "Preferred Editor",
                "User prefers dark theme and compact tool cards.",
            )
            .with_id("prefs-ui")
            .with_tags(vec!["ui".to_owned(), "theme".to_owned()]),
        )
        .expect("save global");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "SQLite FTS5 Notes",
                "Use porter unicode61 tokenizer for fast full-text memory search.",
            )
            .with_id("fts5-notes")
            .with_tags(vec!["sqlite".to_owned(), "search".to_owned()]),
        )
        .expect("save project");

    let hits = store
        .search("tokenizer full-text", None, 10)
        .expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].entry.id, "fts5-notes");
    assert!(hits[0].score > 0.0);

    let punct_hits = store
        .search("std::io \"unclosed-quote\" /foo/bar", None, 10)
        .expect("punct query");
    assert_eq!(punct_hits.len(), 0);

    let external_md = "---\nid: external-note\ntitle: \"External Hand-Edited Note\"\ntags: [manual, ops]\npinned: false\ncreated_at: 2026-12-12T00:00:00Z\nupdated_at: 2026-12-12T00:00:00Z\n---\n\nDeployment uses blue-green rollout with canary checks.\n";
    fs::write(proj.path().join("external-note.md"), external_md).expect("write external");
    let _ = fs::remove_file(proj.path().join("index.sqlite"));

    let ext_hits = store
        .search("canary rollout", Some(MemoryScope::Project), 5)
        .expect("search external");
    assert_eq!(ext_hits.len(), 1);
    assert_eq!(ext_hits[0].entry.id, "external-note");
}

#[test]
fn pinned_memory_block_is_deterministic_and_excludes_unpinned() {
    let (_g, _p, store) = test_store();

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "Unpinned Scratch",
                "Should never appear in static system prompt prefix.",
            )
            .with_id("z-unpinned")
            .with_pinned(false),
        )
        .expect("save unpinned");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "Project Rule B",
                "No unwrap in non-test code.",
            )
            .with_id("b-rule")
            .with_pinned(true),
        )
        .expect("save b");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "Global Style A",
                "Keep responses concise.",
            )
            .with_id("a-style")
            .with_pinned(true),
        )
        .expect("save a");

    let block_first = store.pinned_memory_block().expect("pinned block 1");
    let block_second = store.pinned_memory_block().expect("pinned block 2");
    assert_eq!(block_first, block_second);
    assert!(block_first.contains("[global] **Global Style A**"));
    assert!(block_first.contains("[project] **Project Rule B**"));
    assert!(!block_first.contains("Unpinned Scratch"));

    let global_pos = block_first.find("[global]").expect("global pos");
    let project_pos = block_first.find("[project]").expect("project pos");
    assert!(global_pos < project_pos);
}

#[test]
fn rejects_invalid_ids_and_oversized_content() {
    let (_g, _p, store) = test_store();

    let bad_id =
        store.save(SaveMemoryRequest::new(MemoryScope::Global, "Bad", "body").with_id("../escape"));
    assert!(matches!(bad_id, Err(MemoryError::InvalidInput(_))));

    let small_store = store.with_limits(16, 16, 64);
    let too_big = small_store.save(SaveMemoryRequest::new(
        MemoryScope::Global,
        "Big",
        "0123456789abcdef0123456789",
    ));
    assert!(matches!(too_big, Err(MemoryError::ContentTooLarge { .. })));
}
