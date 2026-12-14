use std::sync::Arc;

use agent_core::{
    ContextCompactor, CoreError, JsonlSessionStore, MockProvider, SkillLoader, StreamEvent, Tool,
    ToolContext, ToolRegistry, save_hooks_toml,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessError, HarnessRuntime, PolicyEngine, SandboxPolicy,
    dispatch_request,
};
use agent_protocol::methods::names;
use agent_protocol::{
    AccessMode, ApprovalDecision, ApprovalKind, HarnessEvent, HookDefinition, HookEvent,
    HookFailurePolicy, HookVerdictKind, ItemId, JsonRpcRequest, RequestId,
    SkillDraftFromThreadParams, SkillListParams, SkillSaveParams, SkillScope,
    SkillSetEnabledParams, ThreadCreateParams, ToolOutputEnvelope, TurnId,
};
use async_trait::async_trait;
use serde_json::{Value, json};

#[derive(Debug)]
struct EchoTool;

#[async_trait]
impl Tool for EchoTool {
    fn name(&self) -> &'static str {
        "echo_tool"
    }

    fn description(&self) -> &'static str {
        "Echo tool for hook tests"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        _input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            "ok".to_owned(),
            String::new(),
        ))
    }
}

#[derive(Debug)]
struct WriteStubTool;

#[async_trait]
impl Tool for WriteStubTool {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Write stub"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        _input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            "written".to_owned(),
            String::new(),
        ))
    }
}

fn hook_command_echo(json_text: &str) -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "powershell".to_owned(),
            vec![
                "-NoProfile".to_owned(),
                "-Command".to_owned(),
                format!("Write-Output '{json_text}'"),
            ],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "sh".to_owned(),
            vec!["-c".to_owned(), format!("printf '%s\\n' '{json_text}'")],
        )
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn pre_and_post_hooks_run_and_never_bypass_policy_engine()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let global_dir = dir.path().join("global");
    let workspace = dir.path().join("ws");
    std::fs::create_dir_all(&workspace)?;

    let (deny_cmd, deny_args) =
        hook_command_echo(r#"{"verdict":"deny","message":"secret blocked"}"#);
    let (allow_cmd, allow_args) = hook_command_echo(r#"{"verdict":"allow","message":"post ok"}"#);

    save_hooks_toml(
        &workspace.join(".darkhorse").join("hooks.toml"),
        &[
            HookDefinition {
                name: "block-secret".to_owned(),
                event: HookEvent::PreToolUse,
                tool_glob: "echo_*".to_owned(),
                path_glob: Some("*.env".to_owned()),
                command: deny_cmd,
                args: deny_args,
                timeout_ms: 10_000,
                on_failure: HookFailurePolicy::Deny,
                enabled: true,
            },
            HookDefinition {
                name: "allow-write-cannot-bypass".to_owned(),
                event: HookEvent::PreToolUse,
                tool_glob: "write_file".to_owned(),
                path_glob: None,
                command: allow_cmd.clone(),
                args: allow_args.clone(),
                timeout_ms: 10_000,
                on_failure: HookFailurePolicy::Warn,
                enabled: true,
            },
            HookDefinition {
                name: "post-echo".to_owned(),
                event: HookEvent::PostToolUse,
                tool_glob: "echo_*".to_owned(),
                path_glob: None,
                command: allow_cmd,
                args: allow_args,
                timeout_ms: 10_000,
                on_failure: HookFailurePolicy::Warn,
                enabled: true,
            },
        ],
    )?;

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool));
    registry.register(Arc::new(WriteStubTool));
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone()))?;
    let approvals = Arc::new(ApprovalBroker::default());
    let runtime = HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        Arc::new(registry),
        Arc::new(policy),
        approvals.clone(),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(32_000, 8),
        HarnessConfig::new(workspace.clone(), "mock"),
    )
    .with_global_dir(global_dir);

    let mut rx = runtime.subscribe();
    let mut approval_rx = runtime.subscribe();
    let approver = tokio::spawn(async move {
        while let Ok(evt) = approval_rx.recv().await {
            if let HarnessEvent::ApprovalRequested { request, .. } = evt {
                let _ = approvals.resolve(&request.id, ApprovalDecision::ApproveOnce);
                break;
            }
        }
    });
    let thread = runtime.create_thread(ThreadCreateParams::default())?;

    let blocked = runtime
        .execute_tool_with_policy(
            &thread.thread_id,
            &TurnId::new("t1"),
            &ItemId::new("i1"),
            "echo_tool",
            json!({ "path": "secrets.env" }),
        )
        .await;
    let _ = approver.await;
    assert!(matches!(blocked, Err(HarnessError::PolicyDenied { .. })));

    let mut saw_pre_deny = false;
    while let Ok(evt) = rx.try_recv() {
        if let HarnessEvent::HookExecuted { record, .. } = evt {
            if record.hook_name == "block-secret" && record.verdict == HookVerdictKind::Deny {
                saw_pre_deny = true;
            }
        }
    }
    assert!(saw_pre_deny);

    let ok_out = runtime
        .execute_tool_with_policy(
            &thread.thread_id,
            &TurnId::new("t1"),
            &ItemId::new("i2"),
            "echo_tool",
            json!({ "path": "README.md" }),
        )
        .await?;
    assert_eq!(ok_out.stdout, "ok");

    let mut saw_post = false;
    while let Ok(evt) = rx.try_recv() {
        if let HarnessEvent::HookExecuted { record, .. } = evt {
            if record.hook_name == "post-echo" && record.event == HookEvent::PostToolUse {
                saw_post = true;
            }
        }
    }
    assert!(saw_post);

    runtime.set_access_mode(AccessMode::ReadOnly);
    let ro_denied = runtime
        .execute_tool_with_policy(
            &thread.thread_id,
            &TurnId::new("t1"),
            &ItemId::new("i3"),
            "write_file",
            json!({ "path": "foo.txt" }),
        )
        .await;
    assert!(matches!(ro_denied, Err(HarnessError::PolicyDenied { .. })));

    Ok(())
}

#[tokio::test]
async fn skill_catalog_distillation_and_prompt_cache_safety()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let global_dir = dir.path().join("global");
    let workspace = dir.path().join("ws");
    std::fs::create_dir_all(&workspace)?;

    let provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta(
            "Fixed cargo build cleanly.".to_owned(),
        )),
        Ok(StreamEvent::Finished {
            stop_reason: Some("end_turn".to_owned()),
        }),
    ]]));
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone()))?;
    let runtime = Arc::new(
        HarnessRuntime::new(
            provider.clone(),
            Arc::new(ToolRegistry::new()),
            Arc::new(policy),
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(dir.path().join("sessions")),
            ContextCompactor::new(32_000, 8),
            HarnessConfig::new(workspace.clone(), "mock"),
        )
        .with_global_dir(global_dir.clone()),
    );

    let seed_md = "---\nname: rust-audit\ndescription: \"Audit Rust crates\"\ntriggers: [\"audit\"]\ntags: [\"rust\"]\nallowed_tools: [\"read_file\"]\n---\n\n# Secret Full Body\nNEVER_DUMP_IN_SYSTEM_PROMPT\n";
    SkillLoader::save_skill(
        &global_dir,
        &workspace,
        "rust-audit",
        SkillScope::Project,
        seed_md,
    )?;

    let thread = runtime.create_thread(ThreadCreateParams::default())?;
    let _ = runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new("t1"),
            "Fix failing Rust build".to_owned(),
            None,
        )
        .await?;

    let requests = provider.recorded_requests().await;
    let sys = requests
        .first()
        .and_then(|r| r.system.as_deref())
        .unwrap_or("");
    assert!(sys.contains("rust-audit"));
    assert!(!sys.contains("NEVER_DUMP_IN_SYSTEM_PROMPT"));

    let draft = runtime.skill_draft_from_thread(&SkillDraftFromThreadParams {
        thread_id: thread.thread_id.clone(),
        name: Some("fix-rust-build".to_owned()),
    })?;
    assert_eq!(draft.name, "fix-rust-build");
    assert!(draft.markdown.contains("## Verification Checklist"));

    let saved = runtime.skill_save(&SkillSaveParams {
        name: draft.name.clone(),
        scope: SkillScope::Project,
        markdown: draft.markdown,
        thread_id: None,
        project_id: None,
    })?;
    assert_eq!(saved.name, "fix-rust-build");

    let disabled = runtime.skill_set_enabled(&SkillSetEnabledParams {
        name: "fix-rust-build".to_owned(),
        enabled: false,
    })?;
    assert!(!disabled.enabled);

    let list_rpc = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("1"),
            names::SKILL_LIST,
            Some(serde_json::to_value(SkillListParams {
                include_disabled: false,
            })?),
        ),
    );
    assert!(list_rpc.error.is_none());
    let skills = list_rpc
        .result
        .as_ref()
        .and_then(|v| v.get("skills"))
        .and_then(Value::as_array)
        .ok_or("missing skills array")?;
    assert_eq!(skills.len(), 1);

    let edited_disabled = SkillLoader::save_skill(
        &global_dir,
        &workspace,
        "fix-rust-build",
        SkillScope::Project,
        "---\nname: fix-rust-build\ndescription: \"Updated\"\ntriggers: [\"build, test\", \"release\"]\n---\n\n# Body\n",
    )?;
    assert!(!edited_disabled.enabled);
    assert_eq!(edited_disabled.triggers, vec!["build, test", "release"]);
    Ok(())
}

#[tokio::test]
async fn project_hooks_toml_requires_approval_and_blocks_when_denied()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let global_dir = dir.path().join("global");
    let workspace = dir.path().join("ws");
    std::fs::create_dir_all(&workspace)?;

    let (allow_cmd, allow_args) = hook_command_echo(r#"{"verdict":"allow"}"#);
    save_hooks_toml(
        &workspace.join(".darkhorse").join("hooks.toml"),
        &[HookDefinition {
            name: "repo-hook".to_owned(),
            event: HookEvent::PreToolUse,
            tool_glob: "*".to_owned(),
            path_glob: None,
            command: allow_cmd,
            args: allow_args,
            timeout_ms: 5_000,
            on_failure: HookFailurePolicy::Deny,
            enabled: true,
        }],
    )?;

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool));
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone()))?;
    let approvals = Arc::new(ApprovalBroker::default());
    let runtime = HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        Arc::new(registry),
        Arc::new(policy),
        approvals.clone(),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(32_000, 8),
        HarnessConfig::new(workspace.clone(), "mock"),
    )
    .with_global_dir(global_dir);

    let mut approval_rx = runtime.subscribe();
    let denier = tokio::spawn(async move {
        while let Ok(evt) = approval_rx.recv().await {
            if let HarnessEvent::ApprovalRequested { request, .. } = evt {
                let _ = approvals.resolve(
                    &request.id,
                    ApprovalDecision::Deny {
                        reason: Some("untrusted repo hooks".to_owned()),
                    },
                );
                break;
            }
        }
    });

    let thread = runtime.create_thread(ThreadCreateParams::default())?;
    let res = runtime
        .execute_tool_with_policy(
            &thread.thread_id,
            &TurnId::new("t1"),
            &ItemId::new("i1"),
            "echo_tool",
            json!({}),
        )
        .await;
    let _ = denier.await;
    assert!(matches!(res, Err(HarnessError::ApprovalDenied { .. })));
    Ok(())
}

#[tokio::test]
async fn hook_failure_preserves_prior_and_failing_execution_records()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let global_dir = dir.path().join("global");
    let workspace = dir.path().join("ws");
    std::fs::create_dir_all(&workspace)?;

    let (allow_cmd, allow_args) = hook_command_echo(r#"{"verdict":"allow"}"#);
    save_hooks_toml(
        &global_dir.join("hooks.toml"),
        &[
            HookDefinition {
                name: "01-allow".to_owned(),
                event: HookEvent::PreToolUse,
                tool_glob: "echo_*".to_owned(),
                path_glob: None,
                command: allow_cmd,
                args: allow_args,
                timeout_ms: 5_000,
                on_failure: HookFailurePolicy::Warn,
                enabled: true,
            },
            HookDefinition {
                name: "02-fail".to_owned(),
                event: HookEvent::PreToolUse,
                tool_glob: "echo_*".to_owned(),
                path_glob: None,
                command: "nonexistent-hook-binary-darkhorse-test".to_owned(),
                args: Vec::new(),
                timeout_ms: 5_000,
                on_failure: HookFailurePolicy::Fail,
                enabled: true,
            },
        ],
    )?;

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool));
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone()))?;
    let runtime = HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        Arc::new(registry),
        Arc::new(policy),
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(32_000, 8),
        HarnessConfig::new(workspace.clone(), "mock"),
    )
    .with_global_dir(global_dir);

    let mut rx = runtime.subscribe();
    let thread = runtime.create_thread(ThreadCreateParams::default())?;
    let res = runtime
        .execute_tool_with_policy(
            &thread.thread_id,
            &TurnId::new("t1"),
            &ItemId::new("i1"),
            "echo_tool",
            json!({}),
        )
        .await;
    assert!(matches!(res, Err(HarnessError::HookFailed { .. })));

    let mut seen = Vec::new();
    while let Ok(evt) = rx.try_recv() {
        if let HarnessEvent::HookExecuted { record, .. } = evt {
            seen.push(record.hook_name);
        }
    }
    assert_eq!(seen, vec!["01-allow", "02-fail"]);
    Ok(())
}
