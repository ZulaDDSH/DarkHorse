use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use agent_protocol::{
    AuthMode, ConnectorStatus, HarnessEvent, HierarchySnapshotResult, McpServerConfig,
    ProviderKind, SubAgentId, ThreadId, ThreadSummary,
};
use chrono::{DateTime, Utc};

use crate::state::types::{
    BoardMessage, DesktopConfig, DiffEntry, GoalSummary, HarnessConnectionState,
    MAX_BOARD_MESSAGES, MAX_DIFF_ENTRIES, MAX_ITEMS_PER_THREAD, PendingApproval, StudioSnapshot,
    SwarmTaskItem, TaskStatus, TeamMember, ThreadItem, ThreadView,
};

#[derive(Debug)]
pub struct StudioStore {
    pub harness_url: String,
    pub harness_status: HarnessConnectionState,
    pub last_error: Option<String>,
    pub workspace: Option<String>,
    pub goal: GoalSummary,
    pub threads: BTreeMap<String, ThreadView>,
    pub tasks: BTreeMap<String, SwarmTaskItem>,
    pub board_messages: VecDeque<BoardMessage>,
    pub members: BTreeMap<String, TeamMember>,
    pub pending_approvals: BTreeMap<String, PendingApproval>,
    pub connectors: Vec<ConnectorStatus>,
    pub mcp_servers: Vec<McpServerConfig>,
    pub diffs: VecDeque<DiffEntry>,
    pub plan_markdown: String,
    pub hierarchy: HierarchySnapshotResult,
    next_board_seq: u64,
}

impl StudioStore {
    pub fn new(config: &DesktopConfig) -> Self {
        let workspace = config
            .workspace
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());

        let default_connectors = vec![
            ConnectorStatus {
                provider: ProviderKind::Anthropic,
                auth_mode: AuthMode::OAuth,
                connected: false,
                account_label: None,
                model: None,
                error: Some("Waiting for agent-harness connector/status".to_owned()),
            },
            ConnectorStatus {
                provider: ProviderKind::OpenAi,
                auth_mode: AuthMode::ApiKey,
                connected: false,
                account_label: None,
                model: None,
                error: Some("Waiting for agent-harness connector/status".to_owned()),
            },
            ConnectorStatus {
                provider: ProviderKind::OpenAiCompatible,
                auth_mode: AuthMode::ApiKey,
                connected: false,
                account_label: None,
                model: None,
                error: Some("Waiting for agent-harness connector/status".to_owned()),
            },
            ConnectorStatus {
                provider: ProviderKind::Custom("github-mcp".to_owned()),
                auth_mode: AuthMode::Cli,
                connected: false,
                account_label: None,
                model: None,
                error: Some("Waiting for agent-harness connector/status".to_owned()),
            },
        ];

        Self {
            harness_url: config.harness_url.clone(),
            harness_status: HarnessConnectionState::Disconnected,
            last_error: Some("Not connected to agent-harness yet".to_owned()),
            workspace,
            goal: GoalSummary::default(),
            threads: BTreeMap::new(),
            tasks: BTreeMap::new(),
            board_messages: VecDeque::new(),
            members: BTreeMap::new(),
            pending_approvals: BTreeMap::new(),
            connectors: default_connectors,
            mcp_servers: Vec::new(),
            diffs: VecDeque::new(),
            plan_markdown: String::new(),
            hierarchy: HierarchySnapshotResult::default(),
            next_board_seq: 1,
        }
    }

    pub fn set_hierarchy(&mut self, hierarchy: HierarchySnapshotResult) {
        self.hierarchy = hierarchy;
    }

    pub fn hierarchy(&self) -> &HierarchySnapshotResult {
        &self.hierarchy
    }

    pub fn set_harness_status(&mut self, status: HarnessConnectionState, error: Option<String>) {
        self.harness_status = status;
        self.last_error = error;
    }

    pub fn snapshot(&self) -> StudioSnapshot {
        let mut threads: Vec<ThreadView> = self.threads.values().cloned().collect();
        threads.sort_by_key(|a| std::cmp::Reverse(a.summary.updated_at));

        let mut tasks: Vec<SwarmTaskItem> = self.tasks.values().cloned().collect();
        tasks.sort_by_key(|a| std::cmp::Reverse(a.updated_at));

        let members: Vec<TeamMember> = self.members.values().cloned().collect();
        let pending_approvals: Vec<PendingApproval> =
            self.pending_approvals.values().cloned().collect();

        StudioSnapshot {
            harness_url: self.harness_url.clone(),
            harness_connected: self.harness_status == HarnessConnectionState::Connected,
            harness_status: self.harness_status,
            last_error: self.last_error.clone(),
            workspace: self.workspace.clone(),
            goal: self.goal.clone(),
            threads,
            tasks,
            board_messages: self.board_messages.iter().cloned().collect(),
            members,
            pending_approvals,
            connectors: self.connectors.clone(),
            mcp_servers: self.mcp_servers.clone(),
            diffs: self.diffs.iter().cloned().collect(),
            plan_markdown: self.plan_markdown.clone(),
            hierarchy: self.hierarchy.clone(),
        }
    }

    pub fn push_board_message(
        &mut self,
        agent: impl Into<String>,
        role: impl Into<String>,
        text: impl Into<String>,
    ) {
        let seq = self.next_board_seq;
        self.next_board_seq = self.next_board_seq.saturating_add(1);
        if self.board_messages.len() >= MAX_BOARD_MESSAGES {
            self.board_messages.pop_front();
        }
        self.board_messages.push_back(BoardMessage {
            seq,
            timestamp: Utc::now(),
            agent: agent.into(),
            role: role.into(),
            text: text.into(),
        });
    }

    pub fn merge_thread_summaries(&mut self, summaries: Vec<ThreadSummary>) {
        for summary in summaries {
            let key = summary.thread_id.as_str().to_owned();
            self.threads
                .entry(key)
                .and_modify(|existing| {
                    existing.summary = summary.clone();
                })
                .or_insert_with(|| ThreadView {
                    summary,
                    status_label: "Idle".to_owned(),
                    active_turn_id: None,
                    items: Vec::new(),
                });
        }
    }

    pub fn set_connectors(&mut self, connectors: Vec<ConnectorStatus>) {
        self.connectors = connectors;
    }

    pub fn set_mcp_servers(&mut self, servers: Vec<McpServerConfig>) {
        self.mcp_servers = servers;
    }

    pub fn upsert_mcp_server(&mut self, server: McpServerConfig) {
        if let Some(existing) = self
            .mcp_servers
            .iter_mut()
            .find(|item| item.name == server.name)
        {
            *existing = server;
        } else {
            self.mcp_servers.push(server);
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn apply_harness_event(&mut self, event: &HarnessEvent) {
        let now = Utc::now();
        match event {
            HarnessEvent::ThreadCreated {
                thread_id,
                title,
                created_at,
            } => {
                let key = thread_id.as_str().to_owned();
                let summary = ThreadSummary {
                    thread_id: thread_id.clone(),
                    title: title.clone(),
                    workspace_dir: self.workspace.clone(),
                    created_at: *created_at,
                    updated_at: *created_at,
                    turn_count: 0,
                };
                self.threads.entry(key).or_insert_with(|| ThreadView {
                    summary,
                    status_label: "Moving".to_owned(),
                    active_turn_id: None,
                    items: Vec::new(),
                });
                if let Some(t) = title {
                    self.goal.title.clone_from(t);
                }
            }
            HarnessEvent::TurnStarted {
                thread_id,
                turn_id,
                started_at,
            } => {
                let thread = self.ensure_thread(thread_id, *started_at);
                thread.active_turn_id = Some(turn_id.clone());
                "Moving".clone_into(&mut thread.status_label);
                thread.summary.updated_at = *started_at;
                thread.summary.turn_count = thread.summary.turn_count.saturating_add(1);
                self.upsert_member("harness", "harness", "working", "Executing turn");
            }
            HarnessEvent::TextDelta {
                thread_id,
                turn_id,
                item_id,
                delta,
            } => {
                let thread = self.ensure_thread(thread_id, now);
                thread.summary.updated_at = now;
                if let Some(ThreadItem::AssistantText { text, .. }) =
                    thread.items.iter_mut().rev().find(|item| {
                        matches!(item, ThreadItem::AssistantText { item_id: id, .. } if id == item_id)
                    })
                {
                    text.push_str(delta);
                } else {
                    push_bounded(
                        &mut thread.items,
                        ThreadItem::AssistantText {
                            item_id: item_id.clone(),
                            turn_id: turn_id.clone(),
                            text: delta.clone(),
                            timestamp: now,
                        },
                        MAX_ITEMS_PER_THREAD,
                    );
                }
            }
            HarnessEvent::ToolCallStarted {
                thread_id,
                turn_id,
                item_id,
                tool_name,
                arguments,
            } => {
                let thread = self.ensure_thread(thread_id, now);
                thread.summary.updated_at = now;
                push_bounded(
                    &mut thread.items,
                    ThreadItem::ToolCall {
                        item_id: item_id.clone(),
                        turn_id: turn_id.clone(),
                        tool_name: tool_name.clone(),
                        arguments: arguments.clone(),
                        output: None,
                        is_error: false,
                        completed: false,
                        timestamp: now,
                    },
                    MAX_ITEMS_PER_THREAD,
                );
                let task_id = format!("tool-{}", item_id.as_str());
                self.tasks.insert(
                    task_id.clone(),
                    SwarmTaskItem {
                        id: task_id,
                        thread_id: thread_id.as_str().to_owned(),
                        title: format!("Tool: {tool_name}"),
                        current_action: format!("Running {tool_name}"),
                        agent: "harness".to_owned(),
                        role: "harness".to_owned(),
                        status: TaskStatus::Running,
                        updated_at: now,
                    },
                );
            }
            HarnessEvent::ToolCallCompleted {
                thread_id,
                item_id,
                tool_name,
                output,
                is_error,
                ..
            } => {
                let thread = self.ensure_thread(thread_id, now);
                thread.summary.updated_at = now;
                if let Some(ThreadItem::ToolCall {
                    output: slot,
                    is_error: err_slot,
                    completed,
                    ..
                }) = thread.items.iter_mut().rev().find(|item| {
                    matches!(item, ThreadItem::ToolCall { item_id: id, .. } if id == item_id)
                }) {
                    *slot = Some(output.clone());
                    *err_slot = *is_error;
                    *completed = true;
                }
                let task_id = format!("tool-{}", item_id.as_str());
                if let Some(task) = self.tasks.get_mut(&task_id) {
                    task.status = if *is_error {
                        TaskStatus::Failed
                    } else {
                        TaskStatus::Done
                    };
                    task.current_action =
                        format!("{tool_name} finished ({} ms)", output.duration_ms);
                    task.updated_at = now;
                }
                if (tool_name.contains("diff")
                    || tool_name.contains("patch")
                    || tool_name.contains("edit"))
                    && !output.stdout.is_empty()
                {
                    if self.diffs.len() >= MAX_DIFF_ENTRIES {
                        self.diffs.pop_front();
                    }
                    self.diffs.push_back(DiffEntry {
                        id: item_id.as_str().to_owned(),
                        path: tool_name.clone(),
                        status: if *is_error {
                            "error".to_owned()
                        } else {
                            "modified".to_owned()
                        },
                        unified_diff: output.stdout.clone(),
                        updated_at: now,
                    });
                }
            }
            HarnessEvent::ApprovalRequested {
                thread_id,
                turn_id,
                request,
            } => {
                let thread = self.ensure_thread(thread_id, now);
                "Waiting on approval".clone_into(&mut thread.status_label);
                self.pending_approvals.insert(
                    request.id.as_str().to_owned(),
                    PendingApproval {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        request: request.clone(),
                    },
                );
                self.push_board_message(
                    "harness",
                    "harness",
                    format!("Approval requested: {}", request.summary),
                );
            }
            HarnessEvent::ApprovalResolved {
                thread_id,
                approval_id,
                decision,
                ..
            } => {
                self.pending_approvals.remove(approval_id.as_str());
                if let Some(thread) = self.threads.get_mut(thread_id.as_str()) {
                    "Moving".clone_into(&mut thread.status_label);
                }
                self.push_board_message(
                    "coordinator",
                    "coordinator",
                    format!("Approval {approval_id} resolved: {decision:?}"),
                );
            }
            HarnessEvent::ContextCompacted {
                thread_id,
                before_tokens,
                after_tokens,
                summary,
                ..
            } => {
                let thread = self.ensure_thread(thread_id, now);
                let note = format!(
                    "Context compacted: {before_tokens} -> {after_tokens} tokens{}",
                    summary
                        .as_deref()
                        .map_or_else(String::new, |s| format!(" ({s})"))
                );
                push_bounded(
                    &mut thread.items,
                    ThreadItem::SystemNote {
                        item_id: format!("compact-{}", uuid::Uuid::new_v4()),
                        text: note,
                        timestamp: now,
                    },
                    MAX_ITEMS_PER_THREAD,
                );
            }
            HarnessEvent::SwarmProgress {
                thread_id,
                sub_agent_id,
                role,
                status,
                message,
                ..
            } => {
                self.apply_swarm_progress(
                    thread_id,
                    sub_agent_id,
                    role,
                    status,
                    message.as_deref(),
                    now,
                );
            }
            HarnessEvent::TurnCompleted {
                thread_id,
                completed_at,
                ..
            } => {
                let thread = self.ensure_thread(thread_id, *completed_at);
                thread.active_turn_id = None;
                "Done".clone_into(&mut thread.status_label);
                thread.summary.updated_at = *completed_at;
                self.upsert_member("harness", "harness", "waiting", "Turn completed");
            }
            HarnessEvent::SessionUpdated {
                project_id,
                session_id,
                status,
                task_dag,
            } => {
                let mut matched = false;
                for project in &mut self.hierarchy.projects {
                    if &project.project.id != project_id {
                        continue;
                    }
                    for view in &mut project.sessions {
                        if &view.session.id == session_id {
                            view.session.status = *status;
                            view.session.task_dag = task_dag.clone();
                            view.session.updated_at = Utc::now();
                            matched = true;
                        }
                    }
                }
                if !matched {
                    self.push_board_message(
                        "coordinator",
                        "coordinator",
                        format!("Session {session_id} -> {}", status.as_str()),
                    );
                }
            }
            HarnessEvent::TurnFailed {
                thread_id,
                error,
                failed_at,
                ..
            } => {
                let thread = self.ensure_thread(thread_id, *failed_at);
                thread.active_turn_id = None;
                "Failed".clone_into(&mut thread.status_label);
                thread.summary.updated_at = *failed_at;
                push_bounded(
                    &mut thread.items,
                    ThreadItem::SystemNote {
                        item_id: format!("err-{}", uuid::Uuid::new_v4()),
                        text: format!("Turn failed: {error}"),
                        timestamp: *failed_at,
                    },
                    MAX_ITEMS_PER_THREAD,
                );
                self.upsert_member("harness", "harness", "waiting", error);
            }
            _ => {}
        }
    }

    fn apply_swarm_progress(
        &mut self,
        thread_id: &ThreadId,
        sub_agent_id: &SubAgentId,
        role: &str,
        status: &str,
        message: Option<&str>,
        now: DateTime<Utc>,
    ) {
        let agent_name = sub_agent_id.as_str();
        let action = message.unwrap_or(status);
        let lower = status.to_ascii_lowercase();
        let task_status = if lower.contains("done") || lower.contains("complete") {
            TaskStatus::Done
        } else if lower.contains("fail") || lower.contains("error") {
            TaskStatus::Failed
        } else if lower.contains("wait") || lower.contains("idle") {
            TaskStatus::Waiting
        } else {
            TaskStatus::Running
        };

        let task_id = format!("swarm-{}-{}", thread_id.as_str(), agent_name);
        self.tasks.insert(
            task_id.clone(),
            SwarmTaskItem {
                id: task_id,
                thread_id: thread_id.as_str().to_owned(),
                title: format!("{role}: {agent_name}"),
                current_action: action.to_owned(),
                agent: agent_name.to_owned(),
                role: role.to_owned(),
                status: task_status,
                updated_at: now,
            },
        );

        let member_state = match task_status {
            TaskStatus::Running => "working",
            TaskStatus::Waiting => "waiting",
            TaskStatus::Done => "done",
            TaskStatus::Failed => "failed",
        };
        self.upsert_member(agent_name, role, member_state, action);
        if let Some(msg) = message {
            self.push_board_message(agent_name, role, msg);
        }
    }

    fn ensure_thread(&mut self, thread_id: &ThreadId, ts: DateTime<Utc>) -> &mut ThreadView {
        let key = thread_id.as_str().to_owned();
        let workspace = self.workspace.clone();
        self.threads.entry(key).or_insert_with(|| ThreadView {
            summary: ThreadSummary {
                thread_id: thread_id.clone(),
                title: None,
                workspace_dir: workspace,
                created_at: ts,
                updated_at: ts,
                turn_count: 0,
            },
            status_label: "Moving".to_owned(),
            active_turn_id: None,
            items: Vec::new(),
        })
    }

    fn upsert_member(&mut self, name: &str, role: &str, state: &str, current_action: &str) {
        self.members
            .entry(name.to_owned())
            .and_modify(|member| {
                role.clone_into(&mut member.role);
                state.clone_into(&mut member.state);
                current_action.clone_into(&mut member.current_action);
                member.steps_used = member.steps_used.saturating_add(1);
            })
            .or_insert_with(|| TeamMember {
                id: name.to_owned(),
                name: name.to_owned(),
                role: role.to_owned(),
                model: "harness-default".to_owned(),
                state: state.to_owned(),
                current_action: current_action.to_owned(),
                steps_used: 1,
                steps_budget: 50,
                tokens_used: 0,
                tokens_budget: 200_000,
            });
    }
}

fn push_bounded<T>(vec: &mut Vec<T>, item: T, max_len: usize) {
    if vec.len() >= max_len {
        vec.remove(0);
    }
    vec.push(item);
}

#[derive(Debug)]
pub struct RuntimeMetrics {
    started_at: Instant,
    connected_clients: AtomicUsize,
    request_counter: AtomicU64,
}

impl Default for RuntimeMetrics {
    fn default() -> Self {
        Self {
            started_at: Instant::now(),
            connected_clients: AtomicUsize::new(0),
            request_counter: AtomicU64::new(1),
        }
    }
}

impl RuntimeMetrics {
    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub fn client_connected(&self) -> usize {
        self.connected_clients.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn client_disconnected(&self) -> usize {
        self.connected_clients
            .fetch_sub(1, Ordering::Relaxed)
            .saturating_sub(1)
    }

    pub fn connected_clients(&self) -> usize {
        self.connected_clients.load(Ordering::Relaxed)
    }

    pub fn next_internal_id(&self) -> String {
        let id = self.request_counter.fetch_add(1, Ordering::Relaxed);
        format!("desktop-{id}")
    }
}
