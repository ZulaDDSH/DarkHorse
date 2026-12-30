use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::error::ProtocolError;
use crate::ids::RequestId;

pub const JSONRPC_VERSION: &str = "2.0";

pub mod error_codes {
    pub const PARSE_ERROR: i32 = -32700;
    pub const INVALID_REQUEST: i32 = -32600;
    pub const METHOD_NOT_FOUND: i32 = -32601;
    pub const INVALID_PARAMS: i32 = -32602;
    pub const INTERNAL_ERROR: i32 = -32603;
    pub const DIRTY_WORKSPACE_CONFLICT: i32 = -32010;
    pub const STT_NOT_CONFIGURED: i32 = -32020;
    pub const PROVIDER_QUOTA_EXCEEDED: i32 = -32042;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(code: i32, message: impl Into<String>, data: Value) -> Self {
        Self {
            code,
            message: message.into(),
            data: Some(data),
        }
    }

    pub fn parse_error(message: impl Into<String>) -> Self {
        Self::new(error_codes::PARSE_ERROR, message)
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(error_codes::INVALID_REQUEST, message)
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new(
            error_codes::METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(error_codes::INVALID_PARAMS, message)
    }

    pub fn internal_error(message: impl Into<String>) -> Self {
        Self::new(error_codes::INTERNAL_ERROR, message)
    }

    pub fn dirty_workspace_conflict(
        message: impl Into<String>,
        conflicting_files: &[String],
    ) -> Self {
        Self::with_data(
            error_codes::DIRTY_WORKSPACE_CONFLICT,
            message,
            serde_json::json!({
                "code": "dirty_workspace_conflict",
                "conflicting_files": conflicting_files,
            }),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: RequestId,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcRequest {
    pub fn new(id: RequestId, method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id,
            method: method.into(),
            params,
        }
    }

    pub fn typed<P: Serialize>(
        id: RequestId,
        method: impl Into<String>,
        params: &P,
    ) -> Result<Self, ProtocolError> {
        let value = serde_json::to_value(params)?;
        Ok(Self::new(id, method, Some(value)))
    }

    pub fn validate(&self) -> Result<(), ProtocolError> {
        if self.jsonrpc != JSONRPC_VERSION {
            return Err(ProtocolError::InvalidJsonRpcVersion {
                found: self.jsonrpc.clone(),
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Option<RequestId>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_value"
    )]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

fn deserialize_present_value<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

impl JsonRpcResponse {
    pub fn ok(id: RequestId, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: Some(id),
            result: Some(result),
            error: None,
        }
    }

    pub fn ok_typed<T: Serialize>(id: RequestId, result: &T) -> Result<Self, ProtocolError> {
        let value = serde_json::to_value(result)?;
        Ok(Self::ok(id, value))
    }

    pub fn err(id: Option<RequestId>, error: JsonRpcError) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }

    pub fn is_error(&self) -> bool {
        self.error.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcNotification {
    pub fn new(method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            method: method.into(),
            params,
        }
    }

    pub fn typed<P: Serialize>(
        method: impl Into<String>,
        params: &P,
    ) -> Result<Self, ProtocolError> {
        let value = serde_json::to_value(params)?;
        Ok(Self::new(method, Some(value)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RpcMessage {
    Request(JsonRpcRequest),
    Response(JsonRpcResponse),
    Notification(JsonRpcNotification),
}

impl Serialize for RpcMessage {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Request(req) => req.serialize(serializer),
            Self::Response(resp) => resp.serialize(serializer),
            Self::Notification(notif) => notif.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for RpcMessage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let Some(obj) = value.as_object() else {
            return Err(D::Error::custom("json-rpc message must be a JSON object"));
        };

        match obj.get("jsonrpc").and_then(Value::as_str) {
            Some(JSONRPC_VERSION) => {}
            Some(other) => {
                return Err(D::Error::custom(format!(
                    "invalid jsonrpc version `{other}`, expected `2.0`"
                )));
            }
            None => {
                return Err(D::Error::custom("missing `jsonrpc` version field"));
            }
        }

        let has_method = obj.contains_key("method");
        let has_id = obj.get("id").is_some_and(|v| !v.is_null());
        let has_result = obj.contains_key("result");
        let has_error = obj.contains_key("error");

        if has_method {
            if has_result || has_error {
                return Err(D::Error::custom(
                    "json-rpc message cannot contain both `method` and `result`/`error`",
                ));
            }
            if has_id {
                let req: JsonRpcRequest =
                    serde_json::from_value(value).map_err(D::Error::custom)?;
                Ok(Self::Request(req))
            } else {
                let notif: JsonRpcNotification =
                    serde_json::from_value(value).map_err(D::Error::custom)?;
                Ok(Self::Notification(notif))
            }
        } else if has_result || has_error {
            if has_result && has_error {
                return Err(D::Error::custom(
                    "json-rpc response cannot contain both `result` and `error`",
                ));
            }
            let resp: JsonRpcResponse = serde_json::from_value(value).map_err(D::Error::custom)?;
            Ok(Self::Response(resp))
        } else {
            Err(D::Error::custom(
                "json-rpc object must be a request, notification, or response",
            ))
        }
    }
}
