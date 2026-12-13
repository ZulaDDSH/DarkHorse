use agent_protocol::{JsonRpcError, JsonRpcResponse, RequestId};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::HarnessError;

pub(crate) fn parse_params<T: DeserializeOwned>(value: Value) -> Result<T, JsonRpcError> {
    serde_json::from_value(value).map_err(|err| JsonRpcError::invalid_params(err.to_string()))
}

pub(crate) fn ok_response<T: serde::Serialize>(id: RequestId, payload: &T) -> JsonRpcResponse {
    match JsonRpcResponse::ok_typed(id.clone(), payload) {
        Ok(resp) => resp,
        Err(err) => JsonRpcResponse::err(Some(id), JsonRpcError::internal_error(err.to_string())),
    }
}

pub(crate) fn hierarchy_unavailable(id: RequestId) -> JsonRpcResponse {
    JsonRpcResponse::err(
        Some(id),
        JsonRpcError::internal_error(
            "hierarchy store is not configured for this harness; start it with --workspace and a config dir",
        ),
    )
}

pub(crate) fn plugin_error_response(id: RequestId, err: &HarnessError) -> JsonRpcResponse {
    match err {
        HarnessError::Plugin(agent_core::PluginError::NotYetSupported {
            plugin_id,
            kind,
            reason,
        }) => JsonRpcResponse::err(
            Some(id),
            JsonRpcError::with_data(
                agent_protocol::error_codes::INVALID_PARAMS,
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
