use std::sync::Arc;

use agent_core::{SkillLoader, ToolContext, ToolRegistry};
use agent_protocol::{SkillScope, ThreadId, TurnId};
use agent_tools::SkillReadTool;
use serde_json::json;

#[tokio::test]
async fn skill_read_loads_full_body_on_demand_and_respects_disabled()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let global_dir = dir.path().join("global");
    let workspace = dir.path().join("ws");
    std::fs::create_dir_all(&workspace)?;

    let md = "---\nname: deploy-check\ndescription: \"Pre-deploy verification\"\ntags:\n  - release\n---\n\n# Deploy Check\nRun smoke tests before deploy.\n";
    SkillLoader::save_skill(
        &global_dir,
        &workspace,
        "deploy-check",
        SkillScope::Project,
        md,
    )?;

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(SkillReadTool::with_global_dir(global_dir.clone())));
    let ctx = ToolContext::new(workspace, ThreadId::new("t1"), TurnId::new("turn1"));

    let out = registry
        .execute("skill_read", json!({ "name": "deploy-check" }), &ctx)
        .await?;
    assert_eq!(out.exit_code, Some(0));
    assert!(out.stdout.contains("Run smoke tests before deploy."));

    SkillLoader::set_skill_enabled(&global_dir, "deploy-check", false)?;
    let disabled = registry
        .execute("skill_read", json!({ "name": "deploy-check" }), &ctx)
        .await;
    assert!(disabled.is_err());

    Ok(())
}
