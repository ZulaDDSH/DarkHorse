use std::sync::Arc;

use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalRespondParams, ApprovalRespondResult, ConnectorConfigureParams,
    ConnectorConfigureResult, ConnectorLogoutParams, ConnectorLogoutResult,
    ConnectorOAuthStartParams, ConnectorStatusParams, ConnectorStatusResult, JsonRpcError,
    JsonRpcResponse, McpAddParams, McpAddResult, McpListParams, McpListResult, McpRemoveParams,
    McpRemoveResult, McpToggleParams, McpToggleResult, RequestId, ThreadCreateParams,
    ThreadCreateResult, ThreadForkParams, ThreadListParams, ThreadListResult, ThreadResumeParams,
    ThreadResumeResult, ThreadRewindParams, ThreadSetModelParams, TurnCancelParams,
    TurnCancelResult, TurnId, TurnStartParams, TurnStartResult,
};
use serde_json::Value;
use tracing::warn;

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;
use crate::server::codec::{ok_response, parse_params};

#[allow(clippy::too_many_lines)]
pub(crate) fn try_handle(
    runtime: &Arc<HarnessRuntime>,
    method: &str,
    id: RequestId,
    params_val: Value,
) -> Option<JsonRpcResponse> {
    Some(match method {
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
            Ok(params) => match runtime.list_threads(&params) {
                Ok(threads) => ok_response(
                    id,
                    &ThreadListResult {
                        threads,
                        next_cursor: None,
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
        names::THREAD_SET_MODEL => match parse_params::<ThreadSetModelParams>(params_val) {
            Ok(params) => match runtime.set_thread_model(params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::TURN_START => match parse_params::<TurnStartParams>(params_val) {
            Ok(params) => {
                let turn_id = TurnId::new_v4();
                let rt = Arc::clone(runtime);
                let tid = params.thread_id.clone();
                let turn_clone = turn_id.clone();
                tokio::spawn(async move {
                    if let Err(err) = rt
                        .run_turn(&tid, &turn_clone, params.input, params.model)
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
        names::APPROVAL_RESPOND => match parse_params::<ApprovalRespondParams>(params_val) {
            Ok(params) => {
                let accepted = runtime.resolve_approval(&params.approval_id, params.decision);
                ok_response(id, &ApprovalRespondResult { accepted })
            }
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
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
            Ok(params) => match runtime.configure_connector(params) {
                Ok(status) => ok_response(id, &ConnectorConfigureResult { status }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_LOGOUT => match parse_params::<ConnectorLogoutParams>(params_val) {
            Ok(params) => match runtime.logout_connector(&params.provider) {
                Ok(status) => ok_response(id, &ConnectorLogoutResult { status }),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::CONNECTOR_OAUTH_START => match parse_params::<ConnectorOAuthStartParams>(params_val)
        {
            Ok(params) => match runtime.start_connector_oauth(params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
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
        _ => return None,
    })
}
