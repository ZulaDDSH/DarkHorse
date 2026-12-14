use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use agent_protocol::{PluginKind, SkillScope, SkillSummary};

use crate::error::CoreError;
use crate::plugins::PluginStore;

static DISABLED_SKILLS_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub triggers: Vec<String>,
    pub tags: Vec<String>,
    pub allowed_tools: Vec<String>,
    pub scope: SkillScope,
    pub enabled: bool,
    pub path: PathBuf,
    pub body: String,
}

impl Skill {
    pub fn to_summary(&self) -> SkillSummary {
        SkillSummary {
            name: self.name.clone(),
            description: self.description.clone(),
            scope: self.scope,
            triggers: self.triggers.clone(),
            tags: self.tags.clone(),
            allowed_tools: self.allowed_tools.clone(),
            enabled: self.enabled,
            path: self.path.to_string_lossy().into_owned(),
        }
    }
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
        Self::parse_skill_markdown_with_scope(path, content, SkillScope::Project)
    }

    pub fn parse_skill_markdown_with_scope(
        path: PathBuf,
        content: &str,
        scope: SkillScope,
    ) -> Result<Skill, CoreError> {
        Self::parse_skill_markdown_with_fallback(path, content, scope, None)
    }

    fn parse_skill_markdown_with_fallback(
        path: PathBuf,
        content: &str,
        scope: SkillScope,
        fallback_name: Option<String>,
    ) -> Result<Skill, CoreError> {
        let normalized = content.replace("\r\n", "\n");
        let (frontmatter, body) = split_frontmatter(&normalized);

        let mut name = None;
        let mut description = None;
        let mut triggers = Vec::new();
        let mut tags = Vec::new();
        let mut allowed_tools = Vec::new();

        if let Some(fm) = frontmatter {
            let mut active_list: Option<&str> = None;
            for line in fm.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                if let Some(item) = trimmed.strip_prefix("- ") {
                    let cleaned = item.trim().trim_matches('"').trim_matches('\'').to_owned();
                    if !cleaned.is_empty() {
                        match active_list {
                            Some("triggers") => triggers.push(cleaned),
                            Some("tags") => tags.push(cleaned),
                            Some("allowed_tools" | "allowed-tools") => allowed_tools.push(cleaned),
                            _ => {}
                        }
                    }
                    continue;
                }
                active_list = None;
                if let Some((key, val)) = line.split_once(':') {
                    let key = key.trim();
                    let raw_val = val.trim();
                    let unquoted = raw_val.trim_matches('"').trim_matches('\'');
                    match key {
                        "name" if !unquoted.is_empty() => name = Some(unquoted.to_owned()),
                        "description" if !unquoted.is_empty() => {
                            description = Some(unquoted.to_owned());
                        }
                        "triggers" => {
                            if raw_val.is_empty() {
                                active_list = Some("triggers");
                            } else {
                                triggers.extend(parse_inline_list(raw_val));
                            }
                        }
                        "tags" => {
                            if raw_val.is_empty() {
                                active_list = Some("tags");
                            } else {
                                tags.extend(parse_inline_list(raw_val));
                            }
                        }
                        "allowed_tools" | "allowed-tools" => {
                            if raw_val.is_empty() {
                                active_list = Some("allowed_tools");
                            } else {
                                allowed_tools.extend(parse_inline_list(raw_val));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        let resolved_name = name
            .or(fallback_name)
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
            triggers,
            tags,
            allowed_tools,
            scope,
            enabled: true,
            path,
            body: body.trim().to_owned(),
        })
    }

    pub fn load_skills_from_dir(dir: &Path) -> Result<Vec<Skill>, CoreError> {
        Self::load_skills_from_dir_with_scope(dir, SkillScope::Project)
    }

    pub fn load_skills_from_dir_with_scope(
        dir: &Path,
        scope: SkillScope,
    ) -> Result<Vec<Skill>, CoreError> {
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let Ok(canon_dir) = fs::canonicalize(dir) else {
            return Ok(Vec::new());
        };

        let mut skills = Vec::new();
        let root_skill = dir.join("SKILL.md");
        if root_skill.is_file()
            && let Ok(canon_file) = fs::canonicalize(&root_skill)
            && canon_file.starts_with(&canon_dir)
        {
            let content = fs::read_to_string(&canon_file)?;
            skills.push(Self::parse_skill_markdown_with_scope(
                canon_file, &content, scope,
            )?);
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
                if candidate.is_file()
                    && let Ok(canon_file) = fs::canonicalize(&candidate)
                    && canon_file.starts_with(&canon_dir)
                {
                    let content = fs::read_to_string(&canon_file)?;
                    skills.push(Self::parse_skill_markdown_with_scope(
                        canon_file, &content, scope,
                    )?);
                }
            }
        }

        Ok(skills)
    }

    pub fn discover_catalog(
        global_dir: &Path,
        workspace_dir: &Path,
        plugin_store: Option<&PluginStore>,
    ) -> Result<Vec<Skill>, CoreError> {
        let disabled = load_disabled_skills(global_dir);
        let mut by_name: BTreeMap<String, Skill> = BTreeMap::new();

        if let Some(store) = plugin_store {
            if let Ok(installed) = store.list_installed(false) {
                for info in installed {
                    if !info.enabled || info.manifest.kind != PluginKind::SkillPack {
                        continue;
                    }
                    let root = PathBuf::from(&info.install_dir);
                    if let Ok(canon_root) = fs::canonicalize(&root) {
                        if let Some(spec) = info.manifest.skill_pack.as_ref() {
                            for rel in &spec.instructions {
                                let candidate = root.join(rel);
                                let fallback =
                                    plugin_instruction_fallback_name(&info.manifest.id, rel);
                                if candidate.is_file()
                                    && let Ok(canon_file) = fs::canonicalize(&candidate)
                                    && canon_file.starts_with(&canon_root)
                                    && let Ok(content) = fs::read_to_string(&canon_file)
                                    && let Ok(mut skill) = Self::parse_skill_markdown_with_fallback(
                                        canon_file,
                                        &content,
                                        SkillScope::Plugin,
                                        Some(fallback),
                                    )
                                {
                                    skill.enabled = !disabled.contains(&skill.name);
                                    by_name.insert(skill.name.clone(), skill);
                                }
                            }
                        }
                    }
                    if let Ok(found) =
                        Self::load_skills_from_dir_with_scope(&root, SkillScope::Plugin)
                    {
                        for mut skill in found {
                            skill.enabled = !disabled.contains(&skill.name);
                            by_name.insert(skill.name.clone(), skill);
                        }
                    }
                }
            }
        }

        for mut skill in
            Self::load_skills_from_dir_with_scope(&global_dir.join("skills"), SkillScope::Global)?
        {
            skill.enabled = !disabled.contains(&skill.name);
            by_name.insert(skill.name.clone(), skill);
        }

        for mut skill in Self::load_skills_from_dir_with_scope(
            &workspace_dir.join(".darkhorse").join("skills"),
            SkillScope::Project,
        )? {
            skill.enabled = !disabled.contains(&skill.name);
            by_name.insert(skill.name.clone(), skill);
        }

        Ok(by_name.into_values().collect())
    }

    pub fn render_compact_catalog(skills: &[Skill]) -> Option<String> {
        let mut enabled: Vec<&Skill> = skills.iter().filter(|s| s.enabled).collect();
        if enabled.is_empty() {
            return None;
        }
        enabled.sort_by(|a, b| a.name.cmp(&b.name));
        let mut out = String::from(
            "# Available Skills (call `skill_read(name)` to load full instructions on demand)\n",
        );
        for skill in enabled {
            let one_line = skill.description.lines().next().unwrap_or("").trim();
            out.push_str("- `");
            out.push_str(&skill.name);
            out.push_str("`: ");
            out.push_str(one_line);
            out.push('\n');
        }
        Some(out.trim_end().to_owned())
    }

    pub fn save_skill(
        global_dir: &Path,
        workspace_dir: &Path,
        name: &str,
        scope: SkillScope,
        markdown: &str,
    ) -> Result<Skill, CoreError> {
        use std::io::Write as _;

        let slug = sanitize_skill_name(name)?;
        let (canon_root, ancestors, base_dir) = match scope {
            SkillScope::Global => {
                if !global_dir.exists() {
                    fs::create_dir_all(global_dir)?;
                }
                let canon_root = fs::canonicalize(global_dir)?;
                let base_dir = global_dir.join("skills");
                (canon_root, vec![base_dir.clone()], base_dir)
            }
            SkillScope::Project => {
                let canon_root = fs::canonicalize(workspace_dir)?;
                let dot_darkhorse = workspace_dir.join(".darkhorse");
                let base_dir = dot_darkhorse.join("skills");
                (canon_root, vec![dot_darkhorse, base_dir.clone()], base_dir)
            }
            SkillScope::Plugin | _ => {
                return Err(CoreError::InvalidConfig(
                    "cannot save custom skills into plugin scope; use global or project".to_owned(),
                ));
            }
        };
        let skill_dir = base_dir.join(&slug);
        let path = skill_dir.join("SKILL.md");
        let mut parsed = Self::parse_skill_markdown_with_scope(path.clone(), markdown, scope)?;
        if parsed.name != slug {
            return Err(CoreError::InvalidConfig(format!(
                "skill frontmatter name `{}` does not match target slug `{slug}`",
                parsed.name
            )));
        }
        for ancestor in &ancestors {
            reject_if_symlink(ancestor)?;
            if ancestor.exists() {
                let canon_ancestor = fs::canonicalize(ancestor)?;
                if !canon_ancestor.starts_with(&canon_root) {
                    return Err(CoreError::InvalidConfig(format!(
                        "refusing to write skill outside root via `{}`",
                        ancestor.display()
                    )));
                }
            }
        }
        reject_if_symlink(&skill_dir)?;
        if skill_dir.exists() {
            let canon_existing = fs::canonicalize(&skill_dir)?;
            if !canon_existing.starts_with(&canon_root) {
                return Err(CoreError::InvalidConfig(format!(
                    "refusing to write skill outside root via `{}`",
                    skill_dir.display()
                )));
            }
        }
        reject_if_symlink(&path)?;
        fs::create_dir_all(&skill_dir)?;
        reject_if_symlink(&skill_dir)?;
        let canon_skill_dir = fs::canonicalize(&skill_dir)?;
        if !canon_skill_dir.starts_with(&canon_root) {
            return Err(CoreError::InvalidConfig(format!(
                "refusing to write skill outside root `{}`",
                canon_skill_dir.display()
            )));
        }
        let target_path = canon_skill_dir.join("SKILL.md");
        reject_if_symlink(&target_path)?;
        let tmp = canon_skill_dir.join(format!(".SKILL.{}.tmp", uuid::Uuid::new_v4()));
        let write_result = (|| -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            file.write_all(markdown.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
        if let Err(err) = fs::rename(&tmp, &target_path) {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
        let disabled = load_disabled_skills(global_dir);
        parsed.enabled = !disabled.contains(&parsed.name);
        Ok(parsed)
    }

    pub fn set_skill_enabled(
        global_dir: &Path,
        name: &str,
        enabled: bool,
    ) -> Result<(), CoreError> {
        use std::io::Write as _;

        let _guard = lock_disabled_skills();
        let mut disabled = read_disabled_skills_unlocked(global_dir);
        if enabled {
            disabled.remove(name);
        } else {
            disabled.insert(name.to_owned());
        }
        let dir = global_dir.join("skills");
        fs::create_dir_all(&dir)?;
        let path = dir.join(".disabled.json");
        let body = serde_json::to_vec_pretty(&disabled)?;
        let tmp = dir.join(format!(".disabled.{}.tmp", uuid::Uuid::new_v4()));
        let write_result = (|| -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            file.write_all(&body)?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
        if let Err(err) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
        Ok(())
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

fn lock_disabled_skills() -> MutexGuard<'static, ()> {
    match DISABLED_SKILLS_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn read_disabled_skills_unlocked(global_dir: &Path) -> BTreeSet<String> {
    let path = global_dir.join("skills").join(".disabled.json");
    fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<BTreeSet<String>>(&raw).ok())
        .unwrap_or_default()
}

fn load_disabled_skills(global_dir: &Path) -> BTreeSet<String> {
    let _guard = lock_disabled_skills();
    read_disabled_skills_unlocked(global_dir)
}

fn reject_if_symlink(path: &Path) -> Result<(), CoreError> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(CoreError::InvalidConfig(format!(
            "refusing to write skill through symlink `{}`",
            path.display()
        )));
    }
    Ok(())
}

fn slugify_segment(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

fn plugin_instruction_fallback_name(plugin_id: &str, rel_path: &str) -> String {
    let plugin_slug = slugify_segment(plugin_id);
    let normalized = rel_path.trim().replace('\\', "/");
    let without_ext = normalized
        .strip_suffix(".md")
        .or_else(|| normalized.strip_suffix(".MD"))
        .unwrap_or(&normalized);
    let rel_slug = slugify_segment(without_ext);
    match (plugin_slug.is_empty(), rel_slug.is_empty()) {
        (false, false) => format!("{plugin_slug}-{rel_slug}"),
        (false, true) => plugin_slug,
        (true, false) => rel_slug,
        (true, true) => "plugin-skill".to_owned(),
    }
}

fn sanitize_skill_name(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return Err(CoreError::InvalidConfig(format!(
            "invalid skill name `{raw}`"
        )));
    }
    let slug: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = slug.trim_matches('-').to_owned();
    if cleaned.is_empty() {
        return Err(CoreError::InvalidConfig(format!(
            "invalid skill name `{raw}`"
        )));
    }
    Ok(cleaned)
}

fn parse_inline_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    let mut items = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in inner.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if quote.is_some() && ch == '\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' if current.trim().is_empty() => {
                current.clear();
                quote = Some(ch);
            }
            ',' => {
                let token = current.trim().to_owned();
                if !token.is_empty() {
                    items.push(token);
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }

    let tail = current.trim().to_owned();
    if !tail.is_empty() {
        items.push(tail);
    }
    items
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
