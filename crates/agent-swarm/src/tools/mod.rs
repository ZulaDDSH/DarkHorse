use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use agent_core::{CoreError, Tool, ToolContext, ToolRegistry};
use agent_harness::{SPAWN_SUBAGENT_TOOL_NAME, SPAWN_TEAM_TOOL_NAME};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::coordinator::SwarmCoordinator;
use crate::types::{AgentRole, AgentScope, SubAgentResult, SubAgentTask, SwarmBudget};

const MAX_TEAM_WORKERS: usize = 6;

fn tool_err(tool: &str, message: impl Into<String>) -> CoreError {
    CoreError::ToolExecution {
        tool: tool.to_owned(),
        message: message.into(),
    }
}

fn parse_role(tool: &str, raw: Option<&str>) -> Result<AgentRole, CoreError> {
    match raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        None | Some("explorer" | "research" | "researcher") => Ok(AgentRole::Explorer),
        Some("implementer" | "coder" | "worker" | "editor") => Ok(AgentRole::Implementer),
        Some("verifier" | "reviewer" | "tester" | "qa") => Ok(AgentRole::Verifier),
        Some(other) => Err(tool_err(
            tool,
            format!(
                "unsupported subagent role `{other}` (expected explorer, implementer, or verifier)"
            ),
        )),
    }
}

fn build_scope(
    role: AgentRole,
    workspace_dir: &std::path::Path,
    allowed_paths: Option<Vec<String>>,
) -> AgentScope {
    match role {
        AgentRole::Explorer => {
            let paths = slice_paths(allowed_paths);
            AgentScope::ReadOnlySlice {
                allowed_paths: if paths.is_empty() {
                    vec![workspace_dir.to_path_buf()]
                } else {
                    paths
                },
            }
        }
        AgentRole::Implementer | AgentRole::Verifier => {
            let root = workspace_dir.to_path_buf();
            let allowed_paths = slice_paths(allowed_paths);
            if allowed_paths.is_empty() {
                AgentScope::WorkspaceScoped { root }
            } else {
                AgentScope::WriteSlice {
                    root,
                    allowed_paths,
                }
            }
        }
    }
}

fn slice_paths(allowed_paths: Option<Vec<String>>) -> Vec<PathBuf> {
    allowed_paths
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn resolve_worker_model(explicit: Option<&str>, inherited: Option<&str>) -> Option<String> {
    explicit
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            inherited
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_owned)
        })
}

fn result_to_json(res: &SubAgentResult, model: Option<&str>) -> Value {
    json!({
        "id": res.id.as_str(),
        "role": res.role.as_str(),
        "model": model,
        "succeeded": res.succeeded,
        "steps_used": res.steps_used,
        "tokens_used": res.tokens_used,
        "summary": res.summary,
    })
}

#[derive(Debug, Deserialize)]
struct SpawnSubagentInput {
    objective: String,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    allowed_paths: Option<Vec<String>>,
    #[serde(default)]
    context: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TeamWorkerSpec {
    objective: String,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    allowed_paths: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct SpawnTeamInput {
    #[serde(default)]
    goal: Option<String>,
    workers: Vec<TeamWorkerSpec>,
    #[serde(default)]
    max_concurrency: Option<usize>,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum SwarmHandle {
    Ready(Box<SwarmCoordinator>),
    Deferred(Arc<OnceLock<SwarmCoordinator>>),
}

impl SwarmHandle {
    fn get(&self, tool: &str) -> Result<&SwarmCoordinator, CoreError> {
        match self {
            Self::Ready(coord) => Ok(coord),
            Self::Deferred(slot) => slot
                .get()
                .ok_or_else(|| tool_err(tool, "swarm coordinator not initialized yet")),
        }
    }
}

#[derive(Debug)]
pub struct SpawnSubagentTool {
    coordinator: SwarmHandle,
}

impl SpawnSubagentTool {
    pub fn new(coordinator: SwarmCoordinator) -> Self {
        Self {
            coordinator: SwarmHandle::Ready(Box::new(coordinator)),
        }
    }

    pub fn deferred(slot: Arc<OnceLock<SwarmCoordinator>>) -> Self {
        Self {
            coordinator: SwarmHandle::Deferred(slot),
        }
    }
}

#[async_trait]
impl Tool for SpawnSubagentTool {
    fn name(&self) -> &str {
        SPAWN_SUBAGENT_TOOL_NAME
    }

    fn description(&self) -> &'static str {
        "Spawn a single bounded subagent (explorer, implementer, or verifier) scoped to the active workspace. Optionally pass a connected `model` ID to delegate to a faster/cheaper or specialized sub-model; omit `model` to inherit your own model."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "objective": {
                    "type": "string",
                    "description": "Clear, focused task objective for the subagent."
                },
                "role": {
                    "type": "string",
                    "enum": ["explorer", "implementer", "verifier"],
                    "description": "Subagent role: explorer (read-only), implementer (edits & commands), or verifier (tests & review). Defaults to explorer."
                },
                "model": {
                    "type": "string",
                    "description": "Optional connected model ID for this subagent (e.g. a faster/cheaper sub-model). Omit to inherit the lead model."
                },
                "allowed_paths": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Workspace-relative or absolute paths. An explorer reads only these; an implementer or verifier writes only these, with shell and MCP tools disabled."
                },
                "context": {
                    "type": "string",
                    "description": "Optional background context to share with the subagent."
                }
            },
            "required": ["objective"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let parsed: SpawnSubagentInput = serde_json::from_value(input)
            .map_err(|err| tool_err(SPAWN_SUBAGENT_TOOL_NAME, err.to_string()))?;
        let objective = parsed.objective.trim().to_owned();
        if objective.is_empty() {
            return Err(tool_err(
                SPAWN_SUBAGENT_TOOL_NAME,
                "objective must not be empty",
            ));
        }
        let role = parse_role(SPAWN_SUBAGENT_TOOL_NAME, parsed.role.as_deref())?;
        let scope = build_scope(role, &ctx.workspace_dir, parsed.allowed_paths);
        let chosen_model = resolve_worker_model(parsed.model.as_deref(), ctx.model.as_deref());
        let mut task = SubAgentTask::new(role, objective.clone(), scope);
        task.model.clone_from(&chosen_model);

        let coord = self
            .coordinator
            .get(SPAWN_SUBAGENT_TOOL_NAME)?
            .with_workspace_root(ctx.workspace_dir.clone())
            .map_err(|err| tool_err(SPAWN_SUBAGENT_TOOL_NAME, err.to_string()))?;
        let context_prefix = parsed
            .context
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || format!("Delegated objective: {objective}"),
                |c| format!("Delegated objective: {objective}\nShared context:\n{c}"),
            );

        let started = Instant::now();
        let budget = coord.default_budget();
        let res = coord
            .run_subagent(&ctx.thread_id, &ctx.turn_id, task, context_prefix, budget)
            .await
            .map_err(|err| tool_err(SPAWN_SUBAGENT_TOOL_NAME, err.to_string()))?;
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let payload = serde_json::to_string_pretty(&result_to_json(&res, chosen_model.as_deref()))
            .map_err(|err| tool_err(SPAWN_SUBAGENT_TOOL_NAME, err.to_string()))?;
        Ok(ToolOutputEnvelope::from_output(
            Some(i32::from(!res.succeeded)),
            elapsed_ms,
            payload,
            String::new(),
        ))
    }
}

#[derive(Debug)]
pub struct SpawnTeamTool {
    coordinator: SwarmHandle,
}

impl SpawnTeamTool {
    pub fn new(coordinator: SwarmCoordinator) -> Self {
        Self {
            coordinator: SwarmHandle::Ready(Box::new(coordinator)),
        }
    }

    pub fn deferred(slot: Arc<OnceLock<SwarmCoordinator>>) -> Self {
        Self {
            coordinator: SwarmHandle::Deferred(slot),
        }
    }
}

#[async_trait]
impl Tool for SpawnTeamTool {
    fn name(&self) -> &str {
        SPAWN_TEAM_TOOL_NAME
    }

    fn description(&self) -> &'static str {
        "Spawn a parallel team of up to 6 bounded subagents (explorers, implementers, verifiers) and wait for all results. Each worker can specify its own connected `model` ID or omit it to inherit your lead model."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "goal": {
                    "type": "string",
                    "description": "Shared high-level goal context provided to all workers."
                },
                "max_concurrency": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 6,
                    "description": "Maximum workers to run concurrently (default 4)."
                },
                "workers": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 6,
                    "items": {
                        "type": "object",
                        "properties": {
                            "objective": { "type": "string" },
                            "role": {
                                "type": "string",
                                "enum": ["explorer", "implementer", "verifier"]
                            },
                            "model": {
                                "type": "string",
                                "description": "Optional connected model ID for this worker."
                            },
                            "allowed_paths": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": "Workspace-relative or absolute paths. An explorer reads only these; an implementer or verifier writes only these, with shell and MCP tools disabled."
                            }
                        },
                        "required": ["objective"]
                    }
                }
            },
            "required": ["workers"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let parsed: SpawnTeamInput = serde_json::from_value(input)
            .map_err(|err| tool_err(SPAWN_TEAM_TOOL_NAME, err.to_string()))?;
        if parsed.workers.is_empty() {
            return Err(tool_err(
                SPAWN_TEAM_TOOL_NAME,
                "workers array must contain at least 1 worker",
            ));
        }
        if parsed.workers.len() > MAX_TEAM_WORKERS {
            return Err(tool_err(
                SPAWN_TEAM_TOOL_NAME,
                format!("workers array exceeds maximum of {MAX_TEAM_WORKERS}"),
            ));
        }

        let mut tasks = Vec::with_capacity(parsed.workers.len());
        let mut chosen_models = Vec::with_capacity(parsed.workers.len());
        for spec in parsed.workers {
            let objective = spec.objective.trim().to_owned();
            if objective.is_empty() {
                return Err(tool_err(
                    SPAWN_TEAM_TOOL_NAME,
                    "each worker objective must not be empty",
                ));
            }
            let role = parse_role(SPAWN_TEAM_TOOL_NAME, spec.role.as_deref())?;
            let scope = build_scope(role, &ctx.workspace_dir, spec.allowed_paths);
            let model = resolve_worker_model(spec.model.as_deref(), ctx.model.as_deref());
            let mut task = SubAgentTask::new(role, objective, scope);
            task.model.clone_from(&model);
            chosen_models.push(model);
            tasks.push(task);
        }

        let coord = self
            .coordinator
            .get(SPAWN_TEAM_TOOL_NAME)?
            .with_workspace_root(ctx.workspace_dir.clone())
            .map_err(|err| tool_err(SPAWN_TEAM_TOOL_NAME, err.to_string()))?;
        let default_budget = coord.default_budget();
        let max_allowed = default_budget.max_concurrency.clamp(1, MAX_TEAM_WORKERS);
        let budget = SwarmBudget {
            max_concurrency: parsed
                .max_concurrency
                .map_or(max_allowed, |v| v.clamp(1, max_allowed)),
            ..default_budget
        };
        let goal_prefix = parsed
            .goal
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || "Team parallel delegation".to_owned(),
                |g| format!("Team goal: {g}"),
            );

        let started = Instant::now();
        let results = coord
            .run_subagents_parallel(&ctx.thread_id, &ctx.turn_id, tasks, goal_prefix, budget)
            .await
            .map_err(|err| tool_err(SPAWN_TEAM_TOOL_NAME, err.to_string()))?;
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        let all_ok = results.iter().all(|r| r.succeeded);
        let total_tokens: u64 = results.iter().map(|r| r.tokens_used).sum();
        let worker_entries: Vec<Value> = results
            .iter()
            .zip(chosen_models.iter())
            .map(|(res, model)| result_to_json(res, model.as_deref()))
            .collect();
        let payload = serde_json::to_string_pretty(&json!({
            "succeeded": all_ok,
            "worker_count": worker_entries.len(),
            "total_tokens": total_tokens,
            "workers": worker_entries,
        }))
        .map_err(|err| tool_err(SPAWN_TEAM_TOOL_NAME, err.to_string()))?;

        Ok(ToolOutputEnvelope::from_output(
            Some(i32::from(!all_ok)),
            elapsed_ms,
            payload,
            String::new(),
        ))
    }
}

pub fn register_swarm_tools(registry: &mut ToolRegistry, coordinator: SwarmCoordinator) {
    registry.register(Arc::new(SpawnSubagentTool::new(coordinator.clone())));
    registry.register(Arc::new(SpawnTeamTool::new(coordinator)));
}

pub fn register_deferred_swarm_tools(
    registry: &mut ToolRegistry,
    slot: Arc<OnceLock<SwarmCoordinator>>,
) {
    registry.register(Arc::new(SpawnSubagentTool::deferred(Arc::clone(&slot))));
    registry.register(Arc::new(SpawnTeamTool::deferred(slot)));
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use agent_core::{
        CompletionRequest, CoreError, LlmProvider, StreamEvent, ToolContext, ToolRegistry,
    };
    use agent_harness::{
        ApprovalBroker, PolicyEngine, SPAWN_SUBAGENT_TOOL_NAME, SPAWN_TEAM_TOOL_NAME, SandboxPolicy,
    };
    use agent_protocol::{ProviderKind, ThreadId, TurnId};
    use async_trait::async_trait;
    use futures_util::stream;
    use serde_json::json;
    use tokio::sync::broadcast;

    use crate::types::{AgentRole, AgentScope};
    use crate::{SwarmCoordinator, register_swarm_tools};

    struct CapturingProvider {
        seen_models: Arc<Mutex<Vec<String>>>,
        seen_tool_names: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl LlmProvider for CapturingProvider {
        fn provider_kind(&self) -> ProviderKind {
            ProviderKind::Anthropic
        }

        async fn stream_completion(
            &self,
            request: CompletionRequest,
        ) -> Result<
            std::pin::Pin<
                Box<dyn futures_util::Stream<Item = Result<StreamEvent, CoreError>> + Send>,
            >,
            CoreError,
        > {
            if let Ok(mut models) = self.seen_models.lock() {
                models.push(request.model.clone());
            }
            if let Ok(mut names) = self.seen_tool_names.lock() {
                for spec in &request.tools {
                    names.push(spec.name.clone());
                }
            }
            let reply = format!("done on {}", request.model);
            Ok(Box::pin(stream::iter(vec![
                Ok(StreamEvent::TextDelta(reply)),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ])))
        }
    }

    #[tokio::test]
    async fn spawn_team_runs_sub_models_and_strips_recursive_swarm_tools()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let seen_models = Arc::new(Mutex::new(Vec::new()));
        let seen_tool_names = Arc::new(Mutex::new(Vec::new()));
        let provider: Arc<dyn LlmProvider> = Arc::new(CapturingProvider {
            seen_models: Arc::clone(&seen_models),
            seen_tool_names: Arc::clone(&seen_tool_names),
        });

        let mut base_registry = ToolRegistry::new();
        let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
            tmp.path().to_path_buf(),
        ))?);
        let approvals = Arc::new(ApprovalBroker::default());
        let (event_tx, _rx) = broadcast::channel(64);
        let coordinator = SwarmCoordinator::new(
            provider,
            Arc::new(base_registry.clone()),
            policy,
            approvals,
            event_tx,
            "claude-opus-4-6",
        );
        register_swarm_tools(&mut base_registry, coordinator);

        let team_tool = base_registry
            .get(SPAWN_TEAM_TOOL_NAME)
            .ok_or("spawn_team not registered")?;
        assert!(base_registry.get(SPAWN_SUBAGENT_TOOL_NAME).is_some());

        let mut ctx = ToolContext::new(
            tmp.path().to_path_buf(),
            ThreadId::new("t-team"),
            TurnId::new("turn-1"),
        );
        ctx.model = Some("claude-opus-4-6".to_owned());

        let out = team_tool
            .execute(
                json!({
                    "goal": "Explore two areas in parallel",
                    "workers": [
                        {
                            "role": "explorer",
                            "objective": "Scan module A",
                            "model": "claude-haiku-4-5"
                        },
                        {
                            "role": "verifier",
                            "objective": "Verify module B"
                        }
                    ]
                }),
                &ctx,
            )
            .await?;

        assert_eq!(out.exit_code, Some(0));
        let parsed: serde_json::Value = serde_json::from_str(&out.stdout)?;
        assert_eq!(parsed["worker_count"], 2);
        assert_eq!(parsed["succeeded"], true);

        let models = seen_models.lock().map_err(|_| "lock poisoned")?.clone();
        assert!(models.contains(&"claude-haiku-4-5".to_owned()));
        assert!(models.contains(&"claude-opus-4-6".to_owned()));

        let tools = seen_tool_names.lock().map_err(|_| "lock poisoned")?.clone();
        assert!(
            !tools
                .iter()
                .any(|t| t == SPAWN_SUBAGENT_TOOL_NAME || t == SPAWN_TEAM_TOOL_NAME)
        );
        Ok(())
    }

    #[test]
    fn allowed_paths_become_a_write_slice_for_writing_roles() {
        let root = std::path::Path::new("/ws");
        let sliced = super::build_scope(
            AgentRole::Implementer,
            root,
            Some(vec![" src ".to_owned(), String::new()]),
        );
        assert_eq!(
            sliced,
            AgentScope::WriteSlice {
                root: root.to_path_buf(),
                allowed_paths: vec!["src".into()],
            }
        );
        let open = super::build_scope(AgentRole::Verifier, root, None);
        assert!(matches!(open, AgentScope::WorkspaceScoped { .. }));
    }
}
