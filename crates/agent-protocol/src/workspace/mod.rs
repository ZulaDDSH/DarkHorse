use serde::{Deserialize, Serialize};

pub const MAX_WORKSPACE_DIFF_FILES: usize = 200;
pub const MAX_DIFF_BYTES_PER_FILE: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum WorkspaceFileStatus {
    Added,
    Copied,
    Conflicted,
    Deleted,
    Modified,
    Renamed,
    Untracked,
    Unknown,
}

impl WorkspaceFileStatus {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Copied => "copied",
            Self::Conflicted => "conflicted",
            Self::Deleted => "deleted",
            Self::Modified | Self::Unknown => "modified",
            Self::Renamed => "renamed",
            Self::Untracked => "untracked",
        }
    }
}

impl std::fmt::Display for WorkspaceFileStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDiffFile {
    pub path: String,
    pub status: WorkspaceFileStatus,
    pub staged: bool,
    pub untracked: bool,
    pub additions: usize,
    pub deletions: usize,
    pub unified_diff: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitStatusParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitStatusResult {
    #[serde(default)]
    pub files: Vec<WorkspaceDiffFile>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitDiffParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitDiffResult {
    #[serde(default)]
    pub files: Vec<WorkspaceDiffFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitAcceptParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitAcceptResult {
    pub message: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitRevertParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub path: String,
    #[serde(default)]
    pub untracked: bool,
    #[serde(default)]
    pub confirmed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitRevertResult {
    pub message: String,
    pub path: String,
    pub untracked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitDiffFileParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_diff_file_round_trip() {
        let file = WorkspaceDiffFile {
            path: "src/lib.rs".to_owned(),
            status: WorkspaceFileStatus::Modified,
            staged: false,
            untracked: false,
            additions: 2,
            deletions: 1,
            unified_diff: "--- a/src/lib.rs\n+++ b/src/lib.rs\n+x\n-y\n".to_owned(),
        };
        let encoded = serde_json::to_value(&file).unwrap_or(serde_json::Value::Null);
        assert_eq!(
            encoded.get("status").and_then(serde_json::Value::as_str),
            Some("modified")
        );
        let decoded: WorkspaceDiffFile =
            serde_json::from_value(encoded).unwrap_or(WorkspaceDiffFile {
                path: String::new(),
                status: WorkspaceFileStatus::Unknown,
                staged: false,
                untracked: false,
                additions: 0,
                deletions: 0,
                unified_diff: String::new(),
            });
        assert_eq!(decoded, file);
    }
}
