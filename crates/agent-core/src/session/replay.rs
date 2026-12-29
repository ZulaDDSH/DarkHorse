use serde::{Deserialize, Serialize};

use super::SessionRecord;
use crate::provider::ChatMessage;

/// Messages that replace all earlier messages when a thread log is replayed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionRecord {
    pub messages: Vec<ChatMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// Replays the newest compaction: newest header, its messages, then later records.
/// Logs without a compaction record are returned unchanged.
pub(crate) fn replay_compacted_view(records: Vec<SessionRecord>) -> Vec<SessionRecord> {
    let newest = records
        .iter()
        .rposition(|rec| matches!(rec, SessionRecord::Compaction(_)));
    let Some(cut) = newest else {
        return records;
    };
    let header = records
        .iter()
        .rev()
        .find(|rec| matches!(rec, SessionRecord::Header(_)))
        .cloned();

    let mut view: Vec<SessionRecord> = header.into_iter().collect();
    if let Some(SessionRecord::Compaction(compaction)) = records.get(cut) {
        view.extend(
            compaction
                .messages
                .iter()
                .cloned()
                .map(SessionRecord::Message),
        );
    }
    view.extend(
        records
            .into_iter()
            .skip(cut.saturating_add(1))
            .filter(|rec| !matches!(rec, SessionRecord::Header(_) | SessionRecord::Compaction(_))),
    );
    view
}
