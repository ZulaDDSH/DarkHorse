use std::collections::BTreeMap;

use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalRespondParams, ApprovalRespondResult,
    ConnectorStatusParams, ConnectorStatusResult, JsonRpcRequest, JsonRpcResponse, McpListParams,
    McpListResult, McpServerConfig, McpToggleParams, McpToggleResult, McpTransport, ProviderKind,
    RequestId, SubAgentId, SwarmRunParams, SwarmRunResult, ThreadCreateParams, ThreadCreateResult,
    ThreadId, ThreadListParams, ThreadListResult, ThreadResumeParams, ThreadResumeResult,
    ThreadSummary, TurnCancelParams, TurnCancelResult, TurnId, TurnStartParams, TurnStartResult,
};
use chrono::Utc;
use serde::Serialize;
use serde::de::DeserializeOwned;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn round_trip<T>(value: &T) -> Result<T, Box<dyn std::error::Error>>
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value)?;
    let decoded: T = serde_json::from_str(&json)?;
    assert_eq!(&decoded, value);
    Ok(decoded)
}

#[test]
fn rpc_method_payloads_round_trip() -> TestResult {
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let summary = ThreadSummary {
        thread_id: thread_id.clone(),
        title: Some("DarkHorse".to_owned()),
        workspace_dir: Some("e:/AI APP".to_owned()),
        created_at: now,
        updated_at: now,
        turn_count: 1,
    };

    let req = JsonRpcRequest::typed(
        RequestId::new("1"),
        names::THREAD_CREATE,
        &ThreadCreateParams {
            title: Some("DarkHorse".to_owned()),
            workspace_dir: Some("e:/AI APP".to_owned()),
            model: None,
        },
    )?;
    assert_eq!(req.method, "thread/create");
    round_trip(&req)?;

    let resp = JsonRpcResponse::ok_typed(
        RequestId::new("1"),
        &ThreadCreateResult {
            thread: summary.clone(),
        },
    )?;
    round_trip(&resp)?;

    round_trip(&ThreadListParams {
        limit: Some(25),
        cursor: None,
    })?;
    round_trip(&ThreadListResult {
        threads: vec![summary.clone()],
        next_cursor: None,
    })?;
    round_trip(&ThreadResumeParams {
        thread_id: thread_id.clone(),
    })?;
    round_trip(&ThreadResumeResult { thread: summary })?;
    round_trip(&TurnStartParams {
        thread_id: thread_id.clone(),
        input: "Implement workspace".to_owned(),
        model: None,
    })?;
    round_trip(&TurnStartResult {
        thread_id: thread_id.clone(),
        turn_id: turn_id.clone(),
    })?;
    round_trip(&TurnCancelParams {
        thread_id: thread_id.clone(),
        turn_id: turn_id.clone(),
    })?;
    round_trip(&TurnCancelResult { cancelled: true })?;
    round_trip(&ApprovalRespondParams {
        approval_id: ApprovalId::new_v4(),
        decision: ApprovalDecision::ApproveOnce,
    })?;
    round_trip(&ApprovalRespondResult { accepted: true })?;
    round_trip(&ConnectorStatusParams {
        provider: Some(ProviderKind::OpenAi),
    })?;
    round_trip(&ConnectorStatusResult {
        connectors: Vec::new(),
    })?;
    round_trip(&McpListParams {
        include_disabled: true,
    })?;
    round_trip(&McpListResult {
        servers: Vec::new(),
    })?;
    round_trip(&McpToggleParams {
        name: "github".to_owned(),
        enabled: true,
    })?;
    round_trip(&McpToggleResult {
        server: McpServerConfig {
            name: "github".to_owned(),
            enabled: true,
            transport: McpTransport::StreamableHttp {
                url: "https://mcp.github.example/v1".to_owned(),
                headers: BTreeMap::new(),
            },
        },
    })?;
    round_trip(&SwarmRunParams {
        thread_id: thread_id.clone(),
        objective: "Audit crate".to_owned(),
        max_agents: Some(3),
    })?;
    round_trip(&SwarmRunResult {
        thread_id,
        turn_id,
        sub_agents: vec![SubAgentId::new_v4()],
    })?;

    Ok(())
}
