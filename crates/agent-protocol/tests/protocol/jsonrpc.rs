use agent_protocol::methods::names;
use agent_protocol::{
    JSONRPC_VERSION, JsonRpcError, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse,
    ProtocolError, RequestId, RpcMessage, error_codes,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;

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
fn jsonrpc_messages_round_trip() -> TestResult {
    let req_id = RequestId::new("req-1");
    let request = JsonRpcRequest::new(
        req_id.clone(),
        names::THREAD_CREATE,
        Some(json!({ "title": "Bootstrap" })),
    );
    request.validate()?;
    round_trip(&RpcMessage::Request(request))?;

    let ok_resp = JsonRpcResponse::ok(req_id.clone(), json!({ "ok": true }));
    assert!(!ok_resp.is_error());
    round_trip(&RpcMessage::Response(ok_resp))?;

    let err_resp = JsonRpcResponse::err(
        Some(req_id),
        JsonRpcError::with_data(
            error_codes::INVALID_PARAMS,
            "bad params",
            json!({ "field": "title" }),
        ),
    );
    assert!(err_resp.is_error());
    round_trip(&RpcMessage::Response(err_resp))?;

    let notif = JsonRpcNotification::new(names::HARNESS_EVENT, Some(json!({ "type": "ping" })));
    round_trip(&RpcMessage::Notification(notif))?;

    Ok(())
}

#[test]
fn jsonrpc_rejects_malformed_messages() {
    let bad_cases = [
        "42",
        r#"{"id":"1","method":"thread/list"}"#,
        r#"{"jsonrpc":"1.0","id":"1","method":"thread/list"}"#,
        r#"{"jsonrpc":"2.0"}"#,
        r#"{"jsonrpc":"2.0","id":"1","result":{},"error":{"code":-1,"message":"both"}}"#,
        r#"{"jsonrpc":"2.0","id":"1","method":"x","result":{}}"#,
    ];

    for raw in bad_cases {
        let parsed: Result<RpcMessage, _> = serde_json::from_str(raw);
        assert!(parsed.is_err(), "expected failure for payload: {raw}");
    }

    let bad_version = JsonRpcRequest {
        jsonrpc: "1.0".to_owned(),
        id: RequestId::new("1"),
        method: "test".to_owned(),
        params: None,
    };
    assert!(matches!(
        bad_version.validate(),
        Err(ProtocolError::InvalidJsonRpcVersion { .. })
    ));
    assert_eq!(JSONRPC_VERSION, "2.0");
}
