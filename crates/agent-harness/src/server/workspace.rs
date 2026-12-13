use std::sync::Arc;

use agent_protocol::methods::names;
use agent_protocol::{
    JsonRpcError, JsonRpcResponse, RequestId, WorkspaceGitAcceptParams, WorkspaceGitDiffParams,
    WorkspaceGitRevertParams, WorkspaceGitStatusParams,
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
        names::WORKSPACE_GIT_STATUS => match parse_params::<WorkspaceGitStatusParams>(params_val) {
            Ok(params) => match runtime.workspace_git_status(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::WORKSPACE_GIT_DIFF => match parse_params::<WorkspaceGitDiffParams>(params_val) {
            Ok(params) => match runtime.workspace_git_diff(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::WORKSPACE_GIT_ACCEPT => match parse_params::<WorkspaceGitAcceptParams>(params_val) {
            Ok(params) => match runtime.workspace_git_accept(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => {
                    JsonRpcResponse::err(Some(id), JsonRpcError::invalid_params(err.to_string()))
                }
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::WORKSPACE_GIT_REVERT => match parse_params::<WorkspaceGitRevertParams>(params_val) {
            Ok(params) => match runtime.workspace_git_revert(&params) {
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
