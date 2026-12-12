mod connectors;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_core::{
    AuthResolver, ChatMessage, CompletionRequest, ContextCompactor, JsonlSessionStore, LlmProvider,
    SessionRecord, SkillLoader, StreamEvent, ToolCallRequest, ToolContext, ToolRegistry,
    truncate_head_tail,
};
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ConnectorStatus, HarnessEvent, ItemId,
    McpServerConfig, ThreadCreateParams, ThreadId, ThreadListParams, ThreadSummary,
    ToolOutputEnvelope, TurnId,
};
use chrono::Utc;
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};

use crate::approval::ApprovalBroker;
use crate::error::HarnessError;
use crate::hierarchy::HierarchyService;
use crate::policy::{PolicyDecision, PolicyEngine};

#[derive(Debug, Clone)]
pub struct HarnessConfig {
    pub default_model: String,
    pub max_tool_steps: usize,
    pub max_output_bytes: usize,
    pub max_output_lines: usize,
    pub workspace_dir: PathBuf,
}

impl HarnessConfig {
    pub fn new(workspace_dir: PathBuf, default_model: impl Into<String>) -> Self {
        Self {
            default_model: default_model.into(),
            max_tool_steps: 16,
            max_output_bytes: 32 * 1024,
            max_output_lines: 400,
            workspace_dir,
        }
    }
}

pub struct HarnessRuntime {
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    policy: Arc<PolicyEngine>,
    approvals: Arc<ApprovalBroker>,
    sessions: JsonlSessionStore,
    compactor: ContextCompactor,
    auth_resolver: Option<Arc<AuthResolver>>,
    mcp_servers: Mutex<Vec<McpServerConfig>>,
    active_turns: Mutex<HashMap<TurnId, watch::Sender<bool>>>,
    hierarchy: Option<Arc<HierarchyService>>,
    event_tx: broadcast::Sender<HarnessEvent>,
    config: HarnessConfig,
}

impl std::fmt::Debug for HarnessRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessRuntime")
            .field("config", &self.config)
            .field("tools", &self.tools)
            .finish_non_exhaustive()
    }
}

impl HarnessRuntime {
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        tools: Arc<ToolRegistry>,
        policy: Arc<PolicyEngine>,
        approvals: Arc<ApprovalBroker>,
        sessions: JsonlSessionStore,
        compactor: ContextCompactor,
        config: HarnessConfig,
    ) -> Self {
        let (event_tx, _) = broadcast::channel(512);
        Self {
            provider,
            tools,
            policy,
            approvals,
            sessions,
            compactor,
            auth_resolver: None,
            mcp_servers: Mutex::new(Vec::new()),
            active_turns: Mutex::new(HashMap::new()),
            hierarchy: None,
            event_tx,
            config,
        }
    }

    pub fn with_hierarchy_store(mut self, store: agent_core::HierarchyStore) -> Self {
        self.hierarchy = Some(Arc::new(HierarchyService::new(store)));
        self
    }

    pub fn hierarchy(&self) -> Option<&Arc<HierarchyService>> {
        self.hierarchy.as_ref()
    }

    pub fn with_auth_resolver(mut self, resolver: Arc<AuthResolver>) -> Self {
        self.auth_resolver = Some(resolver);
        self
    }

    pub fn with_mcp_servers(mut self, servers: Vec<McpServerConfig>) -> Self {
        self.mcp_servers = Mutex::new(servers);
        self
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HarnessEvent> {
        self.event_tx.subscribe()
    }

    pub fn event_sender(&self) -> &broadcast::Sender<HarnessEvent> {
        &self.event_tx
    }

    pub fn policy(&self) -> &Arc<PolicyEngine> {
        &self.policy
    }

    pub fn approvals(&self) -> &Arc<ApprovalBroker> {
        &self.approvals
    }

    pub fn tools(&self) -> &Arc<ToolRegistry> {
        &self.tools
    }

    pub fn provider(&self) -> &Arc<dyn LlmProvider> {
        &self.provider
    }

    pub fn config(&self) -> &HarnessConfig {
        &self.config
    }

    pub fn create_thread(&self, params: ThreadCreateParams) -> Result<ThreadSummary, HarnessError> {
        let now = Utc::now();
        let thread_id = ThreadId::new_v4();
        let summary = ThreadSummary {
            thread_id: thread_id.clone(),
            title: params.title.clone(),
            workspace_dir: params
                .workspace_dir
                .or_else(|| Some(self.config.workspace_dir.to_string_lossy().into_owned())),
            created_at: now,
            updated_at: now,
            turn_count: 0,
        };
        self.sessions.create_thread(summary.clone())?;

        let event = HarnessEvent::ThreadCreated {
            thread_id,
            title: params.title,
            created_at: now,
        };
        let _ = self.event_tx.send(event);
        Ok(summary)
    }

    pub fn list_threads(
        &self,
        params: &ThreadListParams,
    ) -> Result<Vec<ThreadSummary>, HarnessError> {
        let mut threads = self.sessions.list_threads()?;
        if let Some(limit) = params.limit {
            threads.truncate(limit);
        }
        Ok(threads)
    }

    pub fn resume_thread(
        &self,
        thread_id: &ThreadId,
    ) -> Result<(ThreadSummary, Vec<SessionRecord>), HarnessError> {
        Ok(self.sessions.resume_thread(thread_id)?)
    }

    pub fn cancel_turn(&self, turn_id: &TurnId) -> bool {
        let sender = self
            .active_turns
            .lock()
            .ok()
            .and_then(|guard| guard.get(turn_id).cloned());
        match sender {
            Some(tx) => tx.send(true).is_ok(),
            None => false,
        }
    }

    pub fn resolve_approval(&self, approval_id: &ApprovalId, decision: ApprovalDecision) -> bool {
        self.approvals.resolve(approval_id, decision)
    }

    pub fn connector_statuses(&self) -> Vec<ConnectorStatus> {
        self.auth_resolver
            .as_ref()
            .map_or_else(Vec::new, |resolver| resolver.connector_statuses())
    }

    pub fn list_mcp_servers(&self, include_disabled: bool) -> Vec<McpServerConfig> {
        self.mcp_servers
            .lock()
            .map(|guard| {
                guard
                    .iter()
                    .filter(|srv| include_disabled || srv.enabled)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn toggle_mcp_server(
        &self,
        name: &str,
        enabled: bool,
    ) -> Result<McpServerConfig, HarnessError> {
        let (toggled, all) = {
            let mut guard = self
                .mcp_servers
                .lock()
                .map_err(|_| HarnessError::InvalidState("mcp_servers lock poisoned".to_owned()))?;
            let srv = guard.iter_mut().find(|s| s.name == name).ok_or_else(|| {
                HarnessError::InvalidState(format!("unknown MCP server `{name}`"))
            })?;
            srv.enabled = enabled;
            (srv.clone(), guard.clone())
        };
        self.persist_mcp_servers(&all)?;
        Ok(toggled)
    }

    pub async fn execute_tool_with_policy(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        arguments: Value,
    ) -> Result<ToolOutputEnvelope, HarnessError> {
        let tool = self
            .tools
            .get(tool_name)
            .ok_or_else(|| agent_core::CoreError::ToolNotFound(tool_name.to_owned()))?;

        let decision = self.evaluate_tool_policy(tool.approval_kind(), tool_name, &arguments);

        match decision {
            PolicyDecision::Allow => {}
            PolicyDecision::Deny { reason } => {
                return Err(HarnessError::PolicyDenied {
                    action: tool_name.to_owned(),
                    reason,
                });
            }
            PolicyDecision::RequireApproval {
                kind,
                summary,
                details,
            } => {
                let approval_decision = self
                    .approvals
                    .request_approval(thread_id, turn_id, kind, summary, details, &self.event_tx)
                    .await?;
                if let ApprovalDecision::Deny { reason } = approval_decision {
                    return Err(HarnessError::ApprovalDenied {
                        approval_id: ApprovalId::new_v4(),
                        reason,
                    });
                }
            }
        }

        let started_event = HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            arguments: arguments.clone(),
        };
        let _ = self.event_tx.send(started_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(started_event));

        let ctx = ToolContext::new(
            self.config.workspace_dir.clone(),
            thread_id.clone(),
            turn_id.clone(),
        );

        let (envelope, is_error) = match tool.execute(arguments, &ctx).await {
            Ok(raw) => (self.bound_tool_output(raw), false),
            Err(err) => {
                let err_env =
                    ToolOutputEnvelope::from_output(Some(1), 0, String::new(), err.to_string());
                (self.bound_tool_output(err_env), true)
            }
        };

        let completed_event = HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            output: envelope.clone(),
            is_error,
        };
        let _ = self.event_tx.send(completed_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(completed_event));

        Ok(envelope)
    }

    pub async fn run_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
        model_override: Option<String>,
    ) -> Result<String, HarnessError> {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        {
            let mut guard = self
                .active_turns
                .lock()
                .map_err(|_| HarnessError::InvalidState("active_turns lock poisoned".to_owned()))?;
            guard.insert(turn_id.clone(), cancel_tx);
        }

        let result = self
            .run_turn_inner(thread_id, turn_id, input, model_override, cancel_rx)
            .await;

        if let Ok(mut guard) = self.active_turns.lock() {
            guard.remove(turn_id);
        }

        match &result {
            Ok(_) => {
                let completed = HarnessEvent::TurnCompleted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    completed_at: Utc::now(),
                };
                let _ = self.event_tx.send(completed.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(completed));
            }
            Err(err) => {
                let failed = HarnessEvent::TurnFailed {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    error: err.to_string(),
                    failed_at: Utc::now(),
                };
                let _ = self.event_tx.send(failed.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(failed));
            }
        }

        result
    }

    #[allow(clippy::too_many_lines)]
    async fn run_turn_inner(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
        model_override: Option<String>,
        cancel_rx: watch::Receiver<bool>,
    ) -> Result<String, HarnessError> {
        let started = HarnessEvent::TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            started_at: Utc::now(),
        };
        let _ = self.event_tx.send(started.clone());
        self.sessions
            .append(thread_id, &SessionRecord::Event(started))?;

        let records = self.sessions.load(thread_id)?;
        let mut messages: Vec<ChatMessage> = records
            .into_iter()
            .filter_map(|rec| match rec {
                SessionRecord::Message(msg) => Some(msg),
                _ => None,
            })
            .collect();

        let user_msg = ChatMessage::user(input);
        self.sessions
            .append(thread_id, &SessionRecord::Message(user_msg.clone()))?;
        messages.push(user_msg);

        let rules = SkillLoader::load_workspace_rules(&self.config.workspace_dir)?;
        let system_prompt = if rules.is_empty() {
            None
        } else {
            Some(rules.combined())
        };

        let model = model_override.unwrap_or_else(|| self.config.default_model.clone());
        let tool_specs = self.tools.list_specs();

        for _step in 0..self.config.max_tool_steps {
            if *cancel_rx.borrow() {
                return Err(HarnessError::TurnCancelled {
                    turn_id: turn_id.clone(),
                });
            }

            let compaction = self.compactor.compact(system_prompt.as_deref(), &messages);
            if compaction.compacted {
                messages = compaction.messages;
                let event = HarnessEvent::ContextCompacted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    before_tokens: compaction.before_tokens,
                    after_tokens: compaction.after_tokens,
                    summary: compaction.summary,
                };
                let _ = self.event_tx.send(event.clone());
                self.sessions
                    .append(thread_id, &SessionRecord::Event(event))?;
            }

            let req = CompletionRequest {
                model: model.clone(),
                system: system_prompt.clone(),
                messages: messages.clone(),
                tools: tool_specs.clone(),
                max_tokens: None,
                temperature: None,
            };

            let mut stream = self.provider.stream_completion(req).await?;
            let text_item_id = ItemId::new_v4();
            let mut assistant_text = String::new();
            let mut tool_calls: Vec<ToolCallRequest> = Vec::new();

            while let Some(item) = stream.next().await {
                if *cancel_rx.borrow() {
                    return Err(HarnessError::TurnCancelled {
                        turn_id: turn_id.clone(),
                    });
                }
                match item? {
                    StreamEvent::TextDelta(delta) => {
                        assistant_text.push_str(&delta);
                        let _ = self.event_tx.send(HarnessEvent::TextDelta {
                            thread_id: thread_id.clone(),
                            turn_id: turn_id.clone(),
                            item_id: text_item_id.clone(),
                            delta,
                        });
                    }
                    StreamEvent::ToolCall(call) => {
                        tool_calls.push(call);
                    }
                    StreamEvent::Usage(_) | StreamEvent::Finished { .. } | _ => {}
                }
            }

            let mut assistant_msg = ChatMessage::assistant(assistant_text.clone());
            assistant_msg.tool_calls.clone_from(&tool_calls);
            self.sessions
                .append(thread_id, &SessionRecord::Message(assistant_msg.clone()))?;
            messages.push(assistant_msg);

            if tool_calls.is_empty() {
                return Ok(assistant_text);
            }

            for call in tool_calls {
                if *cancel_rx.borrow() {
                    return Err(HarnessError::TurnCancelled {
                        turn_id: turn_id.clone(),
                    });
                }
                let item_id = ItemId::new(call.id.clone());
                let envelope = self
                    .execute_tool_with_policy(
                        thread_id,
                        turn_id,
                        &item_id,
                        &call.name,
                        call.arguments,
                    )
                    .await?;
                let content = serde_json::to_string(&envelope)?;
                let tool_msg = ChatMessage::tool_result(call.id, call.name, content);
                self.sessions
                    .append(thread_id, &SessionRecord::Message(tool_msg.clone()))?;
                messages.push(tool_msg);
            }
        }

        Err(HarnessError::MaxStepsExceeded {
            max_steps: self.config.max_tool_steps,
        })
    }

    fn evaluate_tool_policy(
        &self,
        approval_kind: Option<ApprovalKind>,
        tool_name: &str,
        arguments: &Value,
    ) -> PolicyDecision {
        match approval_kind {
            Some(ApprovalKind::FileWrite) => {
                let path = arguments
                    .get("path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                match path {
                    Some(p) => self.policy.evaluate_file_write(&p),
                    None => PolicyDecision::Deny {
                        reason: format!("tool `{tool_name}` missing required `path` argument"),
                    },
                }
            }
            Some(ApprovalKind::ShellCommand) => {
                let cmd = arguments
                    .get("command")
                    .or_else(|| arguments.get("cmd"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.policy.evaluate_shell(cmd)
            }
            Some(ApprovalKind::NetworkAccess) => {
                let url = arguments
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.policy.evaluate_network(url)
            }
            Some(ApprovalKind::McpTool) => {
                let server = arguments
                    .get("server")
                    .and_then(Value::as_str)
                    .unwrap_or("mcp");
                self.policy.evaluate_mcp_tool(server, tool_name, arguments)
            }
            None => {
                if let Some(path_str) = arguments.get("path").and_then(Value::as_str) {
                    self.policy.evaluate_file_read(&PathBuf::from(path_str))
                } else {
                    PolicyDecision::Allow
                }
            }
            _ => PolicyDecision::RequireApproval {
                kind: ApprovalKind::McpTool,
                summary: format!("Invoke tool `{tool_name}`"),
                details: json!({ "tool": tool_name, "arguments": arguments }),
            },
        }
    }

    fn bound_tool_output(&self, mut env: ToolOutputEnvelope) -> ToolOutputEnvelope {
        let out_t = truncate_head_tail(
            &env.stdout,
            self.config.max_output_bytes,
            self.config.max_output_lines,
        );
        let err_t = truncate_head_tail(
            &env.stderr,
            self.config.max_output_bytes,
            self.config.max_output_lines,
        );
        env.truncated = env.truncated || out_t.truncated || err_t.truncated;
        env.total_bytes = out_t.total_bytes.saturating_add(err_t.total_bytes);
        env.total_lines = out_t.total_lines.saturating_add(err_t.total_lines);
        env.stdout = out_t.content;
        env.stderr = err_t.content;
        env
    }
}
