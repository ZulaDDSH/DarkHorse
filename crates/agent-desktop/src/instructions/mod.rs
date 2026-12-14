use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

pub const MAX_INSTRUCTION_BYTES: usize = 262_144;

pub fn resolve_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInstructionFile {
    pub id: String,
    pub scope: String,
    pub tool: String,
    pub label: String,
    pub path: String,
    pub exists: bool,
    pub size_bytes: usize,
    pub line_count: usize,
    pub modified_epoch_secs: Option<u64>,
    pub content: String,
}

#[derive(Debug, Clone)]
struct InstructionCandidate {
    id: &'static str,
    scope: &'static str,
    tool: &'static str,
    label: &'static str,
    path: PathBuf,
}

fn build_candidates(
    workspace_root: Option<&Path>,
    home_dir: Option<&Path>,
) -> Vec<InstructionCandidate> {
    let mut list = Vec::new();

    if let Some(root) = workspace_root {
        let project_specs: &[(&str, &str, &str, &str)] = &[
            ("project:agents", "Agents", "AGENTS.md", "AGENTS.md"),
            (
                "project:agents_local",
                "Agents",
                "AGENTS.local.md",
                "AGENTS.local.md",
            ),
            ("project:claude", "Claude", "CLAUDE.md", "CLAUDE.md"),
            (
                "project:claude_local",
                "Claude",
                "CLAUDE.local.md",
                "CLAUDE.local.md",
            ),
            ("project:gemini", "Gemini", "GEMINI.md", "GEMINI.md"),
            ("project:codex", "Codex", "CODEX.md", "CODEX.md"),
            (
                "project:claude_dir",
                "Claude",
                ".claude/CLAUDE.md",
                ".claude/CLAUDE.md",
            ),
            (
                "project:gemini_dir",
                "Gemini",
                ".gemini/GEMINI.md",
                ".gemini/GEMINI.md",
            ),
            (
                "project:cursorrules",
                "Cursor",
                ".cursorrules",
                ".cursorrules",
            ),
            (
                "project:copilot",
                "Copilot",
                ".github/copilot-instructions.md",
                ".github/copilot-instructions.md",
            ),
        ];
        for (id, tool, label, rel) in project_specs {
            list.push(InstructionCandidate {
                id,
                scope: "project",
                tool,
                label,
                path: root.join(rel),
            });
        }
    }

    if let Some(home) = home_dir {
        let global_specs: &[(&str, &str, &str, &[&str])] = &[
            (
                "global:darkhorse",
                "DarkHorse",
                "~/.darkhorse/AGENTS.md",
                &[".darkhorse", "AGENTS.md"],
            ),
            (
                "global:claude",
                "Claude",
                "~/.claude/CLAUDE.md",
                &[".claude", "CLAUDE.md"],
            ),
            (
                "global:gemini",
                "Gemini",
                "~/.gemini/GEMINI.md",
                &[".gemini", "GEMINI.md"],
            ),
            (
                "global:codex",
                "Codex",
                "~/.codex/AGENTS.md",
                &[".codex", "AGENTS.md"],
            ),
            (
                "global:agents",
                "Agents",
                "~/.agents/AGENTS.md",
                &[".agents", "AGENTS.md"],
            ),
        ];
        for (id, tool, label, parts) in global_specs {
            let mut full = home.to_path_buf();
            for part in *parts {
                full.push(part);
            }
            list.push(InstructionCandidate {
                id,
                scope: "global",
                tool,
                label,
                path: full,
            });
        }
    }

    list
}

fn read_candidate(candidate: &InstructionCandidate) -> AgentInstructionFile {
    let exists = candidate.path.is_file();
    let (content, size_bytes, modified_epoch_secs) = if exists {
        let meta = std::fs::metadata(&candidate.path).ok();
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        match std::fs::read(&candidate.path) {
            Ok(bytes) => {
                let total_len = bytes.len();
                let slice = if total_len > MAX_INSTRUCTION_BYTES {
                    &bytes[..MAX_INSTRUCTION_BYTES]
                } else {
                    &bytes[..]
                };
                let text = String::from_utf8_lossy(slice).into_owned();
                (text, total_len, modified)
            }
            Err(_) => (String::new(), 0, modified),
        }
    } else {
        (String::new(), 0, None)
    };

    let line_count = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };

    AgentInstructionFile {
        id: candidate.id.to_owned(),
        scope: candidate.scope.to_owned(),
        tool: candidate.tool.to_owned(),
        label: candidate.label.to_owned(),
        path: candidate.path.display().to_string(),
        exists,
        size_bytes,
        line_count,
        modified_epoch_secs,
        content,
    }
}

pub fn list_instruction_files_at(
    workspace_root: Option<&Path>,
    home_dir: Option<&Path>,
) -> Vec<AgentInstructionFile> {
    build_candidates(workspace_root, home_dir)
        .iter()
        .map(read_candidate)
        .collect()
}

pub fn save_instruction_file_at(
    workspace_root: Option<&Path>,
    home_dir: Option<&Path>,
    id: &str,
    content: &str,
) -> Result<AgentInstructionFile, String> {
    if content.len() > MAX_INSTRUCTION_BYTES {
        return Err(format!(
            "instruction file exceeds maximum size of {MAX_INSTRUCTION_BYTES} bytes"
        ));
    }
    let candidates = build_candidates(workspace_root, home_dir);
    let candidate = candidates
        .iter()
        .find(|c| c.id == id.trim())
        .ok_or_else(|| format!("unknown instruction file id `{id}`"))?;

    if let Some(parent) = candidate.path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create directory `{}`: {err}", parent.display()))?;
    }
    std::fs::write(&candidate.path, content.as_bytes())
        .map_err(|err| format!("failed to write `{}`: {err}", candidate.path.display()))?;

    Ok(read_candidate(candidate))
}

pub fn delete_instruction_file_at(
    workspace_root: Option<&Path>,
    home_dir: Option<&Path>,
    id: &str,
) -> Result<String, String> {
    let candidates = build_candidates(workspace_root, home_dir);
    let candidate = candidates
        .iter()
        .find(|c| c.id == id.trim())
        .ok_or_else(|| format!("unknown instruction file id `{id}`"))?;

    if !candidate.path.is_file() {
        return Ok(format!("{} did not exist", candidate.label));
    }
    std::fs::remove_file(&candidate.path)
        .map_err(|err| format!("failed to delete `{}`: {err}", candidate.path.display()))?;
    Ok(format!("Deleted {}", candidate.label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_saves_project_and_global_instruction_files() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let proj = tmp.path().join("project");
        let home = tmp.path().join("home");
        std::fs::create_dir_all(&proj).expect("create project");
        std::fs::create_dir_all(&home).expect("create home");

        let initial = list_instruction_files_at(Some(&proj), Some(&home));
        assert!(
            initial
                .iter()
                .any(|f| f.id == "project:agents" && !f.exists)
        );
        assert!(initial.iter().any(|f| f.id == "global:claude" && !f.exists));

        let saved_proj = save_instruction_file_at(
            Some(&proj),
            Some(&home),
            "project:agents",
            "# Rules\nKeep code clean.\n",
        )
        .expect("save project agents");
        assert!(saved_proj.exists);
        assert_eq!(saved_proj.line_count, 2);

        let saved_global = save_instruction_file_at(
            Some(&proj),
            Some(&home),
            "global:gemini",
            "# Global Gemini\nBe concise.\n",
        )
        .expect("save global gemini");
        assert!(saved_global.exists);
        assert!(home.join(".gemini").join("GEMINI.md").is_file());

        let del = delete_instruction_file_at(Some(&proj), Some(&home), "global:gemini")
            .expect("delete global gemini");
        assert!(del.contains("Deleted"));
        assert!(!home.join(".gemini").join("GEMINI.md").exists());
    }

    #[test]
    fn rejects_unknown_id_and_oversized_content() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let err = save_instruction_file_at(Some(tmp.path()), None, "../evil.md", "nope");
        assert!(err.is_err());

        let huge = "a".repeat(MAX_INSTRUCTION_BYTES + 1);
        let size_err = save_instruction_file_at(Some(tmp.path()), None, "project:agents", &huge);
        assert!(size_err.is_err());
    }
}
