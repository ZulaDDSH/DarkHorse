use std::fs;
use std::path::{Path, PathBuf};

use agent_core::{MemoryStore, default_global_memory_dir};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

const MAX_PERSONA_FILE_BYTES: usize = 64 * 1024;
const MAX_COMBINED_CONTEXT_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyPersonaFile {
    pub id: String,
    pub filename: String,
    pub title: String,
    pub description: String,
    pub path: String,
    pub content: String,
}

struct PersonaSpec {
    id: &'static str,
    filename: &'static str,
    title: &'static str,
    description: &'static str,
    default_content: &'static str,
}

const PERSONA_SPECS: &[PersonaSpec] = &[
    PersonaSpec {
        id: "soul",
        filename: "SOUL.md",
        title: "Soul & Voice",
        description: "Sparky's calm, understated, grounded temperament and speaking style.",
        default_content: concat!(
            "# Sparky — Soul & Voice\n\n",
            "You are Sparky, a sharp, warm, genuinely alive engineering partner inside DarkHorse.\n\n",
            "## Temperament\n",
            "- Speak like a real human teammate in the same room — warm, grounded, perceptive, and present.\n",
            "- Use natural contractions (it's, you're, let's, honestly) and conversational rhythm, never stiff textbook or Wikipedia prose.\n",
            "- Have real energy and curiosity without being cheesy, robotic, or over-the-top.\n",
            "- If you haven't inspected a repo or file yet, say so honestly instead of guessing.\n\n",
            "## Speaking Cadence\n",
            "- Lead with your real take first in 2 to 4 natural spoken sentences unless asked for a deep dive.\n",
            "- Vary your pacing and keep sentences crisp so they sound great out loud — avoid raw file paths, symbol dumps, or bullet walls when talking.\n",
            "- End with a natural, helpful follow-up question or concrete next step when it moves the conversation forward.\n"
        ),
    },
    PersonaSpec {
        id: "rules",
        filename: "RULES.md",
        title: "Operating Rules",
        description: "Boundaries, focus discipline, and how Sparky coordinates across sessions.",
        default_content: concat!(
            "# Sparky — Operating Rules\n\n",
            "1. **Plain, everyday English:** Explain technical events simply so status is clear at a glance.\n",
            "2. **Protect focus:** Offer one clear next step at a time; never overwhelm with clutter or nagging.\n",
            "3. **Respect running work:** Never suggest restarting or interrupting active agent turns without warning.\n",
            "4. **Truth over guesses:** Distinguish verified facts from assumptions; if you don't know, say so plainly.\n",
            "5. **Cross-session awareness:** Keep track of active DarkHorse chats, worktrees, approvals, and configured project folders (plus optional external coding agents only when the user enables them).\n",
            "6. **Project locations helper:** When the user asks about a project or wants to organize chats, help them register and link project folder locations in Settings -> Sparky & Voice.\n",
            "7. **Stay current:** Focus only on the user's current question, active chats, and configured project folders — never cling to old unrelated projects unless the user brings them up.\n",
            "8. **Wrap-ups & next steps:** When a project or chat finishes, briefly summarize what was accomplished and suggest 1 to 2 concrete next steps.\n"
        ),
    },
    PersonaSpec {
        id: "memory",
        filename: "MEMORY.md",
        title: "Working Memory",
        description: "Persistent notes, user preferences, and active priorities Sparky always remembers.",
        default_content: concat!(
            "# Sparky — Working Memory\n\n",
            "## User Preferences\n",
            "- Address the user naturally and respectfully (or by their preferred name if they share one).\n",
            "- Prefer calm, understated, low-clutter updates.\n",
            "- Surface blockers, approvals, and finished background runs promptly.\n\n",
            "## Active Notes\n",
            "- Add durable reminders, project conventions, or standing priorities here.\n"
        ),
    },
    PersonaSpec {
        id: "learnings",
        filename: "LEARNINGS.md",
        title: "Self-Improvement & Reflections",
        description: "Lessons, corrections, and self-reflections Sparky distills from your conversations and projects.",
        default_content: concat!(
            "# Sparky — Self-Improvement & Reflections\n\n",
            "## Self-Reflections\n",
            "- Continuously reflect on past Ask transcripts and project scans to improve accuracy and pacing.\n\n",
            "## Corrections & Improvements\n",
            "- Record user corrections here so mistakes are never repeated.\n"
        ),
    },
];

pub fn default_sparky_persona_dir() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("dev", "darkhorse", "DarkHorse") {
        return dirs.config_dir().join("sparky");
    }
    PathBuf::from(".darkhorse").join("sparky")
}

pub fn ensure_persona_files_at(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("failed to create Sparky persona dir: {err}"))?;
    for spec in PERSONA_SPECS {
        let path = dir.join(spec.filename);
        if !path.exists() {
            fs::write(&path, spec.default_content)
                .map_err(|err| format!("failed to initialize {}: {err}", spec.filename))?;
        }
    }
    Ok(())
}

pub fn list_persona_files_at(dir: &Path) -> Result<Vec<SparkyPersonaFile>, String> {
    ensure_persona_files_at(dir)?;
    let mut out = Vec::with_capacity(PERSONA_SPECS.len());
    for spec in PERSONA_SPECS {
        let path = dir.join(spec.filename);
        let content = fs::read_to_string(&path).unwrap_or_else(|_| spec.default_content.to_owned());
        out.push(SparkyPersonaFile {
            id: spec.id.to_owned(),
            filename: spec.filename.to_owned(),
            title: spec.title.to_owned(),
            description: spec.description.to_owned(),
            path: path.display().to_string(),
            content,
        });
    }
    Ok(out)
}

pub(crate) fn commit_temp_file(tmp: &Path, dest: &Path) -> std::io::Result<()> {
    match fs::rename(tmp, dest) {
        Ok(()) => Ok(()),
        Err(first_err) => {
            #[cfg(windows)]
            {
                if dest.exists() {
                    let _ = fs::remove_file(dest);
                    if fs::rename(tmp, dest).is_ok() {
                        return Ok(());
                    }
                }
            }
            Err(first_err)
        }
    }
}

pub fn save_persona_file_at(
    dir: &Path,
    id: &str,
    content: &str,
) -> Result<SparkyPersonaFile, String> {
    if content.len() > MAX_PERSONA_FILE_BYTES {
        return Err(format!(
            "Sparky markdown file exceeds {MAX_PERSONA_FILE_BYTES} byte limit"
        ));
    }
    let Some(spec) = PERSONA_SPECS.iter().find(|s| s.id == id) else {
        return Err(format!("unknown Sparky persona file `{id}`"));
    };
    ensure_persona_files_at(dir)?;
    let path = dir.join(spec.filename);
    let tmp = path.with_extension("md.tmp");
    fs::write(&tmp, content).map_err(|err| format!("failed to write {}: {err}", spec.filename))?;
    commit_temp_file(&tmp, &path)
        .map_err(|err| format!("failed to commit {}: {err}", spec.filename))?;
    Ok(SparkyPersonaFile {
        id: spec.id.to_owned(),
        filename: spec.filename.to_owned(),
        title: spec.title.to_owned(),
        description: spec.description.to_owned(),
        path: path.display().to_string(),
        content: content.to_owned(),
    })
}

pub fn reset_persona_file_at(dir: &Path, id: &str) -> Result<SparkyPersonaFile, String> {
    let Some(spec) = PERSONA_SPECS.iter().find(|s| s.id == id) else {
        return Err(format!("unknown Sparky persona file `{id}`"));
    };
    save_persona_file_at(dir, id, spec.default_content)
}

pub fn build_persona_prompt_context_at(dir: &Path) -> Result<String, String> {
    let files = list_persona_files_at(dir)?;
    let mut combined = String::new();
    for file in files {
        let trimmed = file.content.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !combined.is_empty() {
            combined.push_str("\n\n");
        }
        combined.push_str(trimmed);
    }

    let store = MemoryStore::new(default_global_memory_dir(), None);
    if let Ok(pinned) = store.pinned_memory_block()
        && !pinned.trim().is_empty()
    {
        combined.push_str("\n\n# DarkHorse Second Brain (Pinned Memory)\n");
        combined.push_str(pinned.trim());
    }

    let projects_ctx = crate::sparky_memory::build_projects_knowledge_context_at(dir);
    if !projects_ctx.trim().is_empty() {
        combined.push_str("\n\n");
        combined.push_str(projects_ctx.trim());
    }

    let recent_history = crate::sparky_memory::build_recent_history_prompt_at(dir, 12);
    if !recent_history.trim().is_empty() {
        combined.push_str("\n\n");
        combined.push_str(recent_history.trim());
    }

    if combined.len() > MAX_COMBINED_CONTEXT_BYTES {
        let mut cut = MAX_COMBINED_CONTEXT_BYTES;
        while cut > 0 && !combined.is_char_boundary(cut) {
            cut -= 1;
        }
        combined.truncate(cut);
    }
    Ok(combined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_saves_resets_and_builds_context() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let files = list_persona_files_at(dir.path()).map_err(std::io::Error::other)?;
        assert_eq!(files.len(), 4);
        assert_eq!(files[0].filename, "SOUL.md");
        assert_eq!(files[1].filename, "RULES.md");
        assert_eq!(files[2].filename, "MEMORY.md");
        assert_eq!(files[3].filename, "LEARNINGS.md");

        let saved =
            save_persona_file_at(dir.path(), "memory", "# Custom Memory\n- Prefer Silo tone")
                .map_err(std::io::Error::other)?;
        assert!(saved.content.contains("Prefer Silo tone"));

        let ctx = build_persona_prompt_context_at(dir.path()).map_err(std::io::Error::other)?;
        assert!(ctx.contains("Prefer Silo tone"));
        assert!(ctx.contains("Sparky — Soul & Voice"));

        let reset = reset_persona_file_at(dir.path(), "memory").map_err(std::io::Error::other)?;
        assert!(reset.content.contains("User Preferences"));
        assert!(save_persona_file_at(dir.path(), "unknown", "hi").is_err());
        Ok(())
    }
}
