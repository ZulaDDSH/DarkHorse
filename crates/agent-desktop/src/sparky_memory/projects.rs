use std::fs;
use std::path::Path;
use std::process::Command;

use agent_core::{MemoryStore, SaveMemoryRequest};
use agent_protocol::MemoryScope;
use chrono::Utc;
use serde::{Deserialize, Serialize};

const MAX_EXCERPT_BYTES: usize = 2_400;
const MAX_BRIEF_BYTES: usize = 6 * 1024;
const MAX_COMBINED_PROJECTS_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyProjectTarget {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyProjectBrief {
    pub slug: String,
    pub name: String,
    pub path: String,
    pub stack: Vec<String>,
    pub branch: String,
    pub summary: String,
    pub scanned_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_brain_id: Option<String>,
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "project".to_owned()
    } else {
        trimmed
    }
}

fn read_bounded_excerpt(path: &Path, max_bytes: usize) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() <= max_bytes {
        return Some(trimmed.to_owned());
    }
    let mut cut = max_bytes;
    while cut > 0 && !trimmed.is_char_boundary(cut) {
        cut -= 1;
    }
    Some(format!("{}…", &trimmed[..cut]))
}

fn run_git_readonly(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

fn detect_stack(root: &Path) -> Vec<String> {
    let checks = [
        ("Cargo.toml", "Rust"),
        ("package.json", "Node/TypeScript"),
        ("pyproject.toml", "Python"),
        ("requirements.txt", "Python"),
        ("go.mod", "Go"),
        ("project.godot", "Godot"),
        ("CMakeLists.txt", "C/C++"),
    ];
    let mut stack = Vec::new();
    for (file, label) in checks {
        if root.join(file).exists() && !stack.iter().any(|s| s == label) {
            stack.push(label.to_owned());
        }
    }
    if stack.is_empty() {
        stack.push("General".to_owned());
    }
    stack
}

#[allow(clippy::too_many_lines)]
pub fn scan_project_at(
    sparky_dir: &Path,
    memory_dir: &Path,
    target: &SparkyProjectTarget,
    sync_second_brain: bool,
) -> Result<SparkyProjectBrief, String> {
    let root = Path::new(target.path.trim());
    if !root.exists() || !root.is_dir() {
        return Err(format!("project folder does not exist: {}", target.path));
    }

    let slug = slugify(&target.name);
    let stack = detect_stack(root);
    let branch = run_git_readonly(root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|| "unknown".to_owned());
    let recent_commits =
        run_git_readonly(root, &["log", "-n", "5", "--oneline"]).unwrap_or_default();

    let mut top_entries = Vec::new();
    if let Ok(read_dir) = fs::read_dir(root) {
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            top_entries.push(name);
            if top_entries.len() >= 18 {
                break;
            }
        }
    }
    top_entries.sort();

    let mut doc_sections = Vec::new();
    for doc_name in ["AGENTS.md", "CLAUDE.md", "GEMINI.md", "README.md"] {
        if let Some(excerpt) = read_bounded_excerpt(&root.join(doc_name), MAX_EXCERPT_BYTES) {
            doc_sections.push(format!("### {doc_name}\n{excerpt}"));
            if doc_sections.len() >= 2 {
                break;
            }
        }
    }

    let mut markdown = format!(
        "# Project Knowledge: {}\n- Path: {}\n- Stack: {}\n- Git Branch: {}\n- Top-Level: {}\n",
        target.name,
        target.path,
        stack.join(", "),
        branch,
        top_entries.join(", ")
    );
    if !recent_commits.is_empty() {
        markdown.push_str("\n## Recent Commits\n");
        markdown.push_str(&recent_commits);
        markdown.push('\n');
    }
    for section in doc_sections {
        markdown.push('\n');
        markdown.push_str(&section);
        markdown.push('\n');
    }
    if markdown.len() > MAX_BRIEF_BYTES {
        let mut cut = MAX_BRIEF_BYTES;
        while cut > 0 && !markdown.is_char_boundary(cut) {
            cut -= 1;
        }
        markdown.truncate(cut);
    }

    let projects_dir = sparky_dir.join("projects");
    fs::create_dir_all(&projects_dir)
        .map_err(|err| format!("failed to create Sparky projects knowledge dir: {err}"))?;
    let md_path = projects_dir.join(format!("{slug}.md"));
    fs::write(&md_path, &markdown)
        .map_err(|err| format!("failed to save project knowledge brief: {err}"))?;

    let mut second_brain_id = None;
    if sync_second_brain {
        let store = MemoryStore::new(memory_dir.to_path_buf(), None);
        let note_id = format!("sparky-project-{slug}");
        let req = SaveMemoryRequest::new(
            MemoryScope::Global,
            format!("Project Brief: {}", target.name),
            markdown.clone(),
        )
        .with_id(note_id)
        .with_tags(vec![
            "sparky".to_owned(),
            "project-knowledge".to_owned(),
            format!("project:{slug}"),
        ])
        .with_topic(Some("project-knowledge".to_owned()));
        if let Ok(saved) = store.save(req) {
            second_brain_id = Some(saved.id);
        }
    }

    let summary = format!(
        "{} ({}) on branch {} · {} top-level items",
        target.name,
        stack.join("/"),
        branch,
        top_entries.len()
    );
    let brief = SparkyProjectBrief {
        slug: slug.clone(),
        name: target.name.clone(),
        path: target.path.clone(),
        stack,
        branch,
        summary,
        scanned_at: Utc::now().to_rfc3339(),
        second_brain_id,
    };
    let meta_path = projects_dir.join(format!("{slug}.json"));
    let json = serde_json::to_string_pretty(&brief)
        .map_err(|err| format!("failed to serialize project brief metadata: {err}"))?;
    fs::write(&meta_path, json)
        .map_err(|err| format!("failed to write project brief metadata: {err}"))?;
    Ok(brief)
}

pub fn scan_projects_at(
    sparky_dir: &Path,
    memory_dir: &Path,
    targets: &[SparkyProjectTarget],
    sync_second_brain: bool,
) -> Vec<SparkyProjectBrief> {
    let mut briefs = Vec::new();
    for target in targets {
        if let Ok(brief) = scan_project_at(sparky_dir, memory_dir, target, sync_second_brain) {
            briefs.push(brief);
        }
    }
    briefs
}

pub fn list_project_briefs_at(sparky_dir: &Path) -> Vec<SparkyProjectBrief> {
    let projects_dir = sparky_dir.join("projects");
    let Ok(read_dir) = fs::read_dir(projects_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(brief) = serde_json::from_str::<SparkyProjectBrief>(&raw)
        {
            out.push(brief);
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

pub fn build_projects_knowledge_context_at(sparky_dir: &Path) -> String {
    let briefs = list_project_briefs_at(sparky_dir);
    if briefs.is_empty() {
        return String::new();
    }
    let mut out = String::from("# Sparky Learned Project Knowledge\n");
    for brief in briefs {
        out.push_str("- ");
        out.push_str(&brief.summary);
        out.push_str(" [");
        out.push_str(&brief.path);
        out.push_str("]\n");
    }
    if out.len() > MAX_COMBINED_PROJECTS_BYTES {
        let mut cut = MAX_COMBINED_PROJECTS_BYTES;
        while cut > 0 && !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_project_folder_and_syncs_to_second_brain() -> Result<(), Box<dyn std::error::Error>> {
        let proj = tempfile::tempdir()?;
        let sparky_dir = tempfile::tempdir()?;
        let memory_dir = tempfile::tempdir()?;

        fs::write(
            proj.path().join("Cargo.toml"),
            "[package]\nname = \"demo\"\n",
        )?;
        fs::write(
            proj.path().join("AGENTS.md"),
            "# Demo Rules\n- Always run cargo test.\n",
        )?;

        let brief = scan_project_at(
            sparky_dir.path(),
            memory_dir.path(),
            &SparkyProjectTarget {
                name: "DemoApp".to_owned(),
                path: proj.path().display().to_string(),
            },
            true,
        )
        .map_err(std::io::Error::other)?;

        assert_eq!(brief.slug, "demoapp");
        assert!(brief.stack.iter().any(|s| s == "Rust"));
        assert!(brief.second_brain_id.is_some());

        let listed = list_project_briefs_at(sparky_dir.path());
        assert_eq!(listed.len(), 1);

        let ctx = build_projects_knowledge_context_at(sparky_dir.path());
        assert!(ctx.contains("DemoApp"));
        Ok(())
    }
}
