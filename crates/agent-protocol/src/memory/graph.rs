use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ids::ProjectId;
use crate::memory::types::MemoryKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MemoryEdgeKind {
    Explicit,
    Semantic,
    SameProject,
    Supersedes,
}

impl MemoryEdgeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Semantic => "semantic",
            Self::SameProject => "same_project",
            Self::Supersedes => "supersedes",
        }
    }

    pub fn parse_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "explicit" => Some(Self::Explicit),
            "semantic" => Some(Self::Semantic),
            "same_project" => Some(Self::SameProject),
            "supersedes" => Some(Self::Supersedes),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEdge {
    pub src_id: String,
    pub dst_id: String,
    pub kind: MemoryEdgeKind,
    pub weight: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CommitmentStatus {
    #[default]
    Open,
    Done,
    Snoozed,
    Dismissed,
}

impl CommitmentStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Done => "done",
            Self::Snoozed => "snoozed",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "open" => Some(Self::Open),
            "done" => Some(Self::Done),
            "snoozed" => Some(Self::Snoozed),
            "dismissed" => Some(Self::Dismissed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CommitmentAction {
    Done,
    Snooze,
    Dismiss,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commitment {
    pub id: String,
    pub note_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_at: Option<DateTime<Utc>>,
    pub status: CommitmentStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_nudged_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(default)]
    pub kind: MemoryKind,
    pub created_at: DateTime<Utc>,
    pub link_count: usize,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphProject {
    pub id: ProjectId,
    pub name: String,
    pub note_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphSnapshot {
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<MemoryEdge>,
    #[serde(default)]
    pub projects: Vec<GraphProject>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganizeSuggestion {
    pub note_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_project_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_topic: Option<String>,
    #[serde(default)]
    pub suggested_links: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_supersedes: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganizeRollbackSnapshot {
    pub snapshot_id: String,
    pub created_at: DateTime<Utc>,
    pub affected_notes: usize,
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn graph_snapshot_and_commitment_round_trip() {
        let now = Utc::now();
        let pid = ProjectId::new("proj-alpha");
        let snapshot = GraphSnapshot {
            nodes: vec![GraphNode {
                id: "note-1".to_owned(),
                title: "Architecture decision".to_owned(),
                project_id: Some(pid.clone()),
                project_name: Some("Alpha".to_owned()),
                topic: Some("runtime".to_owned()),
                kind: MemoryKind::Decision,
                created_at: now,
                link_count: 1,
                pinned: false,
            }],
            edges: vec![MemoryEdge {
                src_id: "note-1".to_owned(),
                dst_id: "note-2".to_owned(),
                kind: MemoryEdgeKind::Supersedes,
                weight: 1.0,
            }],
            projects: vec![GraphProject {
                id: pid.clone(),
                name: "Alpha".to_owned(),
                note_count: 1,
            }],
        };
        let encoded = serde_json::to_string(&snapshot).expect("serialize snapshot");
        let decoded: GraphSnapshot = serde_json::from_str(&encoded).expect("deserialize snapshot");
        assert_eq!(decoded, snapshot);

        let commitment = Commitment {
            id: "cmt-1".to_owned(),
            note_id: "note-1".to_owned(),
            project_id: Some(pid),
            text: "Follow up on benchmark".to_owned(),
            due_at: Some(now),
            status: CommitmentStatus::Open,
            snoozed_until: None,
            last_nudged_at: None,
        };
        let c_json = serde_json::to_string(&commitment).expect("serialize commitment");
        let c_decoded: Commitment = serde_json::from_str(&c_json).expect("deserialize commitment");
        assert_eq!(c_decoded, commitment);
    }
}
