use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;

use agent_core::{MessageRole, SessionRecord, SkillLoader, default_darkhorse_dir};
use agent_protocol::{
    HarnessEvent, SkillDraft, SkillDraftFromThreadParams, SkillListParams, SkillReadParams,
    SkillReadResult, SkillSaveParams, SkillSetEnabledParams, SkillSummary,
};

use super::HarnessRuntime;
use crate::error::HarnessError;

impl HarnessRuntime {
    pub fn skills_global_dir(&self) -> PathBuf {
        self.global_dir
            .clone()
            .unwrap_or_else(default_darkhorse_dir)
    }

    pub fn skill_list(&self, params: &SkillListParams) -> Result<Vec<SkillSummary>, HarnessError> {
        let mut skills = SkillLoader::discover_catalog(
            &self.skills_global_dir(),
            &self.config.workspace_dir,
            Some(&self.plugins),
        )?;
        if !params.include_disabled {
            skills.retain(|s| s.enabled);
        }
        Ok(skills.into_iter().map(|s| s.to_summary()).collect())
    }

    pub fn skill_read(&self, params: &SkillReadParams) -> Result<SkillReadResult, HarnessError> {
        let skills = SkillLoader::discover_catalog(
            &self.skills_global_dir(),
            &self.config.workspace_dir,
            Some(&self.plugins),
        )?;
        let skill = skills
            .into_iter()
            .find(|s| s.name == params.name)
            .ok_or_else(|| {
                HarnessError::InvalidState(format!("skill `{}` not found", params.name))
            })?;
        let raw_markdown = std::fs::read_to_string(&skill.path).ok();
        Ok(SkillReadResult {
            skill: skill.to_summary(),
            body: skill.body,
            raw_markdown,
        })
    }

    #[allow(clippy::too_many_lines)]
    pub fn skill_draft_from_thread(
        &self,
        params: &SkillDraftFromThreadParams,
    ) -> Result<SkillDraft, HarnessError> {
        let mut user_prompts: Vec<String> = Vec::new();
        let mut assistant_steps: Vec<String> = Vec::new();
        let mut tools_used: BTreeSet<String> = BTreeSet::new();

        let mut loaded_from_hierarchy = false;
        if let Some(hierarchy) = self.hierarchy()
            && let Ok(info) = hierarchy.thread_info(&params.thread_id)
            && let Ok(thread_records) = hierarchy.store().load_thread(&info)
            && !thread_records.is_empty()
        {
            loaded_from_hierarchy = true;
            for rec in &thread_records {
                match rec {
                    agent_core::ThreadRecord::Message(msg) => match msg.role {
                        MessageRole::User if !msg.content.trim().is_empty() => {
                            user_prompts.push(msg.content.trim().to_owned());
                        }
                        MessageRole::Assistant if !msg.content.trim().is_empty() => {
                            assistant_steps.push(msg.content.trim().to_owned());
                        }
                        _ => {}
                    },
                    agent_core::ThreadRecord::Event(HarnessEvent::ToolCallCompleted {
                        tool_name,
                        is_error: false,
                        ..
                    }) => {
                        tools_used.insert(tool_name.clone());
                    }
                    _ => {}
                }
            }
        }

        if !loaded_from_hierarchy {
            let records = self.sessions.load(&params.thread_id)?;
            for rec in &records {
                match rec {
                    SessionRecord::Message(msg) => match msg.role {
                        MessageRole::User if !msg.content.trim().is_empty() => {
                            user_prompts.push(msg.content.trim().to_owned());
                        }
                        MessageRole::Assistant if !msg.content.trim().is_empty() => {
                            assistant_steps.push(msg.content.trim().to_owned());
                        }
                        _ => {}
                    },
                    SessionRecord::Event(HarnessEvent::ToolCallCompleted {
                        tool_name,
                        is_error: false,
                        ..
                    }) => {
                        tools_used.insert(tool_name.clone());
                    }
                    _ => {}
                }
            }
        }

        let first_prompt = user_prompts
            .first()
            .cloned()
            .unwrap_or_else(|| format!("workflow-{}", params.thread_id.as_str()));
        let name = params
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| derive_slug(&first_prompt), derive_slug);
        let description = first_prompt
            .lines()
            .next()
            .unwrap_or("Reusable workflow distilled from thread")
            .chars()
            .take(140)
            .collect::<String>();

        let allowed_tools: Vec<String> = tools_used.into_iter().collect();
        let triggers = vec![name.replace('-', " ")];
        let tags = vec!["distilled".to_owned(), "workflow".to_owned()];

        let mut md = String::new();
        md.push_str("---\n");
        let _ = writeln!(md, "name: {name}");
        let _ = writeln!(md, "description: \"{}\"", description.replace('"', "'"));
        let _ = writeln!(
            md,
            "triggers: [{}]",
            triggers
                .iter()
                .map(|t| format!("\"{t}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
        md.push_str("tags: [\"distilled\", \"workflow\"]\n");
        if !allowed_tools.is_empty() {
            let _ = writeln!(
                md,
                "allowed_tools: [{}]",
                allowed_tools
                    .iter()
                    .map(|t| format!("\"{t}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        md.push_str("---\n\n");
        let _ = writeln!(md, "# {name}\n");
        md.push_str("## Goal\n");
        md.push_str(&first_prompt);
        md.push_str("\n\n## Procedure\n");
        if assistant_steps.is_empty() {
            md.push_str("1. Inspect the relevant workspace files before editing.\n");
            md.push_str("2. Apply the minimal targeted change.\n");
        } else {
            for (idx, step) in assistant_steps.iter().take(6).enumerate() {
                let compact = step.lines().next().unwrap_or("").trim();
                if !compact.is_empty() {
                    let _ = writeln!(md, "{}. {compact}", idx + 1);
                }
            }
        }
        md.push_str("\n## Verification Checklist\n");
        md.push_str("- [ ] Run targeted tests and verify zero regressions.\n");
        md.push_str("- [ ] Confirm `git status` and diff are clean and scoped.\n");

        Ok(SkillDraft {
            name,
            description,
            triggers,
            tags,
            allowed_tools,
            markdown: md,
        })
    }

    pub fn skill_save(&self, params: &SkillSaveParams) -> Result<SkillSummary, HarnessError> {
        let workspace = if let Some(tid) = params.thread_id.as_ref() {
            self.resolve_thread_workspace(tid)
        } else if let Some(pid) = params.project_id.as_ref()
            && let Some(hierarchy) = self.hierarchy()
            && let Ok(project) = hierarchy.store().load_project(pid)
            && !project.workspace_root.trim().is_empty()
        {
            PathBuf::from(project.workspace_root.trim())
        } else {
            self.config.workspace_dir.clone()
        };
        let saved = SkillLoader::save_skill(
            &self.skills_global_dir(),
            &workspace,
            &params.name,
            params.scope,
            &params.markdown,
        )?;
        Ok(saved.to_summary())
    }

    pub fn skill_set_enabled(
        &self,
        params: &SkillSetEnabledParams,
    ) -> Result<SkillSummary, HarnessError> {
        SkillLoader::set_skill_enabled(&self.skills_global_dir(), &params.name, params.enabled)?;
        let skills = SkillLoader::discover_catalog(
            &self.skills_global_dir(),
            &self.config.workspace_dir,
            Some(&self.plugins),
        )?;
        let skill = skills
            .into_iter()
            .find(|s| s.name == params.name)
            .ok_or_else(|| {
                HarnessError::InvalidState(format!("skill `{}` not found", params.name))
            })?;
        Ok(skill.to_summary())
    }

    pub(crate) fn render_compact_skill_catalog_prefix(
        &self,
        workspace: &std::path::Path,
    ) -> Option<String> {
        let skills = SkillLoader::discover_catalog(
            &self.skills_global_dir(),
            workspace,
            Some(&self.plugins),
        )
        .ok()?;
        SkillLoader::render_compact_catalog(&skills)
    }
}

fn derive_slug(raw: &str) -> String {
    let slug: String = raw
        .chars()
        .take(48)
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let collapsed: Vec<&str> = slug.split('-').filter(|s| !s.is_empty()).collect();
    if collapsed.is_empty() {
        "distilled-skill".to_owned()
    } else {
        collapsed.join("-")
    }
}
