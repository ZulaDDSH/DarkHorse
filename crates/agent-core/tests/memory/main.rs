#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use agent_core::{HierarchyStore, MemoryStore, SaveMemoryRequest};
use agent_protocol::{
    CommitmentAction, CommitmentStatus, MemoryEdgeKind, MemoryKind, MemoryScope, Project,
    ProjectId, Session, ThreadInfo, ThreadRole,
};
use tempfile::TempDir;

fn setup_store() -> (TempDir, TempDir, MemoryStore) {
    let global = TempDir::new().expect("global tempdir");
    let project = TempDir::new().expect("project tempdir");
    let store = MemoryStore::new(
        global.path().to_path_buf(),
        Some(project.path().to_path_buf()),
    );
    (global, project, store)
}

#[test]
fn fts_search_and_clean_sqlite_rebuild() {
    let (_g, proj, store) = setup_store();

    let saved = store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "Prompt Cache Safety",
                "Never inject dynamic memories into static prompt prefix. See [[graph-spec]].",
            )
            .with_id("cache-safety")
            .with_kind(MemoryKind::Decision)
            .with_topic(Some("architecture".to_owned()))
            .with_tags(vec!["cache".to_owned(), "prompt".to_owned()]),
        )
        .expect("save memory");

    assert_eq!(saved.kind, MemoryKind::Decision);
    assert_eq!(saved.topic.as_deref(), Some("architecture"));
    assert_eq!(saved.links, vec!["graph-spec".to_owned()]);

    let db_path = proj.path().join("index.sqlite");
    assert!(db_path.exists());
    std::fs::remove_file(&db_path).expect("remove sqlite index");

    let hits = store
        .search_filtered("prompt prefix", None, None, Some(MemoryKind::Decision), 10)
        .expect("search after rebuild");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].entry.id, "cache-safety");
    assert!(db_path.exists());
}

#[test]
fn graph_snapshot_enriches_projects_edges_and_inbox() {
    let (_g, _p, store) = setup_store();
    let hierarchy_dir = TempDir::new().expect("hierarchy tempdir");
    let hierarchy = HierarchyStore::new(hierarchy_dir.path().to_path_buf());

    let alpha_ws = TempDir::new().expect("alpha ws");
    let project = Project::new(
        "Alpha Engine",
        alpha_ws.path().to_string_lossy().into_owned(),
    );
    hierarchy.create_project(&project).expect("create project");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "Base Protocol Choice",
                "Keep protocol zero-async.",
            )
            .with_id("proto-v1")
            .with_kind(MemoryKind::Decision)
            .with_project_id(Some(project.id.clone()))
            .with_tags(vec!["protocol".to_owned(), "sync".to_owned()]),
        )
        .expect("save v1");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "Revised Protocol Framing",
                "Extends [[proto-v1]] with bounded framing.",
            )
            .with_id("proto-v2")
            .with_kind(MemoryKind::Decision)
            .with_project_id(Some(project.id.clone()))
            .with_supersedes(Some("proto-v1".to_owned()))
            .with_tags(vec!["protocol".to_owned(), "sync".to_owned()]),
        )
        .expect("save v2");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "Unlinked Inbox Thought",
                "Random thought about weekend hiking.",
            )
            .with_id("inbox-1"),
        )
        .expect("save inbox");

    let snapshot = store
        .build_graph(Some(&hierarchy), None)
        .expect("build graph");
    assert_eq!(snapshot.nodes.len(), 3);
    assert!(
        snapshot
            .projects
            .iter()
            .any(|p| p.id == project.id && p.name == "Alpha Engine" && p.note_count == 2)
    );

    let v2_node = snapshot
        .nodes
        .iter()
        .find(|n| n.id == "proto-v2")
        .expect("v2 node");
    assert_eq!(v2_node.project_name.as_deref(), Some("Alpha Engine"));
    assert!(v2_node.link_count >= 2);

    let inbox_node = snapshot
        .nodes
        .iter()
        .find(|n| n.id == "inbox-1")
        .expect("inbox node");
    assert_eq!(inbox_node.link_count, 0);
    assert!(inbox_node.project_id.is_none());

    assert!(snapshot.edges.iter().any(|e| {
        e.src_id == "proto-v2" && e.dst_id == "proto-v1" && e.kind == MemoryEdgeKind::Explicit
    }));
    assert!(snapshot.edges.iter().any(|e| {
        e.src_id == "proto-v2" && e.dst_id == "proto-v1" && e.kind == MemoryEdgeKind::Supersedes
    }));
}

#[test]
fn deterministic_organize_dry_run_apply_and_undo() {
    let (_g, _p, store) = setup_store();
    let hierarchy_dir = TempDir::new().expect("hierarchy tempdir");
    let hierarchy = HierarchyStore::new(hierarchy_dir.path().to_path_buf());

    let ws = TempDir::new().expect("ws");
    let project = Project::new("DarkHorse", ws.path().to_string_lossy().into_owned());
    hierarchy.create_project(&project).expect("create project");
    let session = Session::new(project.id.clone(), "Second Brain");
    hierarchy.create_session(&session).expect("create session");
    let thread = ThreadInfo::new(
        project.id.clone(),
        session.id.clone(),
        ThreadRole::Master,
        "Memory work",
    );
    let thread_id = thread.id.clone();
    hierarchy.create_thread(&thread).expect("create thread");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "SQLite FTS5 Index Plan",
                "Use SQLite FTS5 for fast memory search in DarkHorse.",
            )
            .with_id("note-from-thread")
            .with_source_thread_id(Some(thread_id)),
        )
        .expect("save thread note");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "Canvas Graph Layout",
                "DarkHorse constellation canvas renders 60fps.",
            )
            .with_id("note-mention"),
        )
        .expect("save mention note");

    let suggestions = store
        .organize_plan(Some(&hierarchy), None)
        .expect("plan organization");
    assert_eq!(suggestions.len(), 2);

    let thread_sugg = suggestions
        .iter()
        .find(|s| s.note_id == "note-from-thread")
        .expect("thread suggestion");
    assert_eq!(thread_sugg.suggested_project_id, Some(project.id.clone()));
    assert_eq!(thread_sugg.suggested_topic.as_deref(), Some("memory"));

    let mention_sugg = suggestions
        .iter()
        .find(|s| s.note_id == "note-mention")
        .expect("mention suggestion");
    assert_eq!(mention_sugg.suggested_project_id, Some(project.id.clone()));

    let rollback = store
        .organize_apply(&suggestions)
        .expect("apply suggestions");
    assert_eq!(rollback.affected_notes, 2);

    let after = store
        .get(MemoryScope::Global, "note-from-thread")
        .expect("get after")
        .expect("exists");
    assert_eq!(after.project_id, Some(project.id));

    let undone = store
        .organize_undo(&rollback.snapshot_id)
        .expect("undo organize");
    assert_eq!(undone, 2);

    let reverted = store
        .get(MemoryScope::Global, "note-from-thread")
        .expect("get reverted")
        .expect("exists");
    assert!(reverted.project_id.is_none());
}

#[test]
fn commitment_extraction_dedup_and_lifecycle() {
    let (_g, _p, store) = setup_store();
    let pid = ProjectId::new("proj-commit");

    store
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "Release Checklist",
                "- [ ] Benchmark canvas at 5000 nodes by 2026-12-20\nTODO: Verify clippy passes\nI will follow up with QA tomorrow\n- [ ] Benchmark canvas at 5000 nodes by 2026-12-20",
            )
            .with_id("release-check")
            .with_project_id(Some(pid.clone())),
        )
        .expect("save checklist");

    let open = store
        .commitments_list(Some(&pid), Some(CommitmentStatus::Open), false)
        .expect("list open");
    assert_eq!(open.len(), 3);

    let first_id = open[0].id.clone();
    let second_id = open[1].id.clone();

    let done = store
        .commitments_update(&first_id, CommitmentAction::Done, 3)
        .expect("mark done");
    assert_eq!(done.status, CommitmentStatus::Done);

    let snoozed = store
        .commitments_update(&second_id, CommitmentAction::Snooze, 3)
        .expect("snooze");
    assert_eq!(snoozed.status, CommitmentStatus::Snoozed);
    assert!(snoozed.snoozed_until.is_some());

    let remaining_open = store
        .commitments_list(Some(&pid), None, false)
        .expect("list remaining");
    assert_eq!(remaining_open.len(), 1);

    let with_snoozed = store
        .commitments_list(Some(&pid), None, true)
        .expect("list with snoozed");
    assert_eq!(with_snoozed.len(), 2);

    let read_records = store
        .read_by_ids(&["release-check".to_owned()])
        .expect("read_by_ids");
    assert_eq!(read_records.len(), 1);
    assert_eq!(read_records[0].note.id, "release-check");
}
