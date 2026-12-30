#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{
    CoreError, MockProvider, ProfileBudgetStore, StreamEvent, TokenUsage, Tool, ToolCallRequest,
    ToolContext, ToolRegistry, save_hooks_toml,
};
use agent_harness::{ApprovalBroker, HookGate, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    AccessMode, ApprovalKind, HarnessEvent, HookDefinition, HookEvent, HookFailurePolicy,
    HookVerdictKind, ThreadId, ToolOutputEnvelope, TurnId,
};
use agent_swarm::{
    AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmError, SwarmLimits,
};
use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::broadcast;

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Turn = Vec<Result<StreamEvent, CoreError>>;

/// Writes `path` when it has one, and reports the workspace listing otherwise.
struct PathStub {
    name: &'static str,
    kind: Option<ApprovalKind>,
}

#[async_trait]
impl Tool for PathStub {
    fn name(&self) -> &'static str {
        self.name
    }

    fn description(&self) -> &'static str {
        "path stub"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"path": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        self.kind
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        if let Some(rel) = input.get("path").and_then(Value::as_str) {
            fs::write(ctx.workspace_dir.join(rel), "written")?;
        }
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            "stub ran".to_owned(),
            String::new(),
        ))
    }
}

fn reply(text: &str, total_tokens: u64) -> Turn {
    vec![
        Ok(StreamEvent::TextDelta(text.to_owned())),
        Ok(StreamEvent::Usage(TokenUsage {
            total_tokens,
            ..TokenUsage::default()
        })),
        Ok(StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        }),
    ]
}

fn calls(requests: &[(&str, Value)]) -> Turn {
    let mut events: Turn = requests
        .iter()
        .enumerate()
        .map(|(idx, (name, arguments))| {
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: format!("call-{idx}"),
                name: (*name).to_owned(),
                arguments: arguments.clone(),
            }))
        })
        .collect();
    events.push(Ok(StreamEvent::Finished {
        stop_reason: Some("tool_use".to_owned()),
    }));
    events
}

fn coordinator(
    root: &Path,
    provider: Arc<MockProvider>,
) -> Result<(SwarmCoordinator, broadcast::Receiver<HarnessEvent>), Box<dyn std::error::Error>> {
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(PathStub {
        name: "write_file",
        kind: Some(ApprovalKind::FileWrite),
    }));
    tools.register(Arc::new(PathStub {
        name: "list_stub",
        kind: None,
    }));
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        root.to_path_buf(),
    ))?);
    let approvals = Arc::new(ApprovalBroker::new(Duration::from_secs(5)));
    let (event_tx, event_rx) = broadcast::channel(128);
    let gate = HookGate::new(
        root.join("global"),
        Arc::clone(&approvals),
        event_tx.clone(),
    );
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        approvals,
        event_tx,
        "mock",
    )
    .with_hook_gate(gate)
    .with_access_mode_provider(Arc::new(|| AccessMode::FullAccess));
    Ok((coordinator, event_rx))
}

fn explorer() -> SubAgentTask {
    SubAgentTask::new(
        AgentRole::Explorer,
        "scout",
        AgentScope::ReadOnlySlice {
            allowed_paths: Vec::new(),
        },
    )
}

fn implementer(root: &Path) -> SubAgentTask {
    SubAgentTask::new(
        AgentRole::Implementer,
        "write",
        AgentScope::WorkspaceScoped {
            root: root.to_path_buf(),
        },
    )
}

async fn spawn(
    coordinator: &SwarmCoordinator,
    turn: &TurnId,
    task: SubAgentTask,
    budget: SwarmBudget,
) -> Result<agent_swarm::SubAgentResult, SwarmError> {
    coordinator
        .run_subagent(&ThreadId::new("guards"), turn, task, String::new(), budget)
        .await
}

fn exceeded_kind<T>(result: Result<T, SwarmError>) -> Option<String> {
    match result {
        Err(SwarmError::BudgetExceeded { kind, .. }) => Some(kind),
        _ => None,
    }
}

async fn last_tool_results(provider: &MockProvider) -> Vec<String> {
    provider
        .recorded_requests()
        .await
        .last()
        .map(|req| {
            req.messages
                .iter()
                .skip(2)
                .map(|msg| msg.content.clone())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn sliced_explorer_cannot_default_to_the_workspace_root() -> TestResult {
    let dir = tempdir()?;
    fs::create_dir_all(dir.path().join("src"))?;
    let provider = Arc::new(MockProvider::new(vec![
        calls(&[("list_stub", json!({}))]),
        reply("done", 1),
    ]));
    let (coordinator, _rx) = coordinator(dir.path(), Arc::clone(&provider))?;
    let task = SubAgentTask::new(
        AgentRole::Explorer,
        "scout",
        AgentScope::ReadOnlySlice {
            allowed_paths: vec!["src".into()],
        },
    );

    spawn(
        &coordinator,
        &TurnId::new_v4(),
        task,
        SwarmBudget::default(),
    )
    .await?;

    let results = last_tool_results(&provider).await;
    assert_eq!(results.len(), 1);
    assert!(
        results[0].contains("outside the assigned read slice"),
        "{results:?}"
    );
    Ok(())
}

#[cfg(windows)]
fn echo_command(json_text: &str) -> (String, Vec<String>) {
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
fn echo_command(json_text: &str) -> (String, Vec<String>) {
    (
        "sh".to_owned(),
        vec!["-c".to_owned(), format!("printf '%s\\n' '{json_text}'")],
    )
}

#[tokio::test]
async fn pre_tool_use_hook_blocks_a_sub_agent_tool_call() -> TestResult {
    let dir = tempdir()?;
    let (command, args) = echo_command(r#"{"verdict":"deny","message":"no writes today"}"#);
    save_hooks_toml(
        &dir.path().join("global").join("hooks.toml"),
        &[HookDefinition {
            name: "block-writes".to_owned(),
            event: HookEvent::PreToolUse,
            tool_glob: "write_file".to_owned(),
            path_glob: None,
            command,
            args,
            timeout_ms: 10_000,
            on_failure: HookFailurePolicy::Deny,
            enabled: true,
        }],
    )?;
    let provider = Arc::new(MockProvider::new(vec![
        calls(&[("write_file", json!({"path": "out.txt"}))]),
        reply("done", 1),
    ]));
    let (coordinator, mut rx) = coordinator(dir.path(), Arc::clone(&provider))?;

    spawn(
        &coordinator,
        &TurnId::new_v4(),
        implementer(dir.path()),
        SwarmBudget::default(),
    )
    .await?;

    assert!(!dir.path().join("out.txt").exists());
    let results = last_tool_results(&provider).await;
    assert!(results[0].contains("no writes today"), "{results:?}");
    let mut denied = false;
    while let Ok(event) = rx.try_recv() {
        if let HarnessEvent::HookExecuted { record, .. } = event {
            denied |= record.verdict == HookVerdictKind::Deny;
        }
    }
    assert!(denied);
    Ok(())
}

#[tokio::test]
async fn write_slice_confines_an_implementer() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(MockProvider::new(vec![
        calls(&[
            ("write_file", json!({"path": "other.txt"})),
            ("write_file", json!({"path": "allowed.txt"})),
        ]),
        reply("done", 1),
    ]));
    let (coordinator, _rx) = coordinator(dir.path(), provider)?;
    let task = SubAgentTask::new(
        AgentRole::Implementer,
        "write",
        AgentScope::WriteSlice {
            root: dir.path().to_path_buf(),
            allowed_paths: vec!["allowed.txt".into()],
        },
    );

    spawn(
        &coordinator,
        &TurnId::new_v4(),
        task,
        SwarmBudget::default(),
    )
    .await?;

    assert!(!dir.path().join("other.txt").exists());
    assert!(dir.path().join("allowed.txt").exists());
    Ok(())
}

#[tokio::test]
async fn per_agent_token_cap_stops_the_agent() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(MockProvider::new(vec![reply("long", 150)]));
    let (coordinator, _rx) = coordinator(dir.path(), provider)?;
    let coordinator = coordinator.with_limits(SwarmLimits {
        max_tokens_per_agent: Some(100),
        max_total_steps: None,
    });

    let result = spawn(
        &coordinator,
        &TurnId::new_v4(),
        explorer(),
        SwarmBudget::default(),
    )
    .await;

    assert_eq!(exceeded_kind(result).as_deref(), Some("tokens_per_agent"));
    Ok(())
}

#[tokio::test]
async fn limits_provider_is_read_for_each_spawn() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(MockProvider::new(vec![
        reply("under", 100),
        reply("over", 300),
    ]));
    let (coordinator, _rx) = coordinator(dir.path(), provider)?;
    let cap = Arc::new(std::sync::atomic::AtomicU64::new(200));
    let coordinator = coordinator.with_limits_provider({
        let cap = Arc::clone(&cap);
        Arc::new(move || SwarmLimits {
            max_tokens_per_agent: Some(cap.load(std::sync::atomic::Ordering::Relaxed)),
            max_total_steps: None,
        })
    });

    spawn(
        &coordinator,
        &TurnId::new_v4(),
        explorer(),
        SwarmBudget::default(),
    )
    .await?;
    cap.store(50, std::sync::atomic::Ordering::Relaxed);
    let second = spawn(
        &coordinator,
        &TurnId::new_v4(),
        explorer(),
        SwarmBudget::default(),
    )
    .await;

    assert_eq!(exceeded_kind(second).as_deref(), Some("tokens_per_agent"));
    Ok(())
}

#[tokio::test]
async fn sub_agent_usage_counts_against_the_profile_budget() -> TestResult {
    let dir = tempdir()?;
    let usage = || {
        vec![
            Ok(StreamEvent::TextDelta("answer".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 60,
                output_tokens: 50,
                total_tokens: 110,
                ..TokenUsage::default()
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ]
    };
    let provider = Arc::new(MockProvider::new(vec![usage(), usage()]));
    let (coordinator, _rx) = coordinator(dir.path(), provider)?;
    let store = Arc::new(ProfileBudgetStore::new(
        dir.path().join("budget.db"),
        Some(100),
        None,
    ));
    let coordinator = coordinator.with_profile_budget_store(Arc::clone(&store));

    spawn(
        &coordinator,
        &TurnId::new_v4(),
        explorer(),
        SwarmBudget::default(),
    )
    .await?;
    assert_eq!(store.today_usage()?.0, 110);
    let second = spawn(
        &coordinator,
        &TurnId::new_v4(),
        explorer(),
        SwarmBudget::default(),
    )
    .await;

    assert!(matches!(
        second,
        Err(SwarmError::Core(CoreError::QuotaExceeded(_)))
    ));
    Ok(())
}

#[tokio::test]
async fn step_cap_accumulates_across_spawns_in_a_turn() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(MockProvider::new(vec![reply("one", 1), reply("two", 1)]));
    let (coordinator, _rx) = coordinator(dir.path(), Arc::clone(&provider))?;
    let coordinator = coordinator.with_limits(SwarmLimits {
        max_tokens_per_agent: None,
        max_total_steps: Some(1),
    });
    let turn = TurnId::new_v4();

    spawn(&coordinator, &turn, explorer(), SwarmBudget::default()).await?;
    let second = spawn(&coordinator, &turn, explorer(), SwarmBudget::default()).await;

    assert_eq!(exceeded_kind(second).as_deref(), Some("total_steps"));
    assert_eq!(provider.recorded_requests().await.len(), 1);
    Ok(())
}

#[tokio::test]
async fn token_cap_accumulates_across_spawns_in_a_turn() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(MockProvider::new(vec![
        reply("one", 100),
        reply("other turn", 1),
    ]));
    let (coordinator, _rx) = coordinator(dir.path(), Arc::clone(&provider))?;
    let budget = SwarmBudget {
        max_total_tokens: 100,
        ..SwarmBudget::default()
    };
    let turn = TurnId::new_v4();

    spawn(&coordinator, &turn, explorer(), budget).await?;
    let second = spawn(&coordinator, &turn, explorer(), budget).await;

    assert_eq!(exceeded_kind(second).as_deref(), Some("tokens"));
    assert_eq!(provider.recorded_requests().await.len(), 1);
    spawn(&coordinator, &TurnId::new_v4(), explorer(), budget).await?;
    Ok(())
}

#[tokio::test]
async fn verifier_verdict_decides_success() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(MockProvider::new(vec![
        reply("tests are red\nVERDICT: FAIL", 1),
        reply("tests are green\nVERDICT: PASS", 1),
    ]));
    let (coordinator, _rx) = coordinator(dir.path(), Arc::clone(&provider))?;
    let verifier = || {
        let mut task = implementer(dir.path());
        task.role = AgentRole::Verifier;
        task
    };

    let failed = spawn(
        &coordinator,
        &TurnId::new_v4(),
        verifier(),
        SwarmBudget::default(),
    )
    .await?;
    let passed = spawn(
        &coordinator,
        &TurnId::new_v4(),
        verifier(),
        SwarmBudget::default(),
    )
    .await?;

    assert!(!failed.succeeded);
    assert!(passed.succeeded);
    let requests = provider.recorded_requests().await;
    assert!(
        requests[0]
            .system
            .as_deref()
            .is_some_and(|system| system.contains("VERDICT: PASS"))
    );
    Ok(())
}
