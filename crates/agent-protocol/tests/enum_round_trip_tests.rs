#![forbid(unsafe_code)]

use std::fmt::Debug;

use agent_protocol::{
    AccessMode, BoardCard, BoardColumn, BudgetEnforcementMode, CheckpointStorageKind,
    CommitmentAction, CommitmentStatus, ExecutionBackendConfig, FrameStatus, HarnessEvent,
    HookEvent, HookExecutionRecord, HookFailurePolicy, HookVerdictKind, ItemId, MemoryEdgeKind,
    MemoryKind, PluginMcpTransport, ProjectId, ScheduleTarget, SessionId, SessionStatus,
    SkillScope, TaskDag, TaskNode, TaskScope, TaskStatus, ThreadId, ThreadRecoveryState,
    ThreadRole, TurnId, WorkerRole,
};
use chrono::Utc;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn assert_wire<T>(value: &T, expected: &Value) -> TestResult
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let encoded = serde_json::to_string(value)?;
    assert_eq!(&serde_json::from_str::<Value>(&encoded)?, expected);
    let decoded: T = serde_json::from_str(&encoded)?;
    assert_eq!(&decoded, value);
    Ok(())
}

fn assert_unit_variants<T>(cases: &[(T, &str)]) -> TestResult
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    for (variant, name) in cases {
        assert_wire(variant, &Value::from(*name))?;
    }
    Ok(())
}

fn assert_event(event: &HarnessEvent, tag: &str) -> TestResult {
    let encoded = serde_json::to_string(event)?;
    let wire: Value = serde_json::from_str(&encoded)?;
    assert_eq!(wire["type"], tag);
    let decoded: HarnessEvent = serde_json::from_str(&encoded)?;
    assert_eq!(&decoded, event);
    Ok(())
}

#[test]
fn hierarchy_unit_enums_round_trip() -> TestResult {
    assert_unit_variants(&[
        (ThreadRole::Master, "master"),
        (ThreadRole::Worker, "worker"),
    ])?;
    assert_unit_variants(&[
        (SessionStatus::Planning, "planning"),
        (SessionStatus::Running, "running"),
        (SessionStatus::Verifying, "verifying"),
        (SessionStatus::Completed, "completed"),
        (SessionStatus::Failed, "failed"),
        (SessionStatus::Cancelled, "cancelled"),
    ])?;
    assert_unit_variants(&[
        (WorkerRole::Scout, "scout"),
        (WorkerRole::Coder, "coder"),
        (WorkerRole::Verifier, "verifier"),
    ])?;
    assert_unit_variants(&[
        (TaskStatus::Pending, "pending"),
        (TaskStatus::Running, "running"),
        (TaskStatus::Succeeded, "succeeded"),
        (TaskStatus::Failed, "failed"),
        (TaskStatus::Skipped, "skipped"),
    ])
}

#[test]
fn policy_and_hook_unit_enums_round_trip() -> TestResult {
    assert_unit_variants(&[
        (AccessMode::ReadOnly, "read_only"),
        (AccessMode::WorkspaceWrite, "workspace_write"),
        (AccessMode::FullAccess, "full_access"),
    ])?;
    assert_unit_variants(&[
        (BudgetEnforcementMode::Notify, "notify"),
        (BudgetEnforcementMode::Pause, "pause"),
        (BudgetEnforcementMode::Stop, "stop"),
    ])?;
    assert_unit_variants(&[
        (HookEvent::PreToolUse, "pre_tool_use"),
        (HookEvent::PostToolUse, "post_tool_use"),
    ])?;
    assert_unit_variants(&[
        (HookFailurePolicy::Deny, "deny"),
        (HookFailurePolicy::Warn, "warn"),
        (HookFailurePolicy::Fail, "fail"),
    ])?;
    assert_unit_variants(&[
        (HookVerdictKind::Allow, "allow"),
        (HookVerdictKind::Deny, "deny"),
        (HookVerdictKind::Message, "message"),
    ])
}

#[test]
fn memory_unit_enums_round_trip() -> TestResult {
    assert_unit_variants(&[
        (MemoryKind::Note, "note"),
        (MemoryKind::Decision, "decision"),
        (MemoryKind::Voice, "voice"),
        (MemoryKind::SessionDistill, "session_distill"),
        (MemoryKind::Commitment, "commitment"),
    ])?;
    assert_unit_variants(&[
        (MemoryEdgeKind::Explicit, "explicit"),
        (MemoryEdgeKind::Semantic, "semantic"),
        (MemoryEdgeKind::SameProject, "same_project"),
        (MemoryEdgeKind::Supersedes, "supersedes"),
    ])?;
    assert_unit_variants(&[
        (CommitmentStatus::Open, "open"),
        (CommitmentStatus::Done, "done"),
        (CommitmentStatus::Snoozed, "snoozed"),
        (CommitmentStatus::Dismissed, "dismissed"),
    ])?;
    assert_unit_variants(&[
        (CommitmentAction::Done, "done"),
        (CommitmentAction::Snooze, "snooze"),
        (CommitmentAction::Dismiss, "dismiss"),
    ])
}

#[test]
fn workspace_unit_enums_round_trip() -> TestResult {
    assert_unit_variants(&[
        (BoardColumn::Pending, "pending"),
        (BoardColumn::Auto, "auto"),
        (BoardColumn::InProgress, "in_progress"),
        (BoardColumn::InTesting, "in_testing"),
        (BoardColumn::Completed, "completed"),
    ])?;
    assert_unit_variants(&[
        (CheckpointStorageKind::GitTree, "git_tree"),
        (CheckpointStorageKind::FileBackup, "file_backup"),
    ])?;
    assert_unit_variants(&[
        (PluginMcpTransport::Stdio, "stdio"),
        (PluginMcpTransport::Http, "http"),
    ])?;
    assert_unit_variants(&[
        (ScheduleTarget::Thread, "thread"),
        (ScheduleTarget::AutoKanban, "auto_kanban"),
    ])?;
    assert_unit_variants(&[
        (SkillScope::Global, "global"),
        (SkillScope::Project, "project"),
        (SkillScope::Plugin, "plugin"),
    ])
}

#[test]
fn recovery_unit_enums_round_trip() -> TestResult {
    assert_unit_variants(&[
        (FrameStatus::Pending, "pending"),
        (FrameStatus::Running, "running"),
        (FrameStatus::Completed, "completed"),
        (FrameStatus::Failed, "failed"),
        (FrameStatus::Interrupted, "interrupted"),
        (FrameStatus::InterruptedByRestart, "interrupted_by_restart"),
    ])?;
    assert_unit_variants(&[
        (ThreadRecoveryState::Clean, "clean"),
        (ThreadRecoveryState::AutoResuming, "auto_resuming"),
        (ThreadRecoveryState::AwaitingApproval, "awaiting_approval"),
        (ThreadRecoveryState::Interrupted, "interrupted"),
    ])
}

#[test]
fn task_scope_variants_round_trip() -> TestResult {
    assert_wire(
        &TaskScope::ReadOnly {
            allowed_paths: vec!["src".to_owned()],
        },
        &json!({"scope": "read_only", "allowed_paths": ["src"]}),
    )?;
    assert_wire(
        &TaskScope::Workspace {
            root: ".".to_owned(),
        },
        &json!({"scope": "workspace", "root": "."}),
    )?;
    assert_wire(
        &TaskScope::Worktree {
            path: "wt/task".to_owned(),
            branch: "task/one".to_owned(),
        },
        &json!({"scope": "worktree", "path": "wt/task", "branch": "task/one"}),
    )
}

#[test]
fn execution_backend_variants_round_trip() -> TestResult {
    assert_wire(&ExecutionBackendConfig::Local, &json!({"kind": "local"}))?;
    assert_wire(
        &ExecutionBackendConfig::Container {
            runtime: "podman".to_owned(),
            image: "debian:stable".to_owned(),
            allow_network: true,
        },
        &json!({
            "kind": "container",
            "runtime": "podman",
            "image": "debian:stable",
            "allow_network": true
        }),
    )?;
    assert_wire(
        &ExecutionBackendConfig::Ssh {
            host: "build.example".to_owned(),
            user: Some("ci".to_owned()),
            port: Some(2222),
            identity_file: Some("keys/ci".to_owned()),
            remote_workspace: "/srv/work".to_owned(),
        },
        &json!({
            "kind": "ssh",
            "host": "build.example",
            "user": "ci",
            "port": 2222,
            "identity_file": "keys/ci",
            "remote_workspace": "/srv/work"
        }),
    )?;
    assert_wire(
        &ExecutionBackendConfig::Ssh {
            host: "build.example".to_owned(),
            user: None,
            port: None,
            identity_file: None,
            remote_workspace: "/srv/work".to_owned(),
        },
        &json!({
            "kind": "ssh",
            "host": "build.example",
            "remote_workspace": "/srv/work"
        }),
    )
}

#[test]
fn turn_and_session_events_round_trip() -> TestResult {
    let now = Utc::now();
    assert_event(
        &HarnessEvent::UserMessage {
            thread_id: ThreadId::new_v4(),
            turn_id: TurnId::new_v4(),
            item_id: ItemId::new_v4(),
            text: "hello".to_owned(),
            timestamp: now,
        },
        "user_message",
    )?;
    assert_event(
        &HarnessEvent::UsageUpdated {
            thread_id: ThreadId::new_v4(),
            turn_id: TurnId::new_v4(),
            model: "test-model".to_owned(),
            input_tokens: 10,
            output_tokens: 20,
            cache_read_input_tokens: 30,
            cache_creation_input_tokens: 40,
            cost_micro_usd: Some(50),
            context_window: Some(32_768),
            context_overflowed: true,
        },
        "usage_updated",
    )?;
    assert_event(
        &HarnessEvent::SessionUpdated {
            project_id: ProjectId::new_v4(),
            session_id: SessionId::new_v4(),
            status: SessionStatus::Verifying,
            task_dag: TaskDag::new(vec![TaskNode::new(
                "verify",
                "run the gate",
                WorkerRole::Verifier,
            )]),
        },
        "session_updated",
    )?;
    assert_event(
        &HarnessEvent::HookExecuted {
            thread_id: ThreadId::new_v4(),
            turn_id: TurnId::new_v4(),
            item_id: ItemId::new_v4(),
            record: HookExecutionRecord {
                hook_name: "guard".to_owned(),
                event: HookEvent::PreToolUse,
                tool_name: "shell".to_owned(),
                verdict: HookVerdictKind::Deny,
                message: Some("blocked".to_owned()),
                duration_ms: 5,
                exit_code: Some(2),
                timed_out: false,
            },
            timestamp: now,
        },
        "hook_executed",
    )?;
    assert_event(
        &HarnessEvent::BoardUpdated {
            project_id: ProjectId::new_v4(),
            card: Box::new(BoardCard::new(ProjectId::new_v4(), "card", "details")),
            updated_at: now,
        },
        "board_updated",
    )?;
    assert_event(
        &HarnessEvent::BudgetWarning {
            provider: "anthropic".to_owned(),
            date_utc: "2026-01-02".to_owned(),
            used_tokens: 900,
            max_tokens: Some(1_000),
            used_micro_usd: 800,
            max_micro_usd: Some(1_000),
            pct_used: 90,
            mode: BudgetEnforcementMode::Pause,
            paused: true,
            timestamp: now,
        },
        "budget_warning",
    )
}

#[test]
fn goal_events_round_trip() -> TestResult {
    let now = Utc::now();
    assert_event(
        &HarnessEvent::GoalStarted {
            thread_id: ThreadId::new_v4(),
            goal_id: "goal-1".to_owned(),
            goal: "ship it".to_owned(),
            max_iterations: 3,
            started_at: now,
        },
        "goal_started",
    )?;
    assert_event(
        &HarnessEvent::GoalReviewing {
            thread_id: ThreadId::new_v4(),
            goal_id: "goal-1".to_owned(),
            iteration: 1,
            max_iterations: 3,
            message: "reviewing".to_owned(),
        },
        "goal_reviewing",
    )?;
    assert_event(
        &HarnessEvent::GoalFollowUpSent {
            thread_id: ThreadId::new_v4(),
            goal_id: "goal-1".to_owned(),
            iteration: 2,
            max_iterations: 3,
            prompt: "keep going".to_owned(),
        },
        "goal_follow_up_sent",
    )?;
    assert_event(
        &HarnessEvent::GoalCompleted {
            thread_id: ThreadId::new_v4(),
            goal_id: "goal-1".to_owned(),
            iterations: 2,
            summary: "done".to_owned(),
            completed_at: now,
        },
        "goal_completed",
    )?;
    assert_event(
        &HarnessEvent::GoalStopped {
            thread_id: ThreadId::new_v4(),
            goal_id: "goal-1".to_owned(),
            iterations: 3,
            reason: "iteration limit".to_owned(),
            stopped_at: now,
        },
        "goal_stopped",
    )
}
