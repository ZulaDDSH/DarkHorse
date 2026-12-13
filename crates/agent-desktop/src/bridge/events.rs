use agent_protocol::methods::names;
use agent_protocol::{HarnessEvent, JsonRpcNotification, RpcMessage};
use serde_json::json;
use tracing::warn;

use crate::bridge::DesktopApp;
use crate::state::{HarnessConnectionState, HealthResponse, StudioSnapshot};

impl DesktopApp {
    pub async fn health(&self) -> HealthResponse {
        let store = self.store.read().await;
        HealthResponse {
            status: "ok".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            harness_url: store.harness_url.clone(),
            harness_connected: store.harness_status == HarnessConnectionState::Connected,
            harness_status: store.harness_status,
            last_error: store.last_error.clone(),
            workspace: store.workspace.clone(),
            uptime_secs: self.metrics.uptime_secs(),
        }
    }

    pub async fn snapshot(&self) -> StudioSnapshot {
        self.store.read().await.snapshot()
    }

    pub fn broadcast_notification(&self, method: &str, params: serde_json::Value) {
        let notif = JsonRpcNotification::new(method, Some(params));
        if let Ok(serialized) = serde_json::to_string(&notif) {
            let _ = self.broadcast_tx.send(serialized);
        }
    }

    pub async fn broadcast_status(&self) {
        let (status, last_error, harness_url) = {
            let store = self.store.read().await;
            (
                store.harness_status,
                store.last_error.clone(),
                store.harness_url.clone(),
            )
        };
        self.broadcast_notification(
            "desktop/status",
            json!({
                "harness_url": harness_url,
                "harness_connected": status == HarnessConnectionState::Connected,
                "harness_status": status,
                "last_error": last_error,
            }),
        );
    }

    pub(crate) async fn apply_harness_event_direct(&self, event: HarnessEvent) {
        {
            let mut store = self.store.write().await;
            store.apply_harness_event(&event);
        }
        let notif =
            JsonRpcNotification::new(names::HARNESS_EVENT, serde_json::to_value(&event).ok());
        if let Ok(serialized) = serde_json::to_string(&notif) {
            let _ = self.broadcast_tx.send(serialized);
        }
        self.broadcast_notification("desktop/snapshot", json!(null));
    }

    pub(crate) async fn handle_upstream_text(&self, text: &str) {
        let message: RpcMessage = match serde_json::from_str(text) {
            Ok(msg) => msg,
            Err(err) => {
                warn!(error = %err, "ignoring malformed JSON-RPC frame from agent-harness");
                return;
            }
        };

        match message {
            RpcMessage::Response(resp) => {
                let _ = self.handle_rpc_message(resp).await;
            }
            RpcMessage::Notification(notif) => {
                if notif.method == names::HARNESS_EVENT
                    && let Some(params) = notif.params.as_ref()
                    && let Ok(event) = serde_json::from_value::<HarnessEvent>(params.clone())
                {
                    let mut store = self.store.write().await;
                    store.apply_harness_event(&event);
                }
                let _ = self.broadcast_tx.send(text.to_owned());
            }
            RpcMessage::Request(_) => {
                let _ = self.broadcast_tx.send(text.to_owned());
            }
            _ => {}
        }
    }
}
