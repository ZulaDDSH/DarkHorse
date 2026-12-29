mod policy;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agent_core::{
    ChatMessage, CompletionRequest, ContextCompactor, CoreError, LlmProvider, ProviderBudgetStore,
    StreamEvent, ToolCallRequest, ToolContext, ToolRegistry, estimate_model_cost_micro_usd,
    infer_provider_budget_key, is_truncated_stop, truncate_head_tail,
};
use agent_harness::{
    ApprovalBroker, HarnessError, PolicyDecision, PolicyEngine, SPAWN_SUBAGENT_TOOL_NAME,
    SPAWN_TEAM_TOOL_NAME,
};
use agent_protocol::{
    AccessMode, ApprovalDecision, ApprovalId, BaselineSandbox, HarnessEvent, ItemId,
    ProviderQuotaSnapshot, ThreadId, ToolOutputEnvelope, TurnId,
};
use chrono::Utc;
use futures_util::StreamExt as _;
use serde_json::Value;
use tokio::sync::{Semaphore, broadcast};
use tokio::task::JoinSet;

use crate::coordinator::policy::{
    evaluate_tool_decision, narrow_to_baseline, synthesize_explorer_findings,
};
use crate::error::SwarmError;
use crate::types::{AgentRole, SubAgentResult, SubAgentTask, SwarmBudget, SwarmPlan, SwarmReport};

pub use policy::derive_child_policy;

/// A cut-off or empty reply fails the step before any of its tools run.
fn incomplete_reply(
    stop_reason: Option<String>,
    text: &str,
    tool_calls: &[ToolCallRequest],
) -> Option<HarnessError> {
    if let Some(stop_reason) = stop_reason.filter(|reason| is_truncated_stop(reason)) {
        return Some(HarnessError::ResponseTruncated {
            stop_reason,
            detail: "the sub-agent's reply is incomplete".to_owned(),
        });
    }
    (tool_calls.is_empty() && text.trim().is_empty()).then_some(HarnessError::EmptyResponse)
}

fn is_recoverable_tool_error(err: &SwarmError) -> bool {
    matches!(
        err,
        SwarmError::PolicyViolation { .. }
            | SwarmError::Harness(
                HarnessError::PolicyDenied { .. }
                    | HarnessError::ApprovalDenied { .. }
                    | HarnessError::ApprovalTimedOut { .. }
                    | HarnessError::ApprovalChannelClosed { .. }
                    | HarnessError::Core(CoreError::ToolNotFound(_))
            )
            | SwarmError::Core(CoreError::ToolNotFound(_))
    )
}

type AccessModeProvider = Arc<dyn Fn() -> AccessMode + Send + Sync>;
type BudgetProvider = Arc<dyn Fn() -> SwarmBudget + Send + Sync>;

#[derive(Clone)]
pub struct SwarmCoordinator {
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    parent_policy: Arc<PolicyEngine>,
    approvals: Arc<ApprovalBroker>,
    event_tx: broadcast::Sender<HarnessEvent>,
    budgets: Option<Arc<ProviderBudgetStore>>,
    access_mode_provider: Option<AccessModeProvider>,
    budget_provider: Option<BudgetProvider>,
    default_model: String,
    max_output_bytes: usize,
    max_output_lines: usize,
}

impl std::fmt::Debug for SwarmCoordinator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SwarmCoordinator")
            .field("default_model", &self.default_model)
            .field("tools", &self.tools)
            .finish_non_exhaustive()
    }
}

impl SwarmCoordinator {
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        tools: Arc<ToolRegistry>,
        parent_policy: Arc<PolicyEngine>,
        approvals: Arc<ApprovalBroker>,
        event_tx: broadcast::Sender<HarnessEvent>,
        default_model: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            tools,
            parent_policy,
            approvals,
            event_tx,
            budgets: None,
            access_mode_provider: None,
            budget_provider: None,
            default_model: default_model.into(),
            max_output_bytes: 32 * 1024,
            max_output_lines: 400,
        }
    }

    pub fn with_budget_store(mut self, budgets: Arc<ProviderBudgetStore>) -> Self {
        self.budgets = Some(budgets);
        self
    }

    pub fn with_access_mode_provider(
        mut self,
        provider: Arc<dyn Fn() -> AccessMode + Send + Sync>,
    ) -> Self {
        self.access_mode_provider = Some(provider);
        self
    }

    pub fn with_budget_provider(
        mut self,
        provider: Arc<dyn Fn() -> SwarmBudget + Send + Sync>,
    ) -> Self {
        self.budget_provider = Some(provider);
        self
    }

    pub fn default_budget(&self) -> SwarmBudget {
        self.budget_provider
            .as_ref()
            .map_or_else(SwarmBudget::default, |f| f())
    }

    pub fn with_workspace_root(
        &self,
        workspace_root: std::path::PathBuf,
    ) -> Result<Self, SwarmError> {
        let mut policy_cfg = self.parent_policy.policy().clone();
        policy_cfg.workspace_root = workspace_root;
        let engine = PolicyEngine::new(policy_cfg)?;
        let mut cloned = self.clone();
        cloned.parent_policy = Arc::new(engine);
        Ok(cloned)
    }

    /// Clones the coordinator with its parent policy narrowed by a project's
    /// baseline sandbox.
    pub fn with_baseline_sandbox(&self, baseline: &BaselineSandbox) -> Result<Self, SwarmError> {
        let mut policy_cfg = self.parent_policy.policy().clone();
        narrow_to_baseline(&mut policy_cfg, baseline);
        let engine = PolicyEngine::new(policy_cfg)?;
        let mut cloned = self.clone();
        cloned.parent_policy = Arc::new(engine);
        Ok(cloned)
    }

    pub fn live_access_mode(&self) -> Option<AccessMode> {
        self.access_mode_provider.as_ref().map(|f| f())
    }

    pub async fn run_subagent(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: SubAgentTask,
        context_prefix: String,
        budget: SwarmBudget,
    ) -> Result<SubAgentResult, SwarmError> {
        budget.validate()?;
        let timeout_ms = budget.timeout_ms;
        let total_tokens = Arc::new(AtomicU64::new(0));
        tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            self.run_single_agent(
                thread_id,
                turn_id,
                task,
                context_prefix,
                budget,
                total_tokens,
            ),
        )
        .await
        .map_err(|_| SwarmError::Timeout { timeout_ms })?
    }

    pub async fn run_subagents_parallel(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        tasks: Vec<SubAgentTask>,
        context_prefix: String,
        budget: SwarmBudget,
    ) -> Result<Vec<SubAgentResult>, SwarmError> {
        budget.validate()?;
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        let timeout_ms = budget.timeout_ms;
        let total_tokens = Arc::new(AtomicU64::new(0));
        tokio::time::timeout(Duration::from_millis(timeout_ms), async {
            let semaphore = Arc::new(Semaphore::new(budget.max_concurrency));
            let mut join_set: JoinSet<Result<(usize, SubAgentResult), SwarmError>> = JoinSet::new();

            for (idx, task) in tasks.into_iter().enumerate() {
                let coordinator = self.clone();
                let sem = Arc::clone(&semaphore);
                let tid = thread_id.clone();
                let turn = turn_id.clone();
                let ctx = context_prefix.clone();
                let tokens = Arc::clone(&total_tokens);

                join_set.spawn(async move {
                    let _permit =
                        sem.acquire_owned()
                            .await
                            .map_err(|_| SwarmError::ConcurrencyLimit {
                                max_concurrency: budget.max_concurrency,
                            })?;
                    let res = coordinator
                        .run_single_agent(&tid, &turn, task, ctx, budget, tokens)
                        .await?;
                    Ok((idx, res))
                });
            }

            let mut indexed = Vec::new();
            while let Some(joined) = join_set.join_next().await {
                match joined {
                    Ok(Ok(pair)) => indexed.push(pair),
                    Ok(Err(err)) => {
                        join_set.abort_all();
                        return Err(err);
                    }
                    Err(join_err) => {
                        join_set.abort_all();
                        return Err(SwarmError::TaskJoin(join_err.to_string()));
                    }
                }
            }

            indexed.sort_by_key(|(idx, _)| *idx);
            Ok(indexed.into_iter().map(|(_, res)| res).collect())
        })
        .await
        .map_err(|_| SwarmError::Timeout { timeout_ms })?
    }

    pub async fn run_plan(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        plan: SwarmPlan,
    ) -> Result<SwarmReport, SwarmError> {
        self.run_plan_metered(thread_id, turn_id, plan, Arc::new(AtomicU64::new(0)))
            .await
    }

    /// Like [`Self::run_plan`], but accumulates spent tokens into
    /// `total_tokens` so callers can account for runs that fail or time out.
    pub async fn run_plan_metered(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        plan: SwarmPlan,
        total_tokens: Arc<AtomicU64>,
    ) -> Result<SwarmReport, SwarmError> {
        plan.budget.validate()?;
        let timeout_ms = plan.budget.timeout_ms;

        tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            self.run_plan_inner(thread_id, turn_id, plan, total_tokens),
        )
        .await
        .map_err(|_| SwarmError::Timeout { timeout_ms })?
    }

    async fn run_plan_inner(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        plan: SwarmPlan,
        total_tokens: Arc<AtomicU64>,
    ) -> Result<SwarmReport, SwarmError> {
        let budget = plan.budget;

        let explorer_results = self
            .run_explorers(
                thread_id,
                turn_id,
                &plan.objective,
                plan.explorers,
                budget,
                Arc::clone(&total_tokens),
            )
            .await?;

        let synthesis = synthesize_explorer_findings(&plan.objective, &explorer_results);

        let implementer_result = if let Some(task) = plan.implementer {
            let res = self
                .run_single_agent(
                    thread_id,
                    turn_id,
                    task,
                    synthesis.clone(),
                    budget,
                    Arc::clone(&total_tokens),
                )
                .await?;
            Some(res)
        } else {
            None
        };

        let verifier_result = if let Some(task) = plan.verifier {
            let mut verify_ctx = synthesis;
            if let Some(imp) = &implementer_result {
                verify_ctx.push_str("\n\nImplementer summary:\n");
                verify_ctx.push_str(&imp.summary);
            }
            let res = self
                .run_single_agent(
                    thread_id,
                    turn_id,
                    task,
                    verify_ctx,
                    budget,
                    Arc::clone(&total_tokens),
                )
                .await?;
            Some(res)
        } else {
            None
        };

        let succeeded = explorer_results.iter().all(|r| r.succeeded)
            && implementer_result.as_ref().is_none_or(|r| r.succeeded)
            && verifier_result.as_ref().is_none_or(|r| r.succeeded);

        Ok(SwarmReport {
            objective: plan.objective,
            explorer_results,
            implementer_result,
            verifier_result,
            total_tokens: total_tokens.load(Ordering::Relaxed),
            succeeded,
        })
    }

    async fn run_explorers(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        objective: &str,
        tasks: Vec<SubAgentTask>,
        budget: SwarmBudget,
        total_tokens: Arc<AtomicU64>,
    ) -> Result<Vec<SubAgentResult>, SwarmError> {
        if tasks.is_empty() {
            return Ok(Vec::new());
        }

        let semaphore = Arc::new(Semaphore::new(budget.max_concurrency));
        let mut join_set: JoinSet<Result<(usize, SubAgentResult), SwarmError>> = JoinSet::new();

        for (idx, mut task) in tasks.into_iter().enumerate() {
            task.role = AgentRole::Explorer;
            let coordinator = self.clone();
            let sem = Arc::clone(&semaphore);
            let tid = thread_id.clone();
            let turn = turn_id.clone();
            let shared_ctx = format!("Swarm objective: {objective}");
            let tokens = Arc::clone(&total_tokens);

            join_set.spawn(async move {
                let _permit =
                    sem.acquire_owned()
                        .await
                        .map_err(|_| SwarmError::ConcurrencyLimit {
                            max_concurrency: budget.max_concurrency,
                        })?;
                let res = coordinator
                    .run_single_agent(&tid, &turn, task, shared_ctx, budget, tokens)
                    .await?;
                Ok((idx, res))
            });
        }

        let mut indexed = Vec::new();
        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok(Ok(pair)) => indexed.push(pair),
                Ok(Err(err)) => {
                    join_set.abort_all();
                    return Err(err);
                }
                Err(join_err) => {
                    join_set.abort_all();
                    return Err(SwarmError::TaskJoin(join_err.to_string()));
                }
            }
        }

        indexed.sort_by_key(|(idx, _)| *idx);
        Ok(indexed.into_iter().map(|(_, res)| res).collect())
    }

    #[allow(clippy::too_many_lines)]
    async fn run_single_agent(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: SubAgentTask,
        context_prefix: String,
        budget: SwarmBudget,
        total_tokens: Arc<AtomicU64>,
    ) -> Result<SubAgentResult, SwarmError> {
        let child_policy_cfg =
            derive_child_policy(self.parent_policy.policy(), task.role, &task.scope)?;
        let child_policy = PolicyEngine::new(child_policy_cfg)?;

        self.emit_progress(
            thread_id,
            turn_id,
            &task,
            "running",
            Some(task.objective.clone()),
        );

        let system_prompt = format!(
            "You are a {} sub-agent in DarkHorse.\n{}\nStay strictly within your assigned scope.",
            task.role.as_str(),
            context_prefix
        );
        let mut messages = vec![ChatMessage::user(task.objective.clone())];
        let model = task
            .model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map_or_else(|| self.default_model.clone(), str::to_owned);
        let mut tool_specs = self.tools.list_specs();
        tool_specs.retain(|spec| {
            spec.name != SPAWN_SUBAGENT_TOOL_NAME && spec.name != SPAWN_TEAM_TOOL_NAME
        });
        let tool_spec_tokens = serde_json::to_string(&tool_specs)
            .map(|raw| ContextCompactor::estimate_tokens(&raw))
            .unwrap_or_default();

        let mut steps_used = 0usize;
        let mut agent_tokens = 0u64;

        for _ in 0..budget.max_steps_per_agent {
            steps_used += 1;

            let req = CompletionRequest {
                model: model.clone(),
                system: Some(system_prompt.clone()),
                messages: messages.clone(),
                tools: tool_specs.clone(),
                max_tokens: None,
                temperature: None,
                reasoning_effort: None,
                session_id: None,
                access_mode: None,
            };

            let mut budget_reservation = if let Some(budgets) = &self.budgets {
                let kind = self.provider.provider_kind();
                let fallback = match &kind {
                    agent_protocol::ProviderKind::Anthropic => "anthropic",
                    agent_protocol::ProviderKind::OpenAi => "openai",
                    agent_protocol::ProviderKind::OpenAiCompatible => "openai_compatible",
                    agent_protocol::ProviderKind::Custom(name) => name.as_str(),
                    _ => "default",
                };
                let key = infer_provider_budget_key(&model, fallback);
                Some((Arc::clone(budgets), budgets.begin_call(&key, 1)?))
            } else {
                None
            };

            let mut stream = match self.provider.stream_completion(req).await {
                Ok(stream) => stream,
                Err(err) => {
                    if let Some((store, res)) = budget_reservation.take() {
                        store.release_reservation(res);
                    }
                    return Err(err.into());
                }
            };
            let mut text_buf = String::new();
            let mut tool_calls: Vec<ToolCallRequest> = Vec::new();
            let mut reported_usage = 0u64;
            let mut stop_reason: Option<String> = None;

            while let Some(item) = stream.next().await {
                let ev = match item {
                    Ok(ev) => ev,
                    Err(err) => {
                        if let Some((store, res)) = budget_reservation.take() {
                            store.release_reservation(res);
                        }
                        return Err(err.into());
                    }
                };
                match ev {
                    StreamEvent::TextDelta(delta) => text_buf.push_str(&delta),
                    StreamEvent::ToolCall(call) => tool_calls.push(call),
                    StreamEvent::Usage(usage) => {
                        reported_usage = reported_usage.max(usage.total_tokens);
                        let resolved_cost = usage
                            .cost_micro_usd
                            .or_else(|| {
                                estimate_model_cost_micro_usd(
                                    &model,
                                    usage.input_tokens,
                                    usage.output_tokens,
                                )
                            })
                            .unwrap_or(0);
                        let total = usage.input_tokens.saturating_add(usage.output_tokens);
                        let outcome = if let Some((store, res)) = budget_reservation.take() {
                            store.commit_reservation(res, total, resolved_cost).ok()
                        } else if let Some(budgets) = &self.budgets {
                            let kind = self.provider.provider_kind();
                            let fallback = match &kind {
                                agent_protocol::ProviderKind::Anthropic => "anthropic",
                                agent_protocol::ProviderKind::OpenAi => "openai",
                                agent_protocol::ProviderKind::OpenAiCompatible => {
                                    "openai_compatible"
                                }
                                agent_protocol::ProviderKind::Custom(name) => name.as_str(),
                                _ => "default",
                            };
                            let key = infer_provider_budget_key(&model, fallback);
                            budgets.record_usage(&key, total, resolved_cost).ok()
                        } else {
                            None
                        };
                        if let Some(outcome) = outcome
                            && outcome.emit_warning
                        {
                            self.emit_budget_warning(outcome.snapshot);
                        }
                    }
                    StreamEvent::Finished {
                        stop_reason: reason,
                    } => stop_reason = reason.or(stop_reason),
                    _ => {}
                }
            }
            if let Some((store, res)) = budget_reservation.take() {
                store.release_reservation(res);
            }

            let step_tokens = if reported_usage > 0 {
                reported_usage
            } else {
                let request_tokens =
                    ContextCompactor::estimate_total_tokens(Some(&system_prompt), &messages)
                        .saturating_add(tool_spec_tokens);
                u64::try_from(
                    request_tokens.saturating_add(ContextCompactor::estimate_tokens(&text_buf)),
                )
                .unwrap_or(u64::MAX)
            };

            agent_tokens = agent_tokens.saturating_add(step_tokens);
            let new_total = total_tokens
                .fetch_add(step_tokens, Ordering::Relaxed)
                .saturating_add(step_tokens);
            if new_total > budget.max_total_tokens {
                self.emit_progress(
                    thread_id,
                    turn_id,
                    &task,
                    "failed",
                    Some("token budget exceeded".to_owned()),
                );
                return Err(SwarmError::BudgetExceeded {
                    kind: "tokens".to_owned(),
                    limit: budget.max_total_tokens,
                    observed: new_total,
                });
            }

            if let Some(err) = incomplete_reply(stop_reason, &text_buf, &tool_calls) {
                let err = SwarmError::from(err);
                self.emit_progress(thread_id, turn_id, &task, "failed", Some(err.to_string()));
                return Err(err);
            }

            let mut assistant_msg = ChatMessage::assistant(text_buf.clone());
            assistant_msg.tool_calls.clone_from(&tool_calls);
            messages.push(assistant_msg);

            if tool_calls.is_empty() {
                self.emit_progress(
                    thread_id,
                    turn_id,
                    &task,
                    "completed",
                    Some(truncate_head_tail(&text_buf, 160, 2).content),
                );
                return Ok(SubAgentResult {
                    id: task.id,
                    role: task.role,
                    summary: text_buf,
                    steps_used,
                    tokens_used: agent_tokens,
                    succeeded: true,
                });
            }

            for call in tool_calls {
                let executed = self
                    .execute_sub_agent_tool(
                        thread_id,
                        turn_id,
                        &task,
                        &child_policy,
                        &call.id,
                        &call.name,
                        call.arguments,
                    )
                    .await;
                let envelope = match executed {
                    Ok(envelope) => envelope,
                    Err(err) if is_recoverable_tool_error(&err) => {
                        self.rejected_tool_envelope(thread_id, turn_id, &call.id, &call.name, &err)
                    }
                    Err(err) => return Err(err),
                };
                let content = serde_json::to_string(&envelope)?;
                messages.push(ChatMessage::tool_result(call.id, call.name, content));
            }
        }

        self.emit_progress(
            thread_id,
            turn_id,
            &task,
            "failed",
            Some("step budget exceeded".to_owned()),
        );
        Err(SwarmError::BudgetExceeded {
            kind: "steps_per_agent".to_owned(),
            limit: u64::try_from(budget.max_steps_per_agent).unwrap_or(u64::MAX),
            observed: u64::try_from(steps_used).unwrap_or(u64::MAX),
        })
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    async fn execute_sub_agent_tool(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: &SubAgentTask,
        child_policy: &PolicyEngine,
        call_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> Result<ToolOutputEnvelope, SwarmError> {
        if matches!(tool_name, SPAWN_SUBAGENT_TOOL_NAME | SPAWN_TEAM_TOOL_NAME) {
            return Err(SwarmError::PolicyViolation {
                role: task.role.as_str().to_owned(),
                reason: "subagents cannot recursively spawn nested subagents".to_owned(),
            });
        }

        let tool = self
            .tools
            .get(tool_name)
            .ok_or_else(|| CoreError::ToolNotFound(tool_name.to_owned()))?;

        let access_mode = self.live_access_mode().unwrap_or_default();
        let decision = evaluate_tool_decision(
            child_policy,
            tool.approval_kind(),
            tool_name,
            &arguments,
            access_mode,
        );
        let auto_approve =
            task.role != AgentRole::Explorer && access_mode == AccessMode::FullAccess;

        match decision {
            PolicyDecision::Allow => {}
            PolicyDecision::Deny { reason } => {
                return Err(SwarmError::PolicyViolation {
                    role: task.role.as_str().to_owned(),
                    reason,
                });
            }
            PolicyDecision::RequireApproval {
                kind,
                summary,
                details,
            } => {
                if !auto_approve {
                    let approval_decision = self
                        .approvals
                        .request_approval(
                            thread_id,
                            turn_id,
                            kind,
                            format!("[{}] {summary}", task.role.as_str()),
                            details,
                            &self.event_tx,
                        )
                        .await?;
                    if let ApprovalDecision::Deny { reason } = approval_decision {
                        return Err(SwarmError::Harness(HarnessError::ApprovalDenied {
                            approval_id: ApprovalId::new_v4(),
                            reason,
                        }));
                    }
                }
            }
            _ => {
                return Err(SwarmError::PolicyViolation {
                    role: task.role.as_str().to_owned(),
                    reason: "unrecognized policy decision".to_owned(),
                });
            }
        }

        self.emit_progress(
            thread_id,
            turn_id,
            task,
            "running",
            Some(format!("Running {tool_name}")),
        );

        let item_id = ItemId::new(call_id);
        let _ = self.event_tx.send(HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            arguments: arguments.clone(),
        });

        let ctx = ToolContext::new(
            child_policy.canonical_root().to_path_buf(),
            thread_id.clone(),
            turn_id.clone(),
        );

        let (mut envelope, is_error) = match tool.execute(arguments, &ctx).await {
            Ok(out) => (out, false),
            Err(err) => (
                ToolOutputEnvelope::from_output(Some(1), 0, String::new(), err.to_string()),
                true,
            ),
        };

        let out_t = truncate_head_tail(
            &envelope.stdout,
            self.max_output_bytes,
            self.max_output_lines,
        );
        let err_t = truncate_head_tail(
            &envelope.stderr,
            self.max_output_bytes,
            self.max_output_lines,
        );
        envelope.truncated = envelope.truncated || out_t.truncated || err_t.truncated;
        envelope.total_bytes = out_t.total_bytes.saturating_add(err_t.total_bytes);
        envelope.total_lines = out_t.total_lines.saturating_add(err_t.total_lines);
        envelope.stdout = out_t.content;
        envelope.stderr = err_t.content;

        let _ = self.event_tx.send(HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id,
            tool_name: tool_name.to_owned(),
            output: envelope.clone(),
            is_error,
        });

        Ok(envelope)
    }

    fn rejected_tool_envelope(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        call_id: &str,
        tool_name: &str,
        err: &SwarmError,
    ) -> ToolOutputEnvelope {
        let stderr = truncate_head_tail(
            &format!("tool `{tool_name}` was not run: {err}"),
            self.max_output_bytes,
            self.max_output_lines,
        );
        let mut envelope =
            ToolOutputEnvelope::from_output(Some(1), 0, String::new(), stderr.content);
        envelope.truncated = envelope.truncated || stderr.truncated;
        let _ = self.event_tx.send(HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: ItemId::new(call_id),
            tool_name: tool_name.to_owned(),
            output: envelope.clone(),
            is_error: true,
        });
        envelope
    }

    fn emit_budget_warning(&self, snap: ProviderQuotaSnapshot) {
        let max_micro_usd = snap.max_usd.and_then(|usd| {
            if !usd.is_finite() || usd < 0.0 {
                None
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Some((usd * 1_000_000.0).round() as u64)
            }
        });
        let _ = self.event_tx.send(HarnessEvent::BudgetWarning {
            provider: snap.provider,
            date_utc: snap.date_utc,
            used_tokens: snap.used_tokens,
            max_tokens: snap.max_tokens,
            used_micro_usd: snap.used_micro_usd,
            max_micro_usd,
            pct_used: snap.pct_used,
            mode: snap.mode,
            paused: snap.paused,
            timestamp: Utc::now(),
        });
    }

    fn emit_progress(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: &SubAgentTask,
        status: &str,
        message: Option<String>,
    ) {
        let _ = self.event_tx.send(HarnessEvent::SwarmProgress {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            sub_agent_id: task.id.clone(),
            role: task.role.as_str().to_owned(),
            status: status.to_owned(),
            message,
        });
    }
}
