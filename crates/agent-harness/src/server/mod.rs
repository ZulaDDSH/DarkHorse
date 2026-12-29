use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use agent_protocol::{AccessMode, ProtocolError, error_codes, methods::names};
use agent_protocol::{
    ApprovalRespondParams, ApprovalRespondResult, BoardCardApproveMergeParams,
    BoardCardCreateParams, BoardCardCreateResult, BoardCardMoveParams, BoardCardMoveResult,
    BoardCardRejectParams, BoardCardRejectResult, BoardListParams, BoardListResult,
    BudgetAcknowledgeParams, BudgetAcknowledgeResult, BudgetResetParams, BudgetResetResult,
    BudgetSetLimitParams, BudgetSetLimitResult, BudgetStatusParams, BudgetStatusResult,
    ConnectorConfigureParams, ConnectorConfigureResult, ConnectorLogoutParams,
    ConnectorLogoutResult, ConnectorOAuthStartParams, ConnectorStatusParams, ConnectorStatusResult,
    ConnectorSwitchAccountParams, ConnectorSwitchAccountResult, ConnectorUpdateCliParams,
    ControlPlanParams, ControlRunParams, ControlStatusParams, GoalStartParams, GoalStopParams,
    GoalStopResult, HierarchySnapshotParams, JsonRpcError, JsonRpcNotification, JsonRpcRequest,
    JsonRpcResponse, McpAddParams, McpAddResult, McpListParams, McpListResult, McpRemoveParams,
    McpRemoveResult, McpToggleParams, McpToggleResult, MemoryAskParams,
    MemoryCommitmentsListParams, MemoryCommitmentsUpdateParams, MemoryDeleteParams,
    MemoryGraphParams, MemoryListParams, MemoryOrganizeParams, MemoryPinParams, MemorySaveParams,
    MemorySearchParams, MemoryVoiceIngestParams, PluginInstallParams, PluginInstallResult,
    PluginListAvailableParams, PluginListAvailableResult, PluginListInstalledParams,
    PluginListInstalledResult, PluginRegistrySyncParams, PluginSetEnabledParams,
    PluginSetEnabledResult, PluginUninstallParams, PluginUninstallResult,
    PolicySetAccessModeParams, PolicySetAccessModeResult, ProjectCreateParams, ProjectCreateResult,
    ProjectListParams, ProjectListResult, PromptEnhanceParams, PromptEnhanceResult, RpcMessage,
    ScheduleAddParams, ScheduleAddResult, ScheduleListParams, ScheduleListResult,
    ScheduleRemoveParams, ScheduleRemoveResult, ScheduleRunNowParams, ScheduleSetEnabledParams,
    ScheduleSetEnabledResult, SessionCreateParams, SessionCreateResult, SessionListParams,
    SessionListResult, SkillDraftFromThreadParams, SkillDraftFromThreadResult, SkillListParams,
    SkillListResult, SkillReadParams, SkillSaveParams, SkillSaveResult, SkillSetEnabledParams,
    SkillSetEnabledResult, StdioCodec, SwarmSetConfigParams, ThreadCompactParams,
    ThreadCreateParams, ThreadCreateResult, ThreadForkParams, ThreadImportMessagesParams,
    ThreadInfoParams, ThreadInfoResult, ThreadListParams, ThreadListResult, ThreadResumeParams,
    ThreadResumeResult, ThreadRewindParams, ThreadSetModelParams, ThreadSetTeamModeParams,
    TurnCancelParams, TurnCancelResult, TurnId, TurnStartParams, TurnStartResult,
};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt as _, StreamExt as _};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinHandle;
use tracing::warn;

use crate::error::HarnessError;
use crate::runtime::{HarnessRuntime, access_mode_rank};

#[allow(clippy::too_many_lines)]
pub async fn dispatch_request_async(
    runtime: &Arc<HarnessRuntime>,
    req: JsonRpcRequest,
) -> JsonRpcResponse {
    if let Err(err) = req.validate() {
        return JsonRpcResponse::err(Some(req.id), JsonRpcError::invalid_request(err.to_string()));
    }

    let id = req.id.clone();
    let params_val = req.params.clone().unwrap_or_else(|| json!({}));

    match req.method.as_str() {
        names::CONNECTOR_STATUS => match parse_params::<ConnectorStatusParams>(params_val) {
            Ok(params) => {
                let mut connectors = runtime.connector_statuses_async().await;
                if let Some(filter) = params.provider {
                    connectors.retain(|c| c.provider == filter);
                }
                ok_response(id, &ConnectorStatusResult { connectors })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_UPDATE_CLI => match parse_params::<ConnectorUpdateCliParams>(params_val) {
            Ok(params) => match runtime.update_connector_cli_async(&params.provider).await {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PROMPT_ENHANCE => match parse_params::<PromptEnhanceParams>(params_val) {
            Ok(params) => match runtime
                .enhance_prompt(&params.prompt, params.model.as_deref())
                .await
            {
                Ok(enhanced_prompt) => ok_response(id, &PromptEnhanceResult { enhanced_prompt }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_LIST_AVAILABLE => {
            match parse_params::<PluginListAvailableParams>(params_val) {
                Ok(params) => match runtime.list_available_plugins_async(&params).await {
                    Ok(plugins) => ok_response(id, &PluginListAvailableResult { plugins }),
                    Err(err) => plugin_error_response(id, &err),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::PLUGIN_INSTALL => match parse_params::<PluginInstallParams>(params_val) {
            Ok(params) => match runtime.install_plugin_async(&params.plugin_id).await {
                Ok(plugin) => ok_response(id, &PluginInstallResult { plugin }),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_ASK => match parse_params::<MemoryAskParams>(params_val) {
            Ok(params) => match runtime.memory_ask(&params).await {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_ORGANIZE => match parse_params::<MemoryOrganizeParams>(params_val) {
            Ok(params) => match runtime.memory_organize(&params).await {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_VOICE_INGEST => match parse_params::<MemoryVoiceIngestParams>(params_val) {
            Ok(params) => match runtime.memory_voice_ingest(params).await {
                Ok(result) => ok_response(id, &result),
                Err(HarnessError::Memory(agent_core::MemoryError::SttNotConfigured(msg))) => {
                    JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::with_data(
                            error_codes::STT_NOT_CONFIGURED,
                            msg.clone(),
                            json!({
                                "error_kind": "stt_not_configured",
                                "setup_guidance": msg,
                            }),
                        ),
                    )
                }
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SCHEDULE_RUN_NOW => match parse_params::<ScheduleRunNowParams>(params_val) {
            Ok(params) => match runtime.schedule_run_now(&params).await {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_OAUTH_START => {
            match parse_params::<ConnectorOAuthStartParams>(params_val) {
                Ok(params) => match runtime.start_connector_oauth(params).await {
                    Ok(result) => ok_response(id, &result),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        _ => dispatch_request(runtime, req),
    }
}

#[allow(clippy::too_many_lines)]
pub fn dispatch_request(runtime: &Arc<HarnessRuntime>, req: JsonRpcRequest) -> JsonRpcResponse {
    if let Err(err) = req.validate() {
        return JsonRpcResponse::err(Some(req.id), JsonRpcError::invalid_request(err.to_string()));
    }

    let id = req.id;
    let params_val = req.params.unwrap_or_else(|| json!({}));

    match req.method.as_str() {
        names::THREAD_CREATE => match parse_params::<ThreadCreateParams>(params_val) {
            Ok(params) => match runtime.create_thread(params) {
                Ok(thread) => ok_response(id, &ThreadCreateResult { thread }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::THREAD_LIST => match parse_params::<ThreadListParams>(params_val) {
            Ok(params) => match runtime.list_threads_page(&params) {
                Ok((threads, next_cursor)) => ok_response(
                    id,
                    &ThreadListResult {
                        threads,
                        next_cursor,
                    },
                ),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::THREAD_RESUME => match parse_params::<ThreadResumeParams>(params_val) {
            Ok(params) => match runtime.resume_thread(&params.thread_id) {
                Ok((thread, _)) => ok_response(id, &ThreadResumeResult { thread }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::THREAD_FORK => match parse_params::<ThreadForkParams>(params_val) {
            Ok(params) => match runtime.fork_thread(params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::THREAD_REWIND => match parse_params::<ThreadRewindParams>(params_val) {
            Ok(params) => match runtime.rewind_thread(&params) {
                Ok(result) => ok_response(id, &result),
                Err(HarnessError::Core(agent_core::CoreError::DirtyWorkspaceConflict {
                    conflicting_files,
                    files,
                })) => JsonRpcResponse::err(
                    Some(id),
                    JsonRpcError::dirty_workspace_conflict(
                        format!(
                            "dirty_workspace_conflict: untracked or modified files would be overwritten ({files}); retry with force=true"
                        ),
                        &conflicting_files,
                    ),
                ),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::THREAD_COMPACT => match parse_params::<ThreadCompactParams>(params_val) {
            Ok(params) => match runtime.compact_thread(params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::THREAD_IMPORT_MESSAGES => {
            match parse_params::<ThreadImportMessagesParams>(params_val) {
                Ok(params) => match runtime.import_thread_messages(params) {
                    Ok(result) => ok_response(id, &result),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::THREAD_SET_MODEL => match parse_params::<ThreadSetModelParams>(params_val) {
            Ok(params) => match runtime.set_thread_model(params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::THREAD_SET_TEAM_MODE => match parse_params::<ThreadSetTeamModeParams>(params_val) {
            Ok(params) => {
                let result = runtime.set_thread_team_mode(&params.thread_id, params.enabled);
                ok_response(id, &result)
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SWARM_SET_CONFIG => match parse_params::<SwarmSetConfigParams>(params_val) {
            Ok(params) => {
                let result = runtime.set_swarm_config(&params);
                ok_response(id, &result)
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::TURN_START => match parse_params::<TurnStartParams>(params_val) {
            Ok(params) if runtime.is_thread_running(&params.thread_id) => JsonRpcResponse::err(
                Some(id),
                JsonRpcError::invalid_params(format!(
                    "a turn is already running on thread `{}`; cancel it or wait for it to finish",
                    params.thread_id
                )),
            ),
            Ok(params) => {
                if let Some(enabled) = params.team_mode {
                    runtime.set_thread_team_mode(&params.thread_id, enabled);
                }
                if let Some(models) = params.available_models {
                    runtime.set_thread_available_models(&params.thread_id, models);
                }
                if let Some(window) = params.context_window {
                    runtime.set_thread_context_window(&params.thread_id, Some(window));
                }
                let turn_id = TurnId::new_v4();
                let rt = Arc::clone(runtime);
                let tid = params.thread_id.clone();
                let turn_clone = turn_id.clone();
                let access_mode = params
                    .access_mode
                    .map(|requested| restrict_access_mode(runtime.access_mode(), Some(requested)));
                tokio::spawn(async move {
                    if let Err(err) = rt
                        .run_turn_with_reasoning(
                            &tid,
                            &turn_clone,
                            params.input,
                            params.model,
                            params.compact_at_tokens,
                            access_mode,
                            params.reasoning_effort,
                        )
                        .await
                    {
                        warn!(error = %err, "background turn failed");
                    }
                });
                ok_response(
                    id,
                    &TurnStartResult {
                        thread_id: params.thread_id,
                        turn_id,
                    },
                )
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::TURN_CANCEL => match parse_params::<TurnCancelParams>(params_val) {
            Ok(params) => {
                let cancelled = runtime.cancel_turn(&params.turn_id);
                ok_response(id, &TurnCancelResult { cancelled })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::GOAL_START => match parse_params::<GoalStartParams>(params_val) {
            Ok(mut params) => {
                params.access_mode = params
                    .access_mode
                    .map(|requested| restrict_access_mode(runtime.access_mode(), Some(requested)));
                match runtime.start_goal(params) {
                    Ok(result) => ok_response(id, &result),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                }
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::GOAL_STOP => match parse_params::<GoalStopParams>(params_val) {
            Ok(params) => {
                let stopped = runtime.stop_goal(&params.thread_id);
                ok_response(id, &GoalStopResult { stopped })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::APPROVAL_RESPOND => match parse_params::<ApprovalRespondParams>(params_val) {
            Ok(params) => {
                let accepted = runtime.resolve_approval(&params.approval_id, params.decision);
                ok_response(id, &ApprovalRespondResult { accepted })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::POLICY_SET_ACCESS_MODE => {
            match parse_params::<PolicySetAccessModeParams>(params_val) {
                Ok(params) => {
                    let mode = runtime.set_access_mode(params.mode);
                    ok_response(id, &PolicySetAccessModeResult { mode })
                }
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::CONNECTOR_STATUS => match parse_params::<ConnectorStatusParams>(params_val) {
            Ok(params) => {
                let mut connectors = runtime.connector_statuses();
                if let Some(filter) = params.provider {
                    connectors.retain(|c| c.provider == filter);
                }
                ok_response(id, &ConnectorStatusResult { connectors })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_CONFIGURE => match parse_params::<ConnectorConfigureParams>(params_val) {
            Ok(params) => match runtime.configure_connector(&params) {
                Ok(status) => ok_response(id, &ConnectorConfigureResult { status }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_LOGOUT => match parse_params::<ConnectorLogoutParams>(params_val) {
            Ok(params) => match runtime
                .logout_connector(&params.provider, params.account_id.as_deref())
            {
                Ok(status) => ok_response(id, &ConnectorLogoutResult { status }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_SWITCH_ACCOUNT => {
            match parse_params::<ConnectorSwitchAccountParams>(params_val) {
                Ok(params) => match runtime.switch_connector_account(&params) {
                    Ok(status) => ok_response(id, &ConnectorSwitchAccountResult { status }),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::MCP_LIST => match parse_params::<McpListParams>(params_val) {
            Ok(params) => {
                let servers = runtime.list_mcp_servers(params.include_disabled);
                ok_response(id, &McpListResult { servers })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MCP_ADD => match parse_params::<McpAddParams>(params_val) {
            Ok(params) => match runtime.add_mcp_server(params.config) {
                Ok(servers) => ok_response(id, &McpAddResult { servers }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MCP_REMOVE => match parse_params::<McpRemoveParams>(params_val) {
            Ok(params) => match runtime.remove_mcp_server(&params.name) {
                Ok(servers) => ok_response(id, &McpRemoveResult { servers }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MCP_TOGGLE => match parse_params::<McpToggleParams>(params_val) {
            Ok(params) => match runtime.toggle_mcp_server(&params.name, params.enabled) {
                Ok(server) => ok_response(id, &McpToggleResult { server }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PROJECT_CREATE => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<ProjectCreateParams>(params_val) {
                Ok(params) => match service.create_project(params) {
                    Ok(project) => ok_response(id, &ProjectCreateResult { project }),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::PROJECT_LIST => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<ProjectListParams>(params_val) {
                Ok(params) => match service.store().list_projects(params.limit) {
                    Ok(projects) => ok_response(id, &ProjectListResult { projects }),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::internal_error(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::SESSION_CREATE => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<SessionCreateParams>(params_val) {
                Ok(params) => match service.create_session(params) {
                    Ok(session) => ok_response(id, &SessionCreateResult { session }),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::SESSION_LIST => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<SessionListParams>(params_val) {
                Ok(params) => match service
                    .store()
                    .list_sessions(&params.project_id, params.limit)
                {
                    Ok(sessions) => ok_response(id, &SessionListResult { sessions }),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::internal_error(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::CONTROL_PLAN => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<ControlPlanParams>(params_val) {
                Ok(params) => match service.plan_session(params) {
                    Ok(planned) => ok_response(id, &planned),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::CONTROL_RUN => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<ControlRunParams>(params_val) {
                Ok(params) => match service.run_session(&params) {
                    Ok(ran) => ok_response(id, &ran),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::CONTROL_STATUS => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<ControlStatusParams>(params_val) {
                Ok(params) => match service.session_status(&params.session_id) {
                    Ok(status) => ok_response(id, &status),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::THREAD_INFO => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<ThreadInfoParams>(params_val) {
                Ok(params) => match service.thread_info(&params.thread_id) {
                    Ok(thread) => ok_response(id, &ThreadInfoResult { thread }),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::HIERARCHY_SNAPSHOT => match runtime.hierarchy() {
            None => hierarchy_unavailable(id),
            Some(service) => match parse_params::<HierarchySnapshotParams>(params_val) {
                Ok(params) => match service.snapshot(params.limit) {
                    Ok(snapshot) => ok_response(id, &snapshot),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::internal_error(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            },
        },
        names::MEMORY_LIST => match parse_params::<MemoryListParams>(params_val) {
            Ok(params) => match runtime.memory_list(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_SEARCH => match parse_params::<MemorySearchParams>(params_val) {
            Ok(params) => match runtime.memory_search(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_SAVE => match parse_params::<MemorySaveParams>(params_val) {
            Ok(params) => match runtime.memory_save(params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_DELETE => match parse_params::<MemoryDeleteParams>(params_val) {
            Ok(params) => match runtime.memory_delete(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_PIN => match parse_params::<MemoryPinParams>(params_val) {
            Ok(params) => match runtime.memory_pin(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::MEMORY_GRAPH => match parse_params::<MemoryGraphParams>(params_val) {
            Ok(params) => match runtime.memory_graph(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_OAUTH_START
        | names::MEMORY_ASK
        | names::MEMORY_ORGANIZE
        | names::MEMORY_VOICE_INGEST => JsonRpcResponse::err(
            Some(id),
            JsonRpcError::internal_error(format!(
                "method `{}` requires async dispatch",
                req.method
            )),
        ),
        names::MEMORY_COMMITMENTS_LIST => {
            match parse_params::<MemoryCommitmentsListParams>(params_val) {
                Ok(params) => match runtime.memory_commitments_list(&params) {
                    Ok(result) => ok_response(id, &result),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::internal_error(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::MEMORY_COMMITMENTS_UPDATE => {
            match parse_params::<MemoryCommitmentsUpdateParams>(params_val) {
                Ok(params) => match runtime.memory_commitments_update(&params) {
                    Ok(result) => ok_response(id, &result),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::PLUGIN_REGISTRY_SYNC => match parse_params::<PluginRegistrySyncParams>(params_val) {
            Ok(params) => match runtime.sync_plugin_registry(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_LIST_AVAILABLE => {
            match parse_params::<PluginListAvailableParams>(params_val) {
                Ok(params) => match runtime.list_available_plugins(&params) {
                    Ok(plugins) => ok_response(id, &PluginListAvailableResult { plugins }),
                    Err(err) => plugin_error_response(id, &err),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::PLUGIN_LIST_INSTALLED => {
            match parse_params::<PluginListInstalledParams>(params_val) {
                Ok(params) => match runtime.list_installed_plugins(&params) {
                    Ok(plugins) => ok_response(id, &PluginListInstalledResult { plugins }),
                    Err(err) => plugin_error_response(id, &err),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::PLUGIN_INSTALL => match parse_params::<PluginInstallParams>(params_val) {
            Ok(params) => match runtime.install_plugin(&params.plugin_id) {
                Ok(plugin) => ok_response(id, &PluginInstallResult { plugin }),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_UNINSTALL => match parse_params::<PluginUninstallParams>(params_val) {
            Ok(params) => match runtime.uninstall_plugin(&params.plugin_id) {
                Ok(removed) => ok_response(
                    id,
                    &PluginUninstallResult {
                        plugin_id: params.plugin_id,
                        removed,
                    },
                ),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_SET_ENABLED => match parse_params::<PluginSetEnabledParams>(params_val) {
            Ok(params) => match runtime.set_plugin_enabled(&params.plugin_id, params.enabled) {
                Ok(plugin) => ok_response(id, &PluginSetEnabledResult { plugin }),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SCHEDULE_LIST => match parse_params::<ScheduleListParams>(params_val) {
            Ok(params) => match runtime.schedule_list(&params) {
                Ok(jobs) => ok_response(id, &ScheduleListResult { jobs }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SCHEDULE_ADD => match parse_params::<ScheduleAddParams>(params_val) {
            Ok(params) => match runtime.schedule_add(params) {
                Ok(job) => ok_response(id, &ScheduleAddResult { job }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SCHEDULE_REMOVE => match parse_params::<ScheduleRemoveParams>(params_val) {
            Ok(params) => match runtime.schedule_remove(&params) {
                Ok(removed) => ok_response(
                    id,
                    &ScheduleRemoveResult {
                        id: params.id,
                        removed,
                    },
                ),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SCHEDULE_SET_ENABLED => match parse_params::<ScheduleSetEnabledParams>(params_val) {
            Ok(params) => match runtime.schedule_set_enabled(&params) {
                Ok(job) => ok_response(id, &ScheduleSetEnabledResult { job }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SKILL_LIST => match parse_params::<SkillListParams>(params_val) {
            Ok(params) => match runtime.skill_list(&params) {
                Ok(skills) => ok_response(id, &SkillListResult { skills }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SKILL_READ => match parse_params::<SkillReadParams>(params_val) {
            Ok(params) => match runtime.skill_read(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SKILL_DRAFT_FROM_THREAD => {
            match parse_params::<SkillDraftFromThreadParams>(params_val) {
                Ok(params) => match runtime.skill_draft_from_thread(&params) {
                    Ok(draft) => ok_response(id, &SkillDraftFromThreadResult { draft }),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::SKILL_SAVE => match parse_params::<SkillSaveParams>(params_val) {
            Ok(params) => match runtime.skill_save(&params) {
                Ok(skill) => ok_response(id, &SkillSaveResult { skill }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SKILL_SET_ENABLED => match parse_params::<SkillSetEnabledParams>(params_val) {
            Ok(params) => match runtime.skill_set_enabled(&params) {
                Ok(skill) => ok_response(id, &SkillSetEnabledResult { skill }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BOARD_LIST => match parse_params::<BoardListParams>(params_val) {
            Ok(params) => match runtime.board_list(&params) {
                Ok(cards) => ok_response(id, &BoardListResult { cards }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BOARD_CARD_CREATE => match parse_params::<BoardCardCreateParams>(params_val) {
            Ok(params) => match runtime.board_card_create(params) {
                Ok(card) => ok_response(id, &BoardCardCreateResult { card }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BOARD_CARD_MOVE => match parse_params::<BoardCardMoveParams>(params_val) {
            Ok(params) => match runtime.board_card_move(&params) {
                Ok(card) => ok_response(id, &BoardCardMoveResult { card }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BOARD_CARD_APPROVE_MERGE => {
            match parse_params::<BoardCardApproveMergeParams>(params_val) {
                Ok(params) => match runtime.board_card_approve_merge(&params) {
                    Ok(result) => ok_response(id, &result),
                    Err(err) => JsonRpcResponse::err(
                        Some(id),
                        JsonRpcError::invalid_params(err.to_string()),
                    ),
                },
                Err(err) => JsonRpcResponse::err(Some(id), err),
            }
        }
        names::BOARD_CARD_REJECT => match parse_params::<BoardCardRejectParams>(params_val) {
            Ok(params) => match runtime.board_card_reject(&params) {
                Ok(card) => ok_response(id, &BoardCardRejectResult { card }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BUDGET_STATUS => match parse_params::<BudgetStatusParams>(params_val) {
            Ok(params) => {
                let quotas = runtime.budget_status(&params);
                ok_response(id, &BudgetStatusResult { quotas })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BUDGET_SET_LIMIT => match parse_params::<BudgetSetLimitParams>(params_val) {
            Ok(params) => match runtime.budget_set_limit(params) {
                Ok(quota) => ok_response(id, &BudgetSetLimitResult { quota }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BUDGET_ACKNOWLEDGE => match parse_params::<BudgetAcknowledgeParams>(params_val) {
            Ok(params) => match runtime.budget_acknowledge(&params) {
                Ok(quota) => ok_response(id, &BudgetAcknowledgeResult { quota }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::BUDGET_RESET => match parse_params::<BudgetResetParams>(params_val) {
            Ok(params) => match runtime.budget_reset(&params) {
                Ok(quotas) => ok_response(id, &BudgetResetResult { quotas }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::SWARM_RUN => JsonRpcResponse::err(
            Some(id),
            JsonRpcError::with_data(
                error_codes::METHOD_NOT_FOUND,
                "swarm/run is not served by agent-harness; run `darkhorse swarm run <goal>` and the Studio streams its progress",
                json!({
                    "method": names::SWARM_RUN,
                    "supported": false,
                    "cli": "darkhorse swarm run <goal>",
                }),
            ),
        ),
        other => JsonRpcResponse::err(Some(id), JsonRpcError::method_not_found(other)),
    }
}

fn hierarchy_unavailable(id: agent_protocol::RequestId) -> JsonRpcResponse {
    JsonRpcResponse::err(
        Some(id),
        JsonRpcError::internal_error(
            "hierarchy store is not configured for this harness; start it with --workspace and a config dir",
        ),
    )
}

fn plugin_error_response(id: agent_protocol::RequestId, err: &HarnessError) -> JsonRpcResponse {
    match err {
        HarnessError::Plugin(agent_core::PluginError::NotYetSupported {
            plugin_id,
            kind,
            reason,
        }) => JsonRpcResponse::err(
            Some(id),
            JsonRpcError::with_data(
                error_codes::INVALID_PARAMS,
                err.to_string(),
                json!({
                    "code": "not_yet_supported",
                    "plugin_id": plugin_id,
                    "kind": kind,
                    "reason": reason,
                }),
            ),
        ),
        HarnessError::Plugin(
            agent_core::PluginError::PluginNotFound(_)
            | agent_core::PluginError::InvalidManifest(_)
            | agent_core::PluginError::UnsupportedSchemaVersion { .. }
            | agent_core::PluginError::PathTraversal { .. }
            | agent_core::PluginError::RegistryNotSynced,
        ) => JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string())),
        _ => JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string())),
    }
}

fn parse_params<T: DeserializeOwned>(value: Value) -> Result<T, JsonRpcError> {
    serde_json::from_value(value).map_err(|err| JsonRpcError::invalid_params(err.to_string()))
}

fn ok_response<T: serde::Serialize>(id: agent_protocol::RequestId, payload: &T) -> JsonRpcResponse {
    match JsonRpcResponse::ok_typed(id.clone(), payload) {
        Ok(resp) => resp,
        Err(err) => JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string())),
    }
}

/// Requests one connection may have running at once.
const MAX_IN_FLIGHT_REQUESTS: usize = 64;
/// Largest inbound WebSocket message; voice ingest sends base64 audio.
const MAX_WS_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

/// Runs a request on its own task, or returns the reply to send straight away.
fn start_request(
    runtime: &Arc<HarnessRuntime>,
    req: JsonRpcRequest,
    in_flight: &Arc<Semaphore>,
    responses: &mpsc::Sender<JsonRpcResponse>,
) -> Option<JsonRpcResponse> {
    // These release running requests, so a full connection must not refuse them.
    if matches!(
        req.method.as_str(),
        names::APPROVAL_RESPOND | names::TURN_CANCEL | names::GOAL_STOP
    ) {
        return Some(dispatch_request(runtime, req));
    }
    let Ok(permit) = Arc::clone(in_flight).try_acquire_owned() else {
        let busy = format!("server busy: {MAX_IN_FLIGHT_REQUESTS} requests already in flight");
        return Some(JsonRpcResponse::err(
            Some(req.id),
            JsonRpcError::internal_error(busy),
        ));
    };
    let runtime = Arc::clone(runtime);
    let responses = responses.clone();
    tokio::spawn(async move {
        let resp = dispatch_request_async(&runtime, req).await;
        let _ = responses.send(resp).await;
        drop(permit);
    });
    None
}

// An oversized message must not take the connection down with it.
async fn write_bounded<W: AsyncWrite + Unpin>(
    codec: &StdioCodec,
    writer: &mut W,
    message: RpcMessage,
) -> Result<(), HarnessError> {
    let Err(err) = agent_core::codec::write_message_async(codec, writer, &message).await else {
        return Ok(());
    };
    if !matches!(err, ProtocolError::LineTooLong { .. }) {
        return Err(err.into());
    }
    warn!(error = %err, "outbound message exceeds the line limit");
    // Events are dropped; a request still has to be answered.
    let RpcMessage::Response(resp) = message else {
        return Ok(());
    };
    let reply = JsonRpcResponse::err(resp.id, JsonRpcError::internal_error(err.to_string()));
    let reply = RpcMessage::Response(reply);
    match agent_core::codec::write_message_async(codec, writer, &reply).await {
        Err(ProtocolError::LineTooLong { .. }) => Ok(()),
        other => Ok(other?),
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct StdioServer {
    codec: StdioCodec,
}

impl StdioServer {
    pub fn new(codec: StdioCodec) -> Self {
        Self { codec }
    }

    pub async fn run<R, W>(
        &self,
        runtime: Arc<HarnessRuntime>,
        mut reader: R,
        mut writer: W,
    ) -> Result<(), HarnessError>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut events = runtime.subscribe();
        if let Err(err) = runtime.recover_incomplete_turns() {
            warn!(error = %err, "startup session recovery failed");
        }

        // The line reader is not cancel-safe, so it runs on its own future and never sits in select!.
        let (in_tx, mut in_rx) = mpsc::channel::<Result<Option<RpcMessage>, ProtocolError>>(16);
        let codec = &self.codec;
        let reader_loop = async move {
            loop {
                let incoming =
                    agent_core::codec::read_message_async::<_, RpcMessage>(codec, &mut reader)
                        .await;
                let at_eof = matches!(incoming, Ok(None));
                if in_tx.send(incoming).await.is_err() || at_eof {
                    break;
                }
            }
            std::future::pending::<()>().await;
        };

        let main_loop = async {
            let (resp_tx, mut resp_rx) = mpsc::channel::<JsonRpcResponse>(64);
            let mut resp_tx = Some(resp_tx);
            let in_flight = Arc::new(Semaphore::new(MAX_IN_FLIGHT_REQUESTS));
            let mut eof = false;

            loop {
                if eof {
                    let Some(resp) = resp_rx.recv().await else {
                        break;
                    };
                    write_bounded(&self.codec, &mut writer, RpcMessage::Response(resp)).await?;
                    continue;
                }
                tokio::select! {
                    incoming = in_rx.recv() => {
                        match incoming {
                            Some(Ok(Some(RpcMessage::Request(req)))) => {
                                if let Some(tx) = &resp_tx
                                    && let Some(resp) = start_request(&runtime, req, &in_flight, tx)
                                {
                                    write_bounded(&self.codec, &mut writer, RpcMessage::Response(resp)).await?;
                                }
                            }
                            Some(Ok(Some(_))) => {}
                            Some(Ok(None)) | None => {
                                eof = true;
                                resp_tx.take();
                            }
                            Some(Err(err)) => {
                                let resp = JsonRpcResponse::err(None, JsonRpcError::parse_error(err.to_string()));
                                write_bounded(&self.codec, &mut writer, RpcMessage::Response(resp)).await?;
                            }
                        }
                    }
                    Some(resp) = resp_rx.recv() => {
                        write_bounded(&self.codec, &mut writer, RpcMessage::Response(resp)).await?;
                    }
                    event = events.recv() => {
                        match event {
                            Ok(ev) => {
                                if let Ok(notif) = JsonRpcNotification::typed(names::HARNESS_EVENT, &ev) {
                                    write_bounded(&self.codec, &mut writer, RpcMessage::Notification(notif)).await?;
                                }
                            }
                            Err(RecvError::Lagged(_)) => {}
                            Err(RecvError::Closed) => break,
                        }
                    }
                }
            }
            Ok::<(), HarnessError>(())
        };

        tokio::select! {
            res = main_loop => res,
            () = reader_loop => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WsServer;

#[derive(Clone)]
struct WsState {
    runtime: Arc<HarnessRuntime>,
    token: Arc<String>,
}

impl WsServer {
    pub async fn bind(
        addr: &str,
        runtime: Arc<HarnessRuntime>,
    ) -> Result<(SocketAddr, String, JoinHandle<Result<(), HarnessError>>), HarnessError> {
        let token = uuid::Uuid::new_v4().simple().to_string();
        Self::bind_with_token(addr, runtime, token).await
    }

    pub async fn bind_remote(
        addr: &str,
        runtime: Arc<HarnessRuntime>,
    ) -> Result<(SocketAddr, String, JoinHandle<Result<(), HarnessError>>), HarnessError> {
        let token = uuid::Uuid::new_v4().simple().to_string();
        Self::bind_inner(addr, runtime, token, true).await
    }

    pub async fn bind_with_token(
        addr: &str,
        runtime: Arc<HarnessRuntime>,
        token: String,
    ) -> Result<(SocketAddr, String, JoinHandle<Result<(), HarnessError>>), HarnessError> {
        Self::bind_inner(addr, runtime, token, false).await
    }

    pub async fn bind_remote_with_token(
        addr: &str,
        runtime: Arc<HarnessRuntime>,
        token: String,
    ) -> Result<(SocketAddr, String, JoinHandle<Result<(), HarnessError>>), HarnessError> {
        Self::bind_inner(addr, runtime, token, true).await
    }

    async fn bind_inner(
        addr: &str,
        runtime: Arc<HarnessRuntime>,
        token: String,
        allow_remote: bool,
    ) -> Result<(SocketAddr, String, JoinHandle<Result<(), HarnessError>>), HarnessError> {
        if token.trim().is_empty() {
            return Err(HarnessError::InvalidState(
                "harness token must not be empty".to_owned(),
            ));
        }
        if !allow_remote && !binds_loopback_only(addr) {
            return Err(HarnessError::InvalidState(format!(
                "refusing to bind `{addr}`: the app-server binds loopback only; pass the remote-bind opt-in (CLI: `darkhorse serve --allow-remote`) to expose it"
            )));
        }
        let listener = TcpListener::bind(addr).await?;
        let bound_addr = listener.local_addr()?;
        if let Err(err) = runtime.recover_incomplete_turns() {
            warn!(error = %err, "startup session recovery failed");
        }
        let app = Self::router(runtime, token.clone());
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await?;
            Ok(())
        });
        Ok((bound_addr, token, handle))
    }

    fn router(runtime: Arc<HarnessRuntime>, token: String) -> Router {
        Router::new()
            .route("/health", get(health_handler))
            .route("/ws", get(ws_upgrade_handler))
            .with_state(WsState {
                runtime,
                token: Arc::new(token),
            })
    }
}

fn binds_loopback_only(addr: &str) -> bool {
    if let Ok(socket) = addr.parse::<SocketAddr>() {
        return socket.ip().is_loopback();
    }
    let host = addr
        .rsplit_once(':')
        .map_or(addr, |(host, _port)| host)
        .trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost")
}

const ALLOWED_WS_ORIGINS: [&str; 7] = [
    "http://localhost",
    "http://127.0.0.1",
    "https://localhost",
    "https://127.0.0.1",
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

fn origin_is_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get("origin").and_then(|value| value.to_str().ok()) else {
        return true;
    };
    let lowered = origin.trim().to_ascii_lowercase();
    ALLOWED_WS_ORIGINS.iter().any(|allowed| {
        lowered == *allowed
            || lowered
                .strip_prefix(allowed)
                .is_some_and(|rest| rest.starts_with(':'))
    })
}

fn restrict_access_mode(current: AccessMode, requested: Option<AccessMode>) -> AccessMode {
    match requested {
        Some(mode) if access_mode_rank(mode) <= access_mode_rank(current) => mode,
        Some(_) => {
            warn!("ignoring wire access_mode escalation; use policy/set_access_mode");
            current
        }
        None => current,
    }
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({ "status": "ok" }))
}

async fn ws_upgrade_handler(
    ws: WebSocketUpgrade,
    State(state): State<WsState>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if !origin_is_allowed(&headers) {
        return (
            StatusCode::FORBIDDEN,
            "cross-origin WebSocket connections are not allowed",
        )
            .into_response();
    }
    let header_token = headers
        .get("x-darkhorse-token")
        .and_then(|value| value.to_str().ok());
    let provided = query
        .get("token")
        .map_or(header_token, |value| Some(value.as_str()));
    if provided != Some(state.token.as_str()) {
        return (StatusCode::UNAUTHORIZED, "missing or invalid harness token").into_response();
    }
    let runtime = state.runtime;
    ws.max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| handle_ws_connection(socket, runtime))
        .into_response()
}

async fn handle_ws_connection(socket: WebSocket, runtime: Arc<HarnessRuntime>) {
    let (mut sink, mut stream) = socket.split();
    let mut events = runtime.subscribe();
    let (resp_tx, mut resp_rx) = mpsc::channel::<JsonRpcResponse>(64);
    let in_flight = Arc::new(Semaphore::new(MAX_IN_FLIGHT_REQUESTS));

    // Approvals rehydrated at startup were broadcast before any client connected.
    for event in runtime.approvals().pending_replay_events() {
        if let Ok(notif) = JsonRpcNotification::typed(names::HARNESS_EVENT, &event)
            && let Ok(serialized) = serde_json::to_string(&RpcMessage::Notification(notif))
            && sink.send(Message::Text(serialized.into())).await.is_err()
        {
            return;
        }
    }

    loop {
        tokio::select! {
            ws_msg = stream.next() => {
                match ws_msg {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<RpcMessage>(text.as_str()) {
                            Ok(RpcMessage::Request(req)) => {
                                if let Some(resp) = start_request(&runtime, req, &in_flight, &resp_tx)
                                    && let Ok(serialized) = serde_json::to_string(&RpcMessage::Response(resp))
                                    && sink.send(Message::Text(serialized.into())).await.is_err()
                                {
                                    break;
                                }
                            }
                            Ok(_) => {}
                            Err(err) => {
                                let resp = JsonRpcResponse::err(None, JsonRpcError::parse_error(err.to_string()));
                                if let Ok(serialized) = serde_json::to_string(&RpcMessage::Response(resp))
                                    && sink.send(Message::Text(serialized.into())).await.is_err()
                                {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
            Some(resp) = resp_rx.recv() => {
                if let Ok(serialized) = serde_json::to_string(&RpcMessage::Response(resp))
                    && sink.send(Message::Text(serialized.into())).await.is_err()
                {
                    break;
                }
            }
            ev = events.recv() => {
                match ev {
                    Ok(event) => {
                        if let Ok(notif) = JsonRpcNotification::typed(names::HARNESS_EVENT, &event)
                            && let Ok(serialized) = serde_json::to_string(&RpcMessage::Notification(notif))
                            && sink.send(Message::Text(serialized.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn origin_headers(origin: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("origin", HeaderValue::from_static(origin));
        headers
    }

    #[test]
    fn wire_requests_cannot_escalate_the_access_mode() {
        assert_eq!(
            restrict_access_mode(AccessMode::ReadOnly, Some(AccessMode::FullAccess)),
            AccessMode::ReadOnly
        );
        assert_eq!(
            restrict_access_mode(AccessMode::WorkspaceWrite, Some(AccessMode::FullAccess)),
            AccessMode::WorkspaceWrite
        );
        assert_eq!(
            restrict_access_mode(AccessMode::FullAccess, Some(AccessMode::FullAccess)),
            AccessMode::FullAccess
        );
        assert_eq!(
            restrict_access_mode(AccessMode::FullAccess, Some(AccessMode::ReadOnly)),
            AccessMode::ReadOnly
        );
        assert_eq!(
            restrict_access_mode(AccessMode::WorkspaceWrite, None),
            AccessMode::WorkspaceWrite
        );
    }

    #[test]
    fn bind_guard_accepts_loopback_only() {
        assert!(binds_loopback_only("127.0.0.1:7878"));
        assert!(binds_loopback_only("127.0.0.1:0"));
        assert!(binds_loopback_only("localhost:7878"));
        assert!(binds_loopback_only("LOCALHOST:7878"));
        assert!(binds_loopback_only("[::1]:7878"));
        assert!(!binds_loopback_only("0.0.0.0:7878"));
        assert!(!binds_loopback_only("[::]:7878"));
        assert!(!binds_loopback_only("192.168.1.20:7878"));
        assert!(!binds_loopback_only("harness.example.com:7878"));
        assert!(!binds_loopback_only("0.0.0.0"));
    }

    #[test]
    fn origin_guard_allows_loopback_and_tauri_only() {
        assert!(origin_is_allowed(&HeaderMap::new()));
        assert!(origin_is_allowed(&origin_headers("http://localhost:1420")));
        assert!(origin_is_allowed(&origin_headers("http://127.0.0.1:7878")));
        assert!(origin_is_allowed(&origin_headers("tauri://localhost")));
        assert!(origin_is_allowed(&origin_headers(
            "https://tauri.localhost"
        )));
        assert!(!origin_is_allowed(&origin_headers("https://evil.example")));
        assert!(!origin_is_allowed(&origin_headers(
            "http://localhost.evil.example"
        )));
        assert!(!origin_is_allowed(&origin_headers(
            "http://127.0.0.1.evil.example"
        )));
    }
}
