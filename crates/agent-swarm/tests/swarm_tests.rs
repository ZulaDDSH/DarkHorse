#![forbid(unsafe_code)]

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agent_core::{
    CompletionRequest, CoreError, LlmProvider, MockProvider, ProviderEventStream, StreamEvent,
    TokenUsage, Tool, ToolCallRequest, ToolContext, ToolRegistry,
};
use agent_harness::{ApprovalBroker, HarnessError, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    AccessMode, ApprovalDecision, ApprovalKind, HarnessEvent, ProviderKind, ThreadId,
    ToolOutputEnvelope, TurnId,
};
use agent_swarm::{
    AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmError, SwarmPlan,
    derive_child_policy,
};
use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::broadcast;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct WriteFileStub;

#[async_trait]
impl Tool for WriteFileStub {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes a file in workspace"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let rel = input.get("path").and_then(Value::as_str).unwrap_or("x.txt");
        let body = input
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target = ctx.workspace_dir.join(rel);
        fs::write(&target, body)?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            format!("wrote {}", target.display()),
            String::new(),
        ))
    }
}

struct ConcurrencyTrackingProvider {
    in_flight: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

#[async_trait]
impl LlmProvider for ConcurrencyTrackingProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Custom("tracking".to_owned())
    }

    async fn stream_completion(
        &self,
        _request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let current = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.peak.fetch_max(current, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(35)).await;
        self.in_flight.fetch_sub(1, Ordering::SeqCst);

        let events = vec![
            Ok(StreamEvent::TextDelta("scout finding".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 10,
                output_tokens: 5,
                total_tokens: 15,
                ..TokenUsage::default()
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ];
        Ok(Box::pin(futures_util::stream::iter(events)))
    }
}

#[tokio::test]
async fn concurrency_cap_enforced_across_parallel_explorers() -> TestResult {
    let dir = tempdir()?;
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let provider = Arc::new(ConcurrencyTrackingProvider {
        in_flight,
        peak: Arc::clone(&peak),
    });
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        dir.path().to_path_buf(),
    ))?);
    let (event_tx, _rx) = broadcast::channel(128);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx,
        "mock",
    );

    let explorers: Vec<SubAgentTask> = (0..6)
        .map(|i| {
            SubAgentTask::new(
                AgentRole::Explorer,
                format!("Inspect module {i}"),
                AgentScope::ReadOnlySlice {
                    allowed_paths: Vec::new(),
                },
            )
        })
        .collect();

    let plan = SwarmPlan {
        objective: "Parallel scan".to_owned(),
        explorers,
        implementer: None,
        verifier: None,
        budget: SwarmBudget {
            max_concurrency: 2,
            max_steps_per_agent: 2,
            max_total_tokens: 10_000,
            timeout_ms: 10_000,
        },
    };

    let report = coordinator
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), plan)
        .await?;
    assert!(report.succeeded);
    assert_eq!(report.explorer_results.len(), 6);
    assert!(peak.load(Ordering::SeqCst) <= 2);
    assert!(peak.load(Ordering::SeqCst) >= 1);

    Ok(())
}

#[tokio::test]
async fn explorer_cannot_bypass_read_only_policy_or_widen_scope() -> TestResult {
    let outer = tempdir()?;
    let workspace = outer.path().join("ws");
    let outside = outer.path().join("outside");
    fs::create_dir_all(&workspace)?;
    fs::create_dir_all(&outside)?;

    let parent_cfg = SandboxPolicy::workspace_default(workspace.clone());
    assert!(matches!(
        derive_child_policy(
            &parent_cfg,
            AgentRole::Implementer,
            &AgentScope::WorkspaceScoped { root: outside }
        ),
        Err(SwarmError::PolicyViolation { .. })
    ));

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "c1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "hack.txt", "content": "nope"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("write was refused".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));

    let policy = Arc::new(PolicyEngine::new(parent_cfg)?);
    let (event_tx, _rx) = broadcast::channel(64);
    let coordinator = SwarmCoordinator::new(
        provider.clone(),
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx,
        "mock",
    );

    let plan = SwarmPlan {
        objective: "Try unauthorized write".to_owned(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            "Read only scout".to_owned(),
            AgentScope::WorkspaceScoped {
                root: workspace.clone(),
            },
        )],
        implementer: None,
        verifier: None,
        budget: SwarmBudget::default(),
    };

    let report = coordinator
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), plan)
        .await?;
    assert_eq!(report.explorer_results.len(), 1);
    assert!(!workspace.join("hack.txt").exists());
    let recorded = provider.recorded_requests().await;
    let tool_result = recorded
        .get(1)
        .and_then(|req| req.messages.last())
        .map(|msg| msg.content.clone())
        .unwrap_or_default();
    assert!(
        tool_result.contains("was not run"),
        "denied call must come back as a tool error: {tool_result}"
    );

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn budget_exhaustion_returns_explicit_error() -> TestResult {
    let dir = tempdir()?;
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        dir.path().to_path_buf(),
    ))?);
    let (event_tx, _rx) = broadcast::channel(64);

    let token_provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("big response".to_owned())),
        Ok(StreamEvent::Usage(TokenUsage {
            input_tokens: 800,
            output_tokens: 400,
            total_tokens: 1200,
            ..TokenUsage::default()
        })),
        Ok(StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        }),
    ]]));
    let token_coord = SwarmCoordinator::new(
        token_provider,
        Arc::new(ToolRegistry::new()),
        Arc::clone(&policy),
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock",
    );
    let token_plan = SwarmPlan {
        objective: "Exceed tokens".to_owned(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            "Scan".to_owned(),
            AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )],
        implementer: None,
        verifier: None,
        budget: SwarmBudget {
            max_concurrency: 1,
            max_steps_per_agent: 2,
            max_total_tokens: 500,
            timeout_ms: 5_000,
        },
    };
    let err = token_coord
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), token_plan)
        .await;
    assert!(matches!(
        err,
        Err(SwarmError::BudgetExceeded { ref kind, .. }) if kind == "tokens"
    ));

    let step_provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::ToolCall(ToolCallRequest {
            id: "s1".to_owned(),
            name: "write_file".to_owned(),
            arguments: json!({"path": "a.txt", "content": "1"}),
        })),
        Ok(StreamEvent::Finished {
            stop_reason: Some("tool_use".to_owned()),
        }),
    ]]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));
    let approvals = Arc::new(ApprovalBroker::default());
    let mut rx = event_tx.subscribe();
    let app_clone = Arc::clone(&approvals);
    tokio::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            if let HarnessEvent::ApprovalRequested { request, .. } = ev {
                app_clone.resolve(&request.id, ApprovalDecision::ApproveForSession);
            }
        }
    });
    let step_coord = SwarmCoordinator::new(
        step_provider,
        Arc::new(tools),
        policy,
        approvals,
        event_tx,
        "mock",
    );
    let step_plan = SwarmPlan {
        objective: "Exceed steps".to_owned(),
        explorers: Vec::new(),
        implementer: Some(SubAgentTask::new(
            AgentRole::Implementer,
            "Write loop".to_owned(),
            AgentScope::WorkspaceScoped {
                root: dir.path().to_path_buf(),
            },
        )),
        verifier: None,
        budget: SwarmBudget {
            max_concurrency: 1,
            max_steps_per_agent: 1,
            max_total_tokens: 10_000,
            timeout_ms: 5_000,
        },
    };
    let step_err = step_coord
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), step_plan)
        .await;
    assert!(matches!(
        step_err,
        Err(SwarmError::BudgetExceeded { ref kind, .. }) if kind == "steps_per_agent"
    ));

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn end_to_end_explorer_implementer_verifier_pipeline() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().to_path_buf();

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::TextDelta(
                "Found config in Cargo.toml".to_owned(),
            )),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 20,
                output_tokens: 10,
                total_tokens: 30,
                ..TokenUsage::default()
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "imp_1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "result.txt", "content": "implemented"}),
            })),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 30,
                output_tokens: 15,
                total_tokens: 45,
                ..TokenUsage::default()
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("Wrote result.txt".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 25,
                output_tokens: 10,
                total_tokens: 35,
                ..TokenUsage::default()
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("Verified result.txt".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 20,
                output_tokens: 10,
                total_tokens: 30,
                ..TokenUsage::default()
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let approvals = Arc::new(ApprovalBroker::new(Duration::from_secs(5)));
    let (event_tx, mut rx) = broadcast::channel(128);

    let app_approver = Arc::clone(&approvals);
    let collector = tokio::spawn(async move {
        let mut progress_roles = Vec::new();
        while let Ok(ev) = rx.recv().await {
            match ev {
                HarnessEvent::ApprovalRequested { request, .. } => {
                    app_approver.resolve(&request.id, ApprovalDecision::ApproveOnce);
                }
                HarnessEvent::SwarmProgress { role, status, .. } => {
                    progress_roles.push((role, status));
                }
                _ => {}
            }
        }
        progress_roles
    });

    let coordinator = SwarmCoordinator::new(
        provider.clone(),
        Arc::new(tools),
        policy,
        approvals,
        event_tx,
        "mock-model",
    );

    let plan = SwarmPlan {
        objective: "Ship feature".to_owned(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            "Inspect repo".to_owned(),
            AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )],
        implementer: Some(SubAgentTask::new(
            AgentRole::Implementer,
            "Write result.txt".to_owned(),
            AgentScope::WorkspaceScoped {
                root: workspace.clone(),
            },
        )),
        verifier: Some(SubAgentTask::new(
            AgentRole::Verifier,
            "Verify result.txt".to_owned(),
            AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )),
        budget: SwarmBudget::default(),
    };

    let report = coordinator
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), plan)
        .await?;
    drop(coordinator);

    assert!(report.succeeded);
    assert_eq!(report.explorer_results.len(), 1);
    assert_eq!(report.total_tokens, 140);
    assert_eq!(
        report
            .implementer_result
            .as_ref()
            .map(|r| r.summary.as_str()),
        Some("Wrote result.txt")
    );
    assert_eq!(
        report.verifier_result.as_ref().map(|r| r.summary.as_str()),
        Some("Verified result.txt")
    );
    assert_eq!(
        fs::read_to_string(workspace.join("result.txt"))?,
        "implemented"
    );

    let recorded = provider.recorded_requests().await;
    assert!(
        recorded[1]
            .system
            .as_deref()
            .is_some_and(|s| s.contains("Found config in Cargo.toml"))
    );

    let progress = collector.await?;
    assert!(progress.contains(&("explorer".to_owned(), "completed".to_owned())));
    assert!(progress.contains(&("implementer".to_owned(), "completed".to_owned())));
    assert!(progress.contains(&("verifier".to_owned(), "completed".to_owned())));

    Ok(())
}

#[tokio::test]
async fn read_only_access_mode_hard_denies_subagent_writes() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().to_path_buf();
    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "w1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "out.txt", "content": "x"}),
            })),
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "w2".to_owned(),
                name: "no_such_tool".to_owned(),
                arguments: json!({}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("gave up".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let (event_tx, mut rx) = broadcast::channel(128);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::new(Duration::from_secs(5))),
        event_tx,
        "mock",
    )
    .with_access_mode_provider(Arc::new(|| AccessMode::ReadOnly));

    let task = SubAgentTask::new(
        AgentRole::Implementer,
        "Write out.txt".to_owned(),
        AgentScope::WorkspaceScoped {
            root: workspace.clone(),
        },
    );
    let res = tokio::time::timeout(
        Duration::from_secs(10),
        coordinator.run_subagent(
            &ThreadId::new_v4(),
            &TurnId::new_v4(),
            task,
            String::new(),
            SwarmBudget::default(),
        ),
    )
    .await??;
    assert!(res.succeeded);
    assert_eq!(res.summary, "gave up");
    assert!(!workspace.join("out.txt").exists());

    let mut approvals_requested = 0usize;
    let mut errored_calls = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        match ev {
            HarnessEvent::ApprovalRequested { .. } => approvals_requested += 1,
            HarnessEvent::ToolCallCompleted {
                tool_name,
                is_error: true,
                ..
            } => errored_calls.push(tool_name),
            _ => {}
        }
    }
    assert_eq!(approvals_requested, 0);
    assert_eq!(errored_calls, vec!["write_file", "no_such_tool"]);
    Ok(())
}

#[tokio::test]
async fn implementers_sharing_a_workspace_never_overlap() -> TestResult {
    let dir = tempdir()?;
    let peak = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(ConcurrencyTrackingProvider {
        in_flight: Arc::new(AtomicUsize::new(0)),
        peak: Arc::clone(&peak),
    });
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        dir.path().to_path_buf(),
    ))?);
    let (event_tx, _rx) = broadcast::channel(64);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx,
        "mock",
    );
    let tasks = (0..2)
        .map(|i| {
            SubAgentTask::new(
                AgentRole::Implementer,
                format!("Edit part {i}"),
                AgentScope::WorkspaceScoped {
                    root: dir.path().to_path_buf(),
                },
            )
        })
        .collect();

    let results = coordinator
        .run_subagents_parallel(
            &ThreadId::new_v4(),
            &TurnId::new_v4(),
            tasks,
            String::new(),
            SwarmBudget::default(),
        )
        .await?;

    assert_eq!(results.len(), 2);
    assert_eq!(peak.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn cut_off_subagent_reply_fails_the_step() -> TestResult {
    let dir = tempdir()?;
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        dir.path().to_path_buf(),
    ))?);
    let (event_tx, _rx) = broadcast::channel(64);
    let provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("half a finding".to_owned())),
        Ok(StreamEvent::Finished {
            stop_reason: Some("length".to_owned()),
        }),
    ]]));
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx,
        "mock",
    );
    let plan = SwarmPlan {
        objective: "Scan".to_owned(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            "Scan".to_owned(),
            AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )],
        implementer: None,
        verifier: None,
        budget: SwarmBudget {
            max_concurrency: 1,
            max_steps_per_agent: 2,
            max_total_tokens: 100_000,
            timeout_ms: 5_000,
        },
    };
    let result = coordinator
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), plan)
        .await;
    assert!(matches!(
        result,
        Err(SwarmError::Harness(HarnessError::ResponseTruncated { .. }))
    ));
    Ok(())
}
