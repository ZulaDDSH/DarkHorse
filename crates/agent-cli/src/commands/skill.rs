use std::io::Write;
use std::path::PathBuf;

use agent_core::{ContextCompactor, MockProvider, PluginStore, SkillLoader, ToolRegistry};
use agent_harness::{ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy};
use agent_protocol::{SkillDraftFromThreadParams, SkillScope, ThreadId};
use anyhow::{Context, Result};

use crate::cli::{SkillCommands, SkillScopeArg};
use crate::config::CliPaths;

pub fn execute_skill<W: Write>(
    command: &SkillCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    match command {
        SkillCommands::List {
            workspace,
            include_disabled,
        } => {
            let plugin_store = PluginStore::new(paths.config_dir().to_path_buf());
            let mut skills =
                SkillLoader::discover_catalog(paths.config_dir(), workspace, Some(&plugin_store))?;
            if !include_disabled {
                skills.retain(|s| s.enabled);
            }
            if skills.is_empty() {
                writeln!(out, "No skills found.")?;
            } else {
                for skill in skills {
                    writeln!(
                        out,
                        "{} [{:?}] {}",
                        skill.name, skill.scope, skill.description
                    )?;
                }
            }
            Ok(())
        }
        SkillCommands::Draft {
            thread,
            name,
            workspace,
        } => {
            let ws = workspace
                .canonicalize()
                .unwrap_or_else(|_| workspace.clone());
            let policy = PolicyEngine::new(SandboxPolicy::workspace_default(ws.clone()))?;
            let runtime = HarnessRuntime::new(
                std::sync::Arc::new(MockProvider::new(Vec::new())),
                std::sync::Arc::new(ToolRegistry::new()),
                std::sync::Arc::new(policy),
                std::sync::Arc::new(ApprovalBroker::default()),
                paths.session_store(&ws),
                ContextCompactor::new(32_000, 8),
                HarnessConfig::new(ws, "mock"),
            )
            .with_global_dir(paths.config_dir().to_path_buf())
            .with_hierarchy_store(paths.hierarchy_store());
            let draft = runtime.skill_draft_from_thread(&SkillDraftFromThreadParams {
                thread_id: ThreadId::new(thread.clone()),
                name: name.clone(),
            })?;
            write!(out, "{}", draft.markdown)?;
            Ok(())
        }
        SkillCommands::Save {
            name,
            scope,
            file,
            workspace,
        } => {
            let markdown = std::fs::read_to_string(file)
                .with_context(|| format!("failed to read {}", file.display()))?;
            let resolved_scope = match scope {
                SkillScopeArg::Global => SkillScope::Global,
                SkillScopeArg::Project => SkillScope::Project,
            };
            let saved = SkillLoader::save_skill(
                paths.config_dir(),
                workspace,
                name,
                resolved_scope,
                &markdown,
            )?;
            writeln!(
                out,
                "Saved skill `{}` to {}",
                saved.name,
                saved.path.display()
            )?;
            Ok(())
        }
    }
}

pub fn default_workspace() -> PathBuf {
    PathBuf::from(".")
}
