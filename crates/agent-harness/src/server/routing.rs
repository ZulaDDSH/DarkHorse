use std::sync::Arc;

use agent_protocol::methods::names;
use agent_protocol::{JsonRpcError, JsonRpcRequest, JsonRpcResponse, error_codes};
use serde_json::json;

use crate::runtime::HarnessRuntime;
use crate::server::{core, hierarchy, memory, plugins, workspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub(super) enum DispatchOrigin {
    Trusted,
    Remote,
}

fn is_read_only_method(method: &str) -> bool {
    matches!(
        method,
        names::THREAD_LIST
            | names::THREAD_RESUME
            | names::THREAD_FORK
            | names::THREAD_INFO
            | names::PROJECT_LIST
            | names::SESSION_LIST
            | names::CONTROL_STATUS
            | names::HIERARCHY_SNAPSHOT
            | names::CONNECTOR_STATUS
            | names::MCP_LIST
            | names::MEMORY_LIST
            | names::MEMORY_SEARCH
            | names::PLUGIN_LIST_AVAILABLE
            | names::PLUGIN_LIST_INSTALLED
            | names::WORKSPACE_GIT_STATUS
            | names::WORKSPACE_GIT_DIFF
    )
}

fn is_mutating_method(method: &str) -> bool {
    matches!(
        method,
        names::THREAD_CREATE
            | names::THREAD_REWIND
            | names::THREAD_SET_MODEL
            | names::TURN_START
            | names::TURN_CANCEL
            | names::APPROVAL_RESPOND
            | names::CONNECTOR_CONFIGURE
            | names::CONNECTOR_LOGOUT
            | names::CONNECTOR_OAUTH_START
            | names::MCP_ADD
            | names::MCP_REMOVE
            | names::MCP_TOGGLE
            | names::PROJECT_CREATE
            | names::SESSION_CREATE
            | names::CONTROL_PLAN
            | names::CONTROL_RUN
            | names::MEMORY_SAVE
            | names::MEMORY_DELETE
            | names::MEMORY_PIN
            | names::PLUGIN_REGISTRY_SYNC
            | names::PLUGIN_INSTALL
            | names::PLUGIN_UNINSTALL
            | names::PLUGIN_SET_ENABLED
            | names::WORKSPACE_GIT_ACCEPT
            | names::WORKSPACE_GIT_REVERT
    )
}

fn is_remote_blocked_method(method: &str) -> bool {
    matches!(
        method,
        names::WORKSPACE_GIT_ACCEPT | names::WORKSPACE_GIT_REVERT
    )
}

fn is_known_method(method: &str) -> bool {
    is_read_only_method(method) || is_mutating_method(method) || method == names::SWARM_RUN
}

pub fn dispatch_request(runtime: &Arc<HarnessRuntime>, req: JsonRpcRequest) -> JsonRpcResponse {
    dispatch_request_as(runtime, req, DispatchOrigin::Trusted)
}

pub(super) fn dispatch_request_as(
    runtime: &Arc<HarnessRuntime>,
    req: JsonRpcRequest,
    origin: DispatchOrigin,
) -> JsonRpcResponse {
    if let Err(err) = req.validate() {
        return JsonRpcResponse::err(Some(req.id), JsonRpcError::invalid_request(err.to_string()));
    }

    let id = req.id;
    let method = req.method.clone();
    let params_val = req.params.unwrap_or_else(|| json!({}));

    if origin == DispatchOrigin::Remote && is_remote_blocked_method(&method) {
        warn_remote_dispatch_denied(&method);
        return JsonRpcResponse::err(
            Some(id),
            JsonRpcError::with_data(
                -32001,
                "destructive workspace git mutations are not available over the remote transport",
                json!({
                    "method": method,
                    "origin": "remote",
                }),
            ),
        );
    }

    if !is_known_method(&method) {
        return JsonRpcResponse::err(Some(id), JsonRpcError::method_not_found(&method));
    }

    let resp = match method.as_str() {
        names::THREAD_CREATE
        | names::THREAD_LIST
        | names::THREAD_RESUME
        | names::THREAD_FORK
        | names::THREAD_REWIND
        | names::THREAD_SET_MODEL
        | names::TURN_START
        | names::TURN_CANCEL
        | names::APPROVAL_RESPOND
        | names::CONNECTOR_STATUS
        | names::CONNECTOR_CONFIGURE
        | names::CONNECTOR_LOGOUT
        | names::CONNECTOR_OAUTH_START
        | names::MCP_LIST
        | names::MCP_ADD
        | names::MCP_REMOVE
        | names::MCP_TOGGLE => core::try_handle(runtime, &method, id.clone(), params_val.clone()),
        names::PROJECT_CREATE
        | names::PROJECT_LIST
        | names::SESSION_CREATE
        | names::SESSION_LIST
        | names::CONTROL_STATUS
        | names::THREAD_INFO
        | names::HIERARCHY_SNAPSHOT => {
            hierarchy::try_handle(runtime, &method, id.clone(), params_val.clone())
        }
        names::MEMORY_LIST
        | names::MEMORY_SEARCH
        | names::MEMORY_SAVE
        | names::MEMORY_DELETE
        | names::MEMORY_PIN => memory::try_handle(runtime, &method, id.clone(), params_val.clone()),
        names::PLUGIN_REGISTRY_SYNC
        | names::PLUGIN_LIST_AVAILABLE
        | names::PLUGIN_LIST_INSTALLED
        | names::PLUGIN_INSTALL
        | names::PLUGIN_UNINSTALL
        | names::PLUGIN_SET_ENABLED => {
            plugins::try_handle(runtime, &method, id.clone(), params_val.clone())
        }
        names::WORKSPACE_GIT_STATUS
        | names::WORKSPACE_GIT_DIFF
        | names::WORKSPACE_GIT_ACCEPT
        | names::WORKSPACE_GIT_REVERT => {
            workspace::try_handle(runtime, &method, id.clone(), params_val.clone())
        }
        names::SWARM_RUN => Some(JsonRpcResponse::err(
            Some(id.clone()),
            JsonRpcError::with_data(
                error_codes::METHOD_NOT_FOUND,
                "swarm/run is not served by agent-harness; run `darkhorse swarm run <goal>` and the Studio streams its progress",
                json!({
                    "method": names::SWARM_RUN,
                    "supported": false,
                    "cli": "darkhorse swarm run <goal>",
                }),
            ),
        )),
        other => Some(JsonRpcResponse::err(
            Some(id.clone()),
            JsonRpcError::method_not_found(other),
        )),
    };

    match resp {
        Some(resp) => resp,
        None => JsonRpcResponse::err(Some(id), JsonRpcError::method_not_found(&method)),
    }
}

fn warn_remote_dispatch_denied(method: &str) {
    tracing::warn!(method, "remote dispatch restricted");
}
