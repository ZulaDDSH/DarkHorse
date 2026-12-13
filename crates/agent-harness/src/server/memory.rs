use std::sync::Arc;

use agent_protocol::methods::names;
use agent_protocol::{
    JsonRpcError, JsonRpcResponse, MemoryDeleteParams, MemoryListParams, MemoryPinParams,
    MemorySaveParams, MemorySearchParams, RequestId,
};
use serde_json::Value;

use crate::runtime::HarnessRuntime;
use crate::server::codec::{ok_response, parse_params};

pub(crate) fn try_handle(
    runtime: &Arc<HarnessRuntime>,
    method: &str,
    id: RequestId,
    params_val: Value,
) -> Option<JsonRpcResponse> {
    Some(match method {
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
        _ => return None,
    })
}
