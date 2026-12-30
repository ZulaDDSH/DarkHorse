use serde::{Deserialize, Serialize};

use super::SessionRecord;
use crate::provider::ChatMessage;

/// A record together with its raw frame ordinal: the 0-based index among the
/// non-empty lines of the JSONL log on disk.
pub type FramedRecord = (u64, SessionRecord);

/// Messages that replace all earlier messages when a thread log is replayed.
/// `source_frames` is parallel to `messages`: each entry is the raw frame of the
/// message record it was taken from, or `None` for a synthetic message such as
/// the compacted summary, which is anchored at the compaction record's frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionRecord {
    pub messages: Vec<ChatMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_frames: Vec<Option<u64>>,
}

/// Replays the newest compaction: newest header, its messages with their source
/// frames, then later records. Logs without a compaction record are returned unchanged.
pub(crate) fn replay_compacted_frames(frames: Vec<FramedRecord>) -> Vec<FramedRecord> {
    let newest = frames
        .iter()
        .rposition(|(_, rec)| matches!(rec, SessionRecord::Compaction(_)));
    let Some(cut) = newest else {
        return frames;
    };
    let header = frames
        .iter()
        .rev()
        .find(|(_, rec)| matches!(rec, SessionRecord::Header(_)))
        .cloned();
    let compaction_frame = frames.get(cut).map_or(0, |(frame, _)| *frame);
    let Some(SessionRecord::Compaction(compaction)) = frames.get(cut).map(|(_, rec)| rec).cloned()
    else {
        return frames;
    };

    let mut view: Vec<FramedRecord> = Vec::new();
    if let Some(header) = header {
        view.push(header);
    }
    for (index, message) in compaction.messages.iter().enumerate() {
        let frame = compaction
            .source_frames
            .get(index)
            .and_then(|source| *source)
            .unwrap_or(compaction_frame);
        view.push((frame, SessionRecord::Message(message.clone())));
    }
    view.extend(
        frames
            .into_iter()
            .skip(cut.saturating_add(1))
            .filter(|(_, rec)| {
                !matches!(rec, SessionRecord::Header(_) | SessionRecord::Compaction(_))
            }),
    );
    view
}

/// Replays the newest compaction for a record list whose positions stand in for raw frames.
pub(crate) fn replay_compacted_view(records: Vec<SessionRecord>) -> Vec<SessionRecord> {
    replay_compacted_frames(
        records
            .into_iter()
            .enumerate()
            .map(|(index, record)| (u64::try_from(index).unwrap_or(u64::MAX), record))
            .collect(),
    )
    .into_iter()
    .map(|(_, record)| record)
    .collect()
}
