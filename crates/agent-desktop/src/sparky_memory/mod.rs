pub mod history;
pub mod learning;
pub mod projects;

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub use history::{
    SparkyAskMessage, append_ask_message_at, build_recent_history_prompt_at, clear_ask_history_at,
    load_ask_history_at,
};
pub use learning::{
    SparkyLearningEntry, SparkyReflectResult, apply_learning_entry_at, delete_learning_entry_at,
    list_learning_log_at, reflect_and_learn_at, second_brain_delete_at, second_brain_save_at,
    second_brain_search_at,
};
pub use projects::{
    SparkyProjectBrief, SparkyProjectTarget, build_projects_knowledge_context_at,
    list_project_briefs_at, scan_project_at, scan_projects_at,
};

const LEARNING_PREFS_FILENAME: &str = "learning-prefs.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct SparkyLearningPrefs {
    #[serde(default)]
    pub learning_model: String,
    #[serde(default = "default_true")]
    pub auto_learn_transcripts: bool,
    #[serde(default = "default_true")]
    pub auto_self_reflect: bool,
    #[serde(default = "default_true")]
    pub auto_scan_projects: bool,
    #[serde(default = "default_true")]
    pub sync_second_brain: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for SparkyLearningPrefs {
    fn default() -> Self {
        Self {
            learning_model: String::new(),
            auto_learn_transcripts: true,
            auto_self_reflect: true,
            auto_scan_projects: true,
            sync_second_brain: true,
        }
    }
}

pub fn load_learning_prefs_at(dir: &Path) -> SparkyLearningPrefs {
    let path = dir.join(LEARNING_PREFS_FILENAME);
    let Ok(raw) = fs::read_to_string(&path) else {
        return SparkyLearningPrefs::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_learning_prefs_at(
    dir: &Path,
    prefs: &SparkyLearningPrefs,
) -> Result<SparkyLearningPrefs, String> {
    fs::create_dir_all(dir)
        .map_err(|err| format!("failed to create Sparky config directory: {err}"))?;
    let path = dir.join(LEARNING_PREFS_FILENAME);
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(prefs)
        .map_err(|err| format!("failed to serialize Sparky learning prefs: {err}"))?;
    fs::write(&tmp, json).map_err(|err| format!("failed to write Sparky learning prefs: {err}"))?;
    fs::rename(&tmp, &path)
        .map_err(|err| format!("failed to save Sparky learning prefs: {err}"))?;
    Ok(prefs.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_learning_prefs_enable_everything_automatically()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let fresh = load_learning_prefs_at(dir.path());
        assert_eq!(fresh.learning_model, "");
        assert!(fresh.auto_learn_transcripts);
        assert!(fresh.auto_self_reflect);
        assert!(fresh.auto_scan_projects);
        assert!(fresh.sync_second_brain);

        let updated = SparkyLearningPrefs {
            learning_model: "gemini-3-flash".to_owned(),
            auto_learn_transcripts: true,
            auto_self_reflect: true,
            auto_scan_projects: false,
            sync_second_brain: true,
        };
        save_learning_prefs_at(dir.path(), &updated).map_err(std::io::Error::other)?;
        let reloaded = load_learning_prefs_at(dir.path());
        assert_eq!(reloaded, updated);
        Ok(())
    }
}
