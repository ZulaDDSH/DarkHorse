use std::collections::HashMap;
use std::time::Duration;

use agent_protocol::methods::names;
use agent_protocol::{
    ConnectorStatusResult, HierarchySnapshotResult, JsonRpcRequest, JsonRpcResponse, McpAddResult,
    McpListResult, McpRemoveResult, McpToggleResult, RequestId, ThreadCreateResult,
    ThreadForkResult, ThreadListResult, ThreadRewindResult, ThreadSetModelResult,
};
use chrono::Utc;
use serde_json::json;
use tokio::sync::oneshot;

pub(crate) type PendingMap = HashMap<String, oneshot::Sender<JsonRpcResponse>>;

use crate::bridge::DesktopApp;
use crate::error::DesktopError;

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

impl DesktopApp {
    pub async fn forward_request(
        &self,
        request: JsonRpcRequest,
    ) -> Result<JsonRpcResponse, DesktopError> {
        let sender = { self.upstream_tx.read().await.clone() };
        let Some(tx) = sender else {
            let reason = {
                self.store
                    .read()
                    .await
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "no active upstream connection".to_owned())
            };
            return Err(DesktopError::HarnessDisconnected {
                url: self.config.harness_url.clone(),
                reason,
            });
        };

        let method = request.method.clone();
        let req_key = request.id.as_str().to_owned();
        let (resp_tx, mut resp_rx) = oneshot::channel();

        {
            let mut pending = self.pending.write().await;
            if pending.contains_key(&req_key) {
                return Err(DesktopError::Rpc {
                    method: method.clone(),
                    message: "duplicate in-flight request id".to_owned(),
                });
            }
            pending.insert(req_key.clone(), resp_tx);
        }

        match tokio::time::timeout(REQUEST_TIMEOUT, tx.send(request)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                let mut pending = self.pending.write().await;
                pending.remove(&req_key);
                return Err(DesktopError::HarnessDisconnected {
                    url: self.config.harness_url.clone(),
                    reason: "upstream send channel closed".to_owned(),
                });
            }
            Err(_) => {
                let mut pending = self.pending.write().await;
                pending.remove(&req_key);
                return Err(DesktopError::UpstreamTimeout { method });
            }
        }

        match tokio::time::timeout(REQUEST_TIMEOUT, &mut resp_rx).await {
            Ok(Ok(response)) => {
                self.apply_rpc_response(&method, &response).await;
                Ok(response)
            }
            Ok(Err(_)) => Err(DesktopError::HarnessDisconnected {
                url: self.config.harness_url.clone(),
                reason: "upstream connection closed before response arrived".to_owned(),
            }),
            Err(_) => {
                let mut pending = self.pending.write().await;
                pending.remove(&req_key);
                Err(DesktopError::UpstreamTimeout { method })
            }
        }
    }

    pub async fn forward_typed<P, R>(&self, method: &str, params: &P) -> Result<R, DesktopError>
    where
        P: serde::Serialize + Sync,
        R: serde::de::DeserializeOwned,
    {
        let request =
            JsonRpcRequest::typed(RequestId::new(self.next_request_id()), method, params)?;
        let response = self.forward_request(request).await?;
        if let Some(error) = response.error {
            return Err(DesktopError::Rpc {
                method: method.to_owned(),
                message: error.message,
            });
        }
        let value = response.result.ok_or_else(|| DesktopError::Rpc {
            method: method.to_owned(),
            message: "agent-harness returned an empty result payload".to_owned(),
        })?;
        serde_json::from_value(value).map_err(DesktopError::from)
    }

    pub(crate) async fn handle_rpc_message(
        &self,
        resp: JsonRpcResponse,
    ) -> Result<(), DesktopError> {
        if let Some(ref id) = resp.id {
            let waiter = { self.pending.write().await.remove(id.as_str()) };
            if let Some(tx) = waiter {
                let _ = tx.send(resp);
            }
        }
        Ok(())
    }

    pub(crate) async fn apply_rpc_response(&self, method: &str, response: &JsonRpcResponse) {
        let Some(result) = response.result.as_ref() else {
            return;
        };

        {
            let mut store = self.store.write().await;
            match method {
                names::THREAD_LIST => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadListResult>(result.clone()) {
                        store.merge_thread_summaries(parsed.threads);
                    }
                }
                names::THREAD_CREATE => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadCreateResult>(result.clone())
                    {
                        store.merge_thread_summaries(vec![parsed.thread]);
                    }
                }
                names::THREAD_FORK => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadForkResult>(result.clone()) {
                        store.upsert_thread_info(&parsed.thread);
                    }
                }
                names::THREAD_SET_MODEL => {
                    if let Ok(parsed) =
                        serde_json::from_value::<ThreadSetModelResult>(result.clone())
                    {
                        store.apply_thread_model_state(
                            &parsed.thread_id,
                            parsed.active_model,
                            parsed.pending_model,
                            Utc::now(),
                        );
                    }
                }
                names::THREAD_REWIND => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadRewindResult>(result.clone())
                    {
                        store.apply_thread_rewound(
                            &parsed.thread_id,
                            parsed.frame_id,
                            parsed.restored_files,
                            parsed.truncated_frames,
                            Utc::now(),
                        );
                    }
                }
                names::CONNECTOR_STATUS => {
                    if let Ok(parsed) =
                        serde_json::from_value::<ConnectorStatusResult>(result.clone())
                    {
                        store.set_connectors(parsed.connectors);
                    }
                }
                names::MCP_LIST => {
                    if let Ok(parsed) = serde_json::from_value::<McpListResult>(result.clone()) {
                        store.set_mcp_servers(parsed.servers);
                    }
                }
                names::MCP_ADD => {
                    if let Ok(parsed) = serde_json::from_value::<McpAddResult>(result.clone()) {
                        store.set_mcp_servers(parsed.servers);
                    }
                }
                names::MCP_REMOVE => {
                    if let Ok(parsed) = serde_json::from_value::<McpRemoveResult>(result.clone()) {
                        store.set_mcp_servers(parsed.servers);
                    }
                }
                names::MCP_TOGGLE => {
                    if let Ok(parsed) = serde_json::from_value::<McpToggleResult>(result.clone()) {
                        store.upsert_mcp_server(parsed.server);
                    }
                }
                names::HIERARCHY_SNAPSHOT => {
                    if let Ok(parsed) =
                        serde_json::from_value::<HierarchySnapshotResult>(result.clone())
                    {
                        store.set_hierarchy(parsed);
                    }
                }
                _ => {}
            }
        }

        self.broadcast_notification("desktop/snapshot", json!(null));
    }

    pub(crate) async fn request_typed<P: serde::Serialize>(
        &self,
        method: &'static str,
        params: &P,
    ) -> Result<(), DesktopError> {
        let request = JsonRpcRequest::typed(
            RequestId::new(self.metrics.next_internal_id()),
            method,
            params,
        )?;
        let response = self.forward_request(request).await?;
        if let Some(error) = response.error {
            return Err(DesktopError::Rpc {
                method: method.to_owned(),
                message: error.message,
            });
        }
        Ok(())
    }

    pub async fn refresh_from_harness(&self) -> Result<(), DesktopError> {
        use agent_protocol::{
            ConnectorStatusParams, HierarchySnapshotParams, McpListParams, ThreadListParams,
        };

        let threads = self
            .request_typed(names::THREAD_LIST, &ThreadListParams::default())
            .await;
        let connectors = self
            .request_typed(names::CONNECTOR_STATUS, &ConnectorStatusParams::default())
            .await;
        let servers = self
            .request_typed(
                names::MCP_LIST,
                &McpListParams {
                    include_disabled: true,
                },
            )
            .await;
        let hierarchy = self
            .request_typed(
                names::HIERARCHY_SNAPSHOT,
                &HierarchySnapshotParams::default(),
            )
            .await;

        threads.and(connectors).and(servers).and(hierarchy)?;
        self.broadcast_status().await;
        Ok(())
    }
}
