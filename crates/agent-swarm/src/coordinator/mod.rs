mod context;
mod execute;
mod policy;
mod run_state;
mod verdict;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agent_core::{
    ChatMessage, CompletionRequest, ContextCompactor, CoreError, LlmProvider, ProfileBudgetStore,
    ProviderBudgetStore, StreamEvent, ToolCallRequest, ToolRegistry, default_darkhorse_dir,
    estimate_model_cost_micro_usd, infer_provider_budget_key, is_truncated_stop,
    truncate_head_tail,
};
use agent_harness::runtime::tool_spec_tokens;
use agent_harness::{
    ApprovalBroker, HarnessError, HookGate, PolicyEngine, SPAWN_SUBAGENT_TOOL_NAME,
    SPAWN_TEAM_TOOL_NAME,
};
use agent_protocol::{
    AccessMode, BaselineSandbox, HarnessEvent, ProviderQuotaSnapshot, ThreadId, TurnId,
};
use chrono::Utc;
use futures_util::StreamExt as _;
use tokio::sync::{OwnedMutexGuard, Semaphore, broadcast};
use tokio::task::JoinSet;

use crate::coordinator::policy::{narrow_to_baseline, synthesize_explorer_findings};
use crate::coordinator::run_state::{RunCounters, TurnLedger};
use crate::error::SwarmError;
use crate::types::{
    AgentRole, SubAgentResult, SubAgentTask, SwarmBudget, SwarmLimits, SwarmPlan, SwarmReport,
};

pub use policy::derive_child_policy;
pub use run_state::WriterLocks;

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
type ContextWindowProvider = Arc<dyn Fn(&ThreadId) -> Option<u64> + Send + Sync>;
type LimitsProvider = Arc<dyn Fn() -> SwarmLimits + Send + Sync>;

#[derive(Clone)]
pub struct SwarmCoordinator {
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    parent_policy: Arc<PolicyEngine>,
    approvals: Arc<ApprovalBroker>,
    event_tx: broadcast::Sender<HarnessEvent>,
    budgets: Option<Arc<ProviderBudgetStore>>,
    profile_budget: Option<Arc<ProfileBudgetStore>>,
    access_mode_provider: Option<AccessModeProvider>,
    budget_provider: Option<BudgetProvider>,
    context_windows: Option<ContextWindowProvider>,
    default_model: String,
    max_output_bytes: usize,
    max_output_lines: usize,
    gate: HookGate,
    hooks_root: Option<PathBuf>,
    hook_load: Arc<tokio::sync::Mutex<()>>,
    limits: SwarmLimits,
    limits_provider: Option<LimitsProvider>,
    ledger: TurnLedger,
    writers: WriterLocks,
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
        let gate = HookGate::new(
            default_darkhorse_dir(),
            Arc::clone(&approvals),
            event_tx.clone(),
        );
        Self {
            provider,
            tools,
            parent_policy,
            approvals,
            event_tx,
            budgets: None,
            profile_budget: None,
            access_mode_provider: None,
            budget_provider: None,
            context_windows: None,
            default_model: default_model.into(),
            max_output_bytes: 32 * 1024,
            max_output_lines: 400,
            gate,
            hooks_root: None,
            hook_load: Arc::default(),
            limits: SwarmLimits::default(),
            limits_provider: None,
            ledger: TurnLedger::default(),
            writers: WriterLocks::default(),
        }
    }

    /// Use the lead runtime's hook gate, so both share its hooks directory and consent.
    pub fn with_hook_gate(mut self, gate: HookGate) -> Self {
        self.gate = gate;
        self
    }

    /// Read project hooks from `root` instead of the parent policy's workspace.
    pub fn with_hooks_root(mut self, root: PathBuf) -> Self {
        self.hooks_root = Some(root);
        self
    }

    pub fn with_limits(mut self, limits: SwarmLimits) -> Self {
        self.limits = limits;
        self
    }

    pub fn with_limits_provider(mut self, provider: LimitsProvider) -> Self {
        self.limits_provider = Some(provider);
        self
    }

    pub fn effective_limits(&self) -> SwarmLimits {
        self.limits_provider.as_ref().map_or(self.limits, |f| f())
    }

    pub fn with_shared_writer_locks(mut self, writers: WriterLocks) -> Self {
        self.writers = writers;
        self
    }

    pub fn with_budget_store(mut self, budgets: Arc<ProviderBudgetStore>) -> Self {
        self.budgets = Some(budgets);
        self
    }

    pub fn with_profile_budget_store(mut self, budget: Arc<ProfileBudgetStore>) -> Self {
        self.profile_budget = Some(budget);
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

    /// Applies the lead thread's window override to sub-agents; `None` falls back to the provider.
    pub fn with_context_window_provider(mut self, provider: ContextWindowProvider) -> Self {
        self.context_windows = Some(provider);
        self
    }

    pub fn default_budget(&self) -> SwarmBudget {
        self.budget_provider
            .as_ref()
            .map_or_else(SwarmBudget::default, |f| f())
    }

    pub fn with_workspace_root(&self, workspace_root: PathBuf) -> Result<Self, SwarmError> {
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
        self.effective_limits().validate()?;
        let timeout_ms = budget.timeout_ms;
        let counters = self.ledger.counters(thread_id, turn_id);
        tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            self.run_exclusive(thread_id, turn_id, task, context_prefix, budget, counters),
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
        self.effective_limits().validate()?;
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        let timeout_ms = budget.timeout_ms;
        let counters = self.ledger.counters(thread_id, turn_id);
        tokio::time::timeout(Duration::from_millis(timeout_ms), async {
            let semaphore = Arc::new(Semaphore::new(budget.max_concurrency));
            let mut join_set: JoinSet<Result<(usize, SubAgentResult), SwarmError>> = JoinSet::new();

            for (idx, task) in tasks.into_iter().enumerate() {
                let coordinator = self.clone();
                let sem = Arc::clone(&semaphore);
                let tid = thread_id.clone();
                let turn = turn_id.clone();
                let ctx = context_prefix.clone();
                let counters = counters.clone();

                join_set.spawn(async move {
                    let _writer = coordinator.writer_guard(&task).await?;
                    let _permit =
                        sem.acquire_owned()
                            .await
                            .map_err(|_| SwarmError::ConcurrencyLimit {
                                max_concurrency: budget.max_concurrency,
                            })?;
                    let res = coordinator
                        .run_single_agent(&tid, &turn, task, ctx, budget, counters)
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
        self.effective_limits().validate()?;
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
        let counters = RunCounters {
            tokens: total_tokens,
            ..RunCounters::default()
        };

        let explorer_results = self
            .run_explorers(
                thread_id,
                turn_id,
                &plan.objective,
                plan.explorers,
                budget,
                counters.clone(),
            )
            .await?;

        let synthesis = synthesize_explorer_findings(&plan.objective, &explorer_results);

        let implementer_result = if let Some(task) = plan.implementer {
            let res = self
                .run_exclusive(
                    thread_id,
                    turn_id,
                    task,
                    synthesis.clone(),
                    budget,
                    counters.clone(),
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
                .run_exclusive(
                    thread_id,
                    turn_id,
                    task,
                    verify_ctx,
                    budget,
                    counters.clone(),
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
            total_tokens: counters.tokens.load(Ordering::Relaxed),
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
        counters: RunCounters,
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
            let counters = counters.clone();

            join_set.spawn(async move {
                let _permit =
                    sem.acquire_owned()
                        .await
                        .map_err(|_| SwarmError::ConcurrencyLimit {
                            max_concurrency: budget.max_concurrency,
                        })?;
                let res = coordinator
                    .run_single_agent(&tid, &turn, task, shared_ctx, budget, counters)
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

    /// Writing roles hold their workspace's writer lock for the whole run.
    async fn writer_guard(
        &self,
        task: &SubAgentTask,
    ) -> Result<Option<OwnedMutexGuard<()>>, SwarmError> {
        if task.role == AgentRole::Explorer {
            return Ok(None);
        }
        let child = derive_child_policy(self.parent_policy.policy(), task.role, &task.scope)?;
        Ok(Some(self.writers.acquire(&child.workspace_root).await))
    }

    async fn run_exclusive(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: SubAgentTask,
        context_prefix: String,
        budget: SwarmBudget,
        counters: RunCounters,
    ) -> Result<SubAgentResult, SwarmError> {
        let _writer = self.writer_guard(&task).await?;
        self.run_single_agent(thread_id, turn_id, task, context_prefix, budget, counters)
            .await
    }

    fn budget_exceeded(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: &SubAgentTask,
        kind: &str,
        limit: u64,
        observed: u64,
    ) -> SwarmError {
        self.emit_progress(
            thread_id,
            turn_id,
            task,
            "failed",
            Some(format!("{kind} budget exceeded")),
        );
        SwarmError::BudgetExceeded {
            kind: kind.to_owned(),
            limit,
            observed,
        }
    }

    #[allow(clippy::too_many_lines)]
    async fn run_single_agent(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        task: SubAgentTask,
        context_prefix: String,
        budget: SwarmBudget,
        counters: RunCounters,
    ) -> Result<SubAgentResult, SwarmError> {
        let limits = self.effective_limits();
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

        let verdict_rule = if task.role == AgentRole::Verifier {
            verdict::INSTRUCTION
        } else {
            ""
        };
        let system_prompt = format!(
            "You are a {} sub-agent in DarkHorse.\n{}\nStay strictly within your assigned scope.{verdict_rule}",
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
        let tool_tokens = tool_spec_tokens(&tool_specs);

        let mut steps_used = 0usize;
        let mut agent_tokens = 0u64;
        let mut previous_input: Option<u64> = None;

        for _ in 0..budget.max_steps_per_agent {
            let spent = counters.tokens.load(Ordering::Relaxed);
            if spent >= budget.max_total_tokens {
                return Err(self.budget_exceeded(
                    thread_id,
                    turn_id,
                    &task,
                    "tokens",
                    budget.max_total_tokens,
                    spent,
                ));
            }
            let taken = counters.steps.fetch_add(1, Ordering::Relaxed);
            if let Some(cap) = limits.max_total_steps
                && taken >= cap
            {
                return Err(self.budget_exceeded(
                    thread_id,
                    turn_id,
                    &task,
                    "total_steps",
                    u64::try_from(cap).unwrap_or(u64::MAX),
                    u64::try_from(taken.saturating_add(1)).unwrap_or(u64::MAX),
                ));
            }
            steps_used += 1;
            if let Some(profile_budget) = &self.profile_budget {
                profile_budget.check_budget()?;
            }

            let window = self.step_window(thread_id, &model).await;
            match context::fit_step(&model, window, &system_prompt, tool_tokens, &mut messages) {
                Ok(None) => {}
                Ok(Some(notice)) => {
                    previous_input = None;
                    self.emit_progress(thread_id, turn_id, &task, "running", Some(notice));
                }
                Err(err) => {
                    let err = SwarmError::from(err);
                    self.emit_progress(thread_id, turn_id, &task, "failed", Some(err.to_string()));
                    return Err(err);
                }
            }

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
            let mut step_usage: Option<(u64, u64)> = None;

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
                        step_usage = Some((usage.input_tokens, usage.output_tokens));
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
                        if let Some(profile_budget) = &self.profile_budget {
                            let _ = profile_budget.record_usage(total, resolved_cost);
                        }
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
                        .saturating_add(usize::try_from(tool_tokens).unwrap_or(usize::MAX));
                u64::try_from(
                    request_tokens.saturating_add(ContextCompactor::estimate_tokens(&text_buf)),
                )
                .unwrap_or(u64::MAX)
            };

            agent_tokens = agent_tokens.saturating_add(step_tokens);
            let new_total = counters
                .tokens
                .fetch_add(step_tokens, Ordering::Relaxed)
                .saturating_add(step_tokens);
            if new_total > budget.max_total_tokens {
                return Err(self.budget_exceeded(
                    thread_id,
                    turn_id,
                    &task,
                    "tokens",
                    budget.max_total_tokens,
                    new_total,
                ));
            }
            if let Some(cap) = limits.max_tokens_per_agent
                && agent_tokens > cap
            {
                return Err(self.budget_exceeded(
                    thread_id,
                    turn_id,
                    &task,
                    "tokens_per_agent",
                    cap,
                    agent_tokens,
                ));
            }

            if let Some(err) = incomplete_reply(stop_reason, &text_buf, &tool_calls) {
                let err = SwarmError::from(err);
                self.emit_progress(thread_id, turn_id, &task, "failed", Some(err.to_string()));
                return Err(err);
            }
            if let Some(usage) = step_usage {
                if let Some(notice) = context::overflow_notice(window, usage, previous_input) {
                    self.emit_progress(thread_id, turn_id, &task, "running", Some(notice));
                }
                if usage.0 > 0 {
                    previous_input = Some(usage.0);
                }
            }

            let mut assistant_msg = ChatMessage::assistant(text_buf.clone());
            assistant_msg.tool_calls.clone_from(&tool_calls);
            messages.push(assistant_msg);

            if tool_calls.is_empty() {
                let succeeded = task.role != AgentRole::Verifier || verdict::passed(&text_buf);
                self.emit_progress(
                    thread_id,
                    turn_id,
                    &task,
                    if succeeded { "completed" } else { "failed" },
                    Some(truncate_head_tail(&text_buf, 160, 2).content),
                );
                return Ok(SubAgentResult {
                    id: task.id,
                    role: task.role,
                    summary: text_buf,
                    steps_used,
                    tokens_used: agent_tokens,
                    succeeded,
                });
            }

            for call in tool_calls {
                // Boxed to keep every future that embeds this loop under `large_futures`.
                let executed = Box::pin(self.execute_sub_agent_tool(
                    thread_id,
                    turn_id,
                    &task,
                    &child_policy,
                    &call.id,
                    &call.name,
                    call.arguments,
                ))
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
