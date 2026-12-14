use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;
use crate::ids::{CardId, ProjectId, ThreadId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BoardColumn {
    Pending,
    Auto,
    InProgress,
    InTesting,
    Completed,
}

impl BoardColumn {
    pub const ALL: [Self; 5] = [
        Self::Pending,
        Self::Auto,
        Self::InProgress,
        Self::InTesting,
        Self::Completed,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Auto => "auto",
            Self::InProgress => "in_progress",
            Self::InTesting => "in_testing",
            Self::Completed => "completed",
        }
    }
}

impl fmt::Display for BoardColumn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BoardColumn {
    type Err = ProtocolError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pending" => Ok(Self::Pending),
            "auto" => Ok(Self::Auto),
            "in_progress" | "inprogress" => Ok(Self::InProgress),
            "in_testing" | "intesting" => Ok(Self::InTesting),
            "completed" | "done" => Ok(Self::Completed),
            other => Err(ProtocolError::InvalidValue(format!(
                "unknown board column `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationGateResult {
    pub label: String,
    pub passed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImplementationSummary {
    pub summary: String,
    #[serde(default)]
    pub files_touched: Vec<String>,
    #[serde(default)]
    pub verification_results: Vec<VerificationGateResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardCard {
    pub id: CardId,
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_card_id: Option<CardId>,
    pub title: String,
    pub description: String,
    pub column: BoardColumn,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implementation_summary: Option<ImplementationSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_diff: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl BoardCard {
    pub fn new(
        project_id: ProjectId,
        title: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: CardId::new_v4(),
            project_id,
            parent_card_id: None,
            title: title.into(),
            description: description.into(),
            column: BoardColumn::Pending,
            plan: None,
            implementation_summary: None,
            assigned_thread_id: None,
            worktree_branch: None,
            worktree_diff: None,
            rejection_reason: None,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn new_subtask(
        project_id: ProjectId,
        parent_card_id: CardId,
        title: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        let mut card = Self::new(project_id, title, description);
        card.parent_card_id = Some(parent_card_id);
        card
    }

    pub fn with_column(mut self, column: BoardColumn) -> Self {
        self.column = column;
        self
    }
}
