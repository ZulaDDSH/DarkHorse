use std::sync::Arc;

use agent_protocol::methods::names;
use agent_protocol::{JsonRpcError, JsonRpcRequest, JsonRpcResponse, error_codes};
use serde_json::json;

use crate::runtime::HarnessRuntime;
use crate::server::{core, hierarchy, memory, plugins, workspace};

pub fn dispatch_request(runtime: &Arc<HarnessRuntime>, req: JsonRpcRequest) -> JsonRpcResponse {
    if let Err(err) = req.validate() {
        return JsonRpcResponse::err(Some(req.id), JsonRpcError::invalid_request(err.to_string()));
    }

    let id = req.id;
    let method = req.method.clone();
    let params_val = req.params.unwrap_or_else(|| json!({}));

    if let Some(resp) = core::try_handle(runtime, &method, id.clone(), params_val.clone()) {
        return resp;
    }
    if let Some(resp) = hierarchy::try_handle(runtime, &method, id.clone(), params_val.clone()) {
        return resp;
    }
    if let Some(resp) = memory::try_handle(runtime, &method, id.clone(), params_val.clone()) {
        return resp;
    }
    if let Some(resp) = plugins::try_handle(runtime, &method, id.clone(), params_val.clone()) {
        return resp;
    }
    if let Some(resp) = workspace::try_handle(runtime, &method, id.clone(), params_val.clone()) {
        return resp;
    }

    match method.as_str() {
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
