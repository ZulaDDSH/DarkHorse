use agent_protocol::methods::names;
use agent_protocol::{
    MemoryDeleteParams, MemoryDeleteResult, MemoryEntry, MemoryListParams, MemoryListResult,
    MemoryPinParams, MemoryPinResult, MemorySaveParams, MemorySaveResult, MemoryScope,
    MemorySearchHit, MemorySearchParams, MemorySearchResult, ProjectId,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn round_trip<T>(value: &T) -> Result<T, Box<dyn std::error::Error>>
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value)?;
    let decoded: T = serde_json::from_str(&json)?;
    assert_eq!(&decoded, value);
    Ok(decoded)
}

#[test]
fn memory_types_and_rpc_contracts_round_trip() -> TestResult {
    assert_eq!(names::MEMORY_LIST, "memory/list");
    assert_eq!(names::MEMORY_SEARCH, "memory/search");
    assert_eq!(names::MEMORY_SAVE, "memory/save");
    assert_eq!(names::MEMORY_DELETE, "memory/delete");
    assert_eq!(names::MEMORY_PIN, "memory/pin");

    let project_id = ProjectId::new_v4();
    let entry = MemoryEntry::new(
        MemoryScope::Project,
        "Architecture note",
        "Keep agent-protocol zero-async.",
    )
    .with_tags(["protocol".to_owned()])
    .with_pinned(true);

    round_trip(&MemoryListParams {
        scope: Some(MemoryScope::Project),
        project_id: Some(project_id.clone()),
        tag: Some("protocol".to_owned()),
        pinned_only: true,
        limit: Some(25),
    })?;
    round_trip(&MemoryListResult {
        entries: vec![entry.clone()],
    })?;
    round_trip(&MemorySearchParams {
        query: "zero-async".to_owned(),
        scope: Some(MemoryScope::Global),
        project_id: None,
        limit: Some(10),
    })?;
    round_trip(&MemorySearchResult {
        hits: vec![MemorySearchHit {
            entry: entry.clone(),
            score: 0.95,
            snippet: "Keep agent-protocol zero-async.".to_owned(),
        }],
    })?;
    round_trip(&MemorySaveParams {
        id: Some(entry.id.clone()),
        scope: MemoryScope::Project,
        project_id: Some(project_id.clone()),
        title: entry.title.clone(),
        content: entry.content.clone(),
        tags: entry.tags.clone(),
        pinned: true,
    })?;
    round_trip(&MemorySaveResult {
        entry: entry.clone(),
    })?;
    round_trip(&MemoryDeleteParams {
        id: entry.id.clone(),
        scope: Some(MemoryScope::Project),
        project_id: Some(project_id.clone()),
    })?;
    round_trip(&MemoryDeleteResult { deleted: true })?;
    round_trip(&MemoryPinParams {
        id: entry.id.clone(),
        pinned: false,
        scope: Some(MemoryScope::Project),
        project_id: Some(project_id),
    })?;
    round_trip(&MemoryPinResult { entry })?;

    Ok(())
}
