use std::fs;
use std::sync::Arc;

use agent_core::{CoreError, SkillLoader, Tool, ToolContext, ToolRegistry};
use agent_protocol::{ApprovalKind, ThreadId, ToolOutputEnvelope, TurnId};
use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::tempdir;

use crate::common::TestResult;

struct EchoTool;

#[async_trait]
impl Tool for EchoTool {
    fn name(&self) -> &'static str {
        "echo"
    }

    fn description(&self) -> &'static str {
        "Echoes input text"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"text": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let text = input
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            text,
            String::new(),
        ))
    }
}

#[tokio::test]
async fn tool_registry_and_skill_loader() -> TestResult {
    let dir = tempdir()?;
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.list_specs()[0].name, "echo");

    let ctx = ToolContext::new(
        dir.path().to_path_buf(),
        ThreadId::new_v4(),
        TurnId::new_v4(),
    );
    let out = registry
        .execute("echo", json!({"text": "hello"}), &ctx)
        .await?;
    assert_eq!(out.stdout, "hello");
    assert!(matches!(
        registry.execute("missing", json!({}), &ctx).await,
        Err(CoreError::ToolNotFound(_))
    ));

    let skill_dir = dir.path().join("skills").join("rust-review");
    fs::create_dir_all(&skill_dir)?;
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: rust-review\ndescription: Review Rust crates\n---\n\nAlways run clippy.\n",
    )?;
    let skills = SkillLoader::load_skills_from_dir(&dir.path().join("skills"))?;
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "rust-review");
    assert_eq!(skills[0].description, "Review Rust crates");
    assert_eq!(skills[0].body, "Always run clippy.");

    fs::write(dir.path().join("AGENTS.md"), "No unsafe code.")?;
    fs::write(dir.path().join("CLAUDE.md"), "Keep PRs small.")?;
    let rules = SkillLoader::load_workspace_rules(dir.path())?;
    assert_eq!(rules.files.len(), 2);
    assert!(rules.combined().contains("No unsafe code."));
    assert!(rules.combined().contains("Keep PRs small."));

    Ok(())
}
