use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, info};

use crate::bridge::DesktopApp;
use crate::state::HarnessConnectionState;

pub(crate) const UPSTREAM_QUEUE_CAPACITY: usize = 128;
pub(crate) const INITIAL_RECONNECT_DELAY: Duration = Duration::from_secs(1);
pub(crate) const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(5);

fn redacted_harness_target(raw_url: &str) -> String {
    let Some(separator) = raw_url.find("://") else {
        return "ws://[redacted]".to_owned();
    };
    let scheme = &raw_url[..separator];
    let rest = &raw_url[separator + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    if host_port.is_empty() {
        return "ws://[redacted]".to_owned();
    }
    format!("{scheme}://{host_port}")
}

impl DesktopApp {
    pub fn spawn_upstream_bridge(&self, mut shutdown_rx: watch::Receiver<bool>) {
        if self.config.is_embedded() {
            let _ = self.boot_embedded_harness(self.config.workspace.as_deref());
            tokio::spawn(async move {
                let _ = shutdown_rx.changed().await;
                info!("embedded harness bridge stopped (shutdown)");
            });
            return;
        }
        let app = self.clone();
        tokio::spawn(async move {
            let mut delay = INITIAL_RECONNECT_DELAY;
            loop {
                if *shutdown_rx.borrow() {
                    break;
                }

                {
                    let mut store = app.store.write().await;
                    store.set_harness_status(
                        HarnessConnectionState::Connecting,
                        Some(format!(
                            "Connecting to {}",
                            redacted_harness_target(&app.config.harness_url)
                        )),
                    );
                }
                app.broadcast_status().await;

                match tokio_tungstenite::connect_async(&app.config.harness_url).await {
                    Ok((ws_stream, _)) => {
                        info!(target = %redacted_harness_target(&app.config.harness_url), "connected to agent-harness");
                        delay = INITIAL_RECONNECT_DELAY;
                        app.run_connected_session(ws_stream, &mut shutdown_rx).await;
                    }
                    Err(err) => {
                        let msg = format!(
                            "unable to reach agent-harness at {}: {err}",
                            redacted_harness_target(&app.config.harness_url)
                        );
                        debug!(target = %redacted_harness_target(&app.config.harness_url), error = %err, "harness connect failed");
                        {
                            let mut store = app.store.write().await;
                            store.set_harness_status(
                                HarnessConnectionState::Disconnected,
                                Some(msg),
                            );
                        }
                        app.broadcast_status().await;
                    }
                }

                if *shutdown_rx.borrow() {
                    break;
                }

                tokio::select! {
                    () = tokio::time::sleep(delay) => {
                        delay = (delay * 2).min(MAX_RECONNECT_DELAY);
                    }
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                }
            }
            info!("upstream harness bridge stopped");
        });
    }

    pub(crate) async fn run_connected_session<S>(
        &self,
        ws_stream: tokio_tungstenite::WebSocketStream<S>,
        shutdown_rx: &mut watch::Receiver<bool>,
    ) where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let (mut ws_write, mut ws_read) = ws_stream.split();
        let (tx, mut rx) = mpsc::channel::<agent_protocol::JsonRpcRequest>(UPSTREAM_QUEUE_CAPACITY);

        {
            let mut guard = self.upstream_tx.write().await;
            *guard = Some(tx);
        }
        {
            let mut store = self.store.write().await;
            store.set_harness_status(HarnessConnectionState::Connected, None);
        }
        self.broadcast_status().await;

        let hydration = self.clone();
        tokio::spawn(async move {
            if let Err(err) = hydration.refresh_from_harness().await {
                tracing::warn!(error = %err, "initial harness refresh failed");
            }
        });

        let mut disconnect_reason = "agent-harness closed the connection".to_owned();

        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    let Some(req) = outbound else {
                        break;
                    };
                    match serde_json::to_string(&req) {
                        Ok(payload) => {
                            if let Err(err) = ws_write.send(WsMessage::Text(payload.into())).await {
                                disconnect_reason = format!("failed sending to agent-harness: {err}");
                                break;
                            }
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "failed to serialize outbound JSON-RPC request");
                        }
                    }
                }
                inbound = ws_read.next() => {
                    match inbound {
                        Some(Ok(WsMessage::Text(text))) => {
                            self.handle_upstream_text(&text).await;
                        }
                        Some(Ok(WsMessage::Ping(payload))) => {
                            let _ = ws_write.send(WsMessage::Pong(payload)).await;
                        }
                        Some(Ok(WsMessage::Close(_))) | None => {
                            break;
                        }
                        Some(Ok(_)) => {}
                        Some(Err(err)) => {
                            disconnect_reason = format!("agent-harness read error: {err}");
                            break;
                        }
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        let _ = ws_write.close().await;
                        "desktop client shutting down".clone_into(&mut disconnect_reason);
                        break;
                    }
                }
            }
        }

        {
            let mut guard = self.upstream_tx.write().await;
            *guard = None;
        }
        {
            let mut pending = self.pending.write().await;
            pending.clear();
        }
        {
            let mut store = self.store.write().await;
            store.set_harness_status(
                HarnessConnectionState::Disconnected,
                Some(disconnect_reason),
            );
        }
        self.broadcast_status().await;
    }
}
