use std::sync::Arc;

use agent_protocol::methods::names;
use agent_protocol::{
    ControlStatusParams, HierarchySnapshotParams, JsonRpcError, JsonRpcResponse,
    ProjectCreateParams, ProjectCreateResult, ProjectListParams, ProjectListResult, RequestId,
    SessionCreateParams, SessionCreateResult, SessionListParams, SessionListResult,
    ThreadInfoParams, ThreadInfoResult,
};
use serde_json::Value;

use crate::runtime::HarnessRuntime;
use crate::server::codec::{hierarchy_unavailable, ok_response, parse_params};

pub(crate) fn try_handle(
    runtime: &Arc<HarnessRuntime>,
    method: &str,
    id: RequestId,
    params_val: Value,
) -> Option<JsonRpcResponse> {
    Some(match method {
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
        _ => return None,
    })
}
