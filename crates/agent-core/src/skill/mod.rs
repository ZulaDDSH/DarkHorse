use std::fs;
use std::path::{Path, PathBuf};

use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub body: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceRules {
    pub files: Vec<(PathBuf, String)>,
}

impl WorkspaceRules {
    pub fn combined(&self) -> String {
        self.files
            .iter()
            .map(|(path, content)| format!("# Source: {}\n\n{}", path.display(), content.trim()))
            .collect::<Vec<_>>()
            .join("\n\n---\n\n")
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SkillLoader;

impl SkillLoader {
    pub fn parse_skill_markdown(path: PathBuf, content: &str) -> Result<Skill, CoreError> {
        let normalized = content.replace("\r\n", "\n");
        let (frontmatter, body) = split_frontmatter(&normalized);

        let mut name = None;
        let mut description = None;

        if let Some(fm) = frontmatter {
            for line in fm.lines() {
                if let Some((key, val)) = line.split_once(':') {
                    let key = key.trim();
                    let val = val.trim().trim_matches('"').trim_matches('\'');
                    match key {
                        "name" if !val.is_empty() => name = Some(val.to_owned()),
                        "description" if !val.is_empty() => description = Some(val.to_owned()),
                        _ => {}
                    }
                }
            }
        }

        let resolved_name = name
            .or_else(|| {
                path.parent()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str())
                    .map(str::to_owned)
            })
            .ok_or_else(|| {
                CoreError::InvalidConfig(format!("cannot infer skill name from {}", path.display()))
            })?;

        let resolved_description = description
            .or_else(|| {
                body.lines()
                    .map(str::trim)
                    .find(|line| !line.is_empty() && !line.starts_with('#'))
                    .map(str::to_owned)
            })
            .unwrap_or_default();

        Ok(Skill {
            name: resolved_name,
            description: resolved_description,
            path,
            body: body.trim().to_owned(),
        })
    }

    pub fn load_skills_from_dir(dir: &Path) -> Result<Vec<Skill>, CoreError> {
        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut skills = Vec::new();
        let root_skill = dir.join("SKILL.md");
        if root_skill.is_file() {
            let content = fs::read_to_string(&root_skill)?;
            skills.push(Self::parse_skill_markdown(root_skill, &content)?);
        }

        let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|entry| entry.path())
            .collect();
        entries.sort();

        for path in entries {
            if path.is_dir() {
                let candidate = path.join("SKILL.md");
                if candidate.is_file() {
                    let content = fs::read_to_string(&candidate)?;
                    skills.push(Self::parse_skill_markdown(candidate, &content)?);
                }
            }
        }

        Ok(skills)
    }

    pub fn load_workspace_rules(workspace_root: &Path) -> Result<WorkspaceRules, CoreError> {
        let mut files = Vec::new();
        for filename in ["AGENTS.md", "CLAUDE.md"] {
            let path = workspace_root.join(filename);
            if path.is_file() {
                let content = fs::read_to_string(&path)?;
                files.push((path, content));
            }
        }
        Ok(WorkspaceRules { files })
    }
}

fn split_frontmatter(content: &str) -> (Option<&str>, &str) {
    let Some(rest) = content.strip_prefix("---\n") else {
        return (None, content);
    };
    if let Some((fm, body)) = rest.split_once("\n---\n") {
        (Some(fm), body)
    } else if let Some((fm, body)) = rest.split_once("\n---") {
        (Some(fm), body)
    } else {
        (None, content)
    }
}
