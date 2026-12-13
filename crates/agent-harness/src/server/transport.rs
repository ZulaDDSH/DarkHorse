use std::net::SocketAddr;
use std::sync::Arc;

use agent_protocol::{
    JsonRpcError, JsonRpcNotification, JsonRpcResponse, RpcMessage, StdioCodec, methods::names,
};
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::json;
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;
use crate::server::routing::dispatch_request;

#[derive(Debug, Default, Clone, Copy)]
pub struct StdioServer {
    codec: StdioCodec,
}

impl StdioServer {
    pub fn new(codec: StdioCodec) -> Self {
        Self { codec }
    }

    pub async fn run<R, W>(
        &self,
        runtime: Arc<HarnessRuntime>,
        mut reader: R,
        mut writer: W,
    ) -> Result<(), HarnessError>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut events = runtime.subscribe();
        if let Err(err) = runtime.recover_incomplete_turns() {
            warn!(error = %err, "startup session recovery failed");
        }

        loop {
            tokio::select! {
                incoming = agent_core::codec::read_message_async::<_, RpcMessage>(&self.codec, &mut reader) => {
                    match incoming {
                        Ok(Some(RpcMessage::Request(req))) => {
                            let resp = dispatch_request(&runtime, req);
                            agent_core::codec::write_message_async(&self.codec, &mut writer, &RpcMessage::Response(resp)).await?;
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => break,
                        Err(err) => {
                            let resp = JsonRpcResponse::err(None, JsonRpcError::parse_error(err.to_string()));
                            agent_core::codec::write_message_async(&self.codec, &mut writer, &RpcMessage::Response(resp)).await?;
                        }
                    }
                }
                event = events.recv() => {
                    match event {
                        Ok(ev) => {
                            if let Ok(notif) = JsonRpcNotification::typed(names::HARNESS_EVENT, &ev) {
                                agent_core::codec::write_message_async(&self.codec, &mut writer, &RpcMessage::Notification(notif)).await?;
                            }
                        }
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => break,
                    }
                }
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WsServer;

impl WsServer {
    pub fn router(runtime: Arc<HarnessRuntime>) -> Router {
        Router::new()
            .route("/health", get(health_handler))
            .route("/ws", get(ws_upgrade_handler))
            .with_state(runtime)
    }

    pub async fn bind(
        addr: &str,
        runtime: Arc<HarnessRuntime>,
    ) -> Result<(SocketAddr, JoinHandle<Result<(), HarnessError>>), HarnessError> {
        let listener = TcpListener::bind(addr).await?;
        let bound_addr = listener.local_addr()?;
        if let Err(err) = runtime.recover_incomplete_turns() {
            warn!(error = %err, "startup session recovery failed");
        }
        let app = Self::router(runtime);
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await?;
            Ok(())
        });
        Ok((bound_addr, handle))
    }
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({ "status": "ok" }))
}

async fn ws_upgrade_handler(
    ws: WebSocketUpgrade,
    State(runtime): State<Arc<HarnessRuntime>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_connection(socket, runtime))
}

async fn handle_ws_connection(socket: WebSocket, runtime: Arc<HarnessRuntime>) {
    let (mut sink, mut stream) = socket.split();
    let mut events = runtime.subscribe();

    loop {
        tokio::select! {
            ws_msg = stream.next() => {
                match ws_msg {
                    Some(Ok(Message::Text(text))) => {
                        let resp = match serde_json::from_str::<RpcMessage>(text.as_str()) {
                            Ok(RpcMessage::Request(req)) => dispatch_request(&runtime, req),
                            Ok(_) => continue,
                            Err(err) => JsonRpcResponse::err(None, JsonRpcError::parse_error(err.to_string())),
                        };
                        if let Ok(serialized) = serde_json::to_string(&RpcMessage::Response(resp))
                            && sink.send(Message::Text(serialized.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
            ev = events.recv() => {
                match ev {
                    Ok(event) => {
                        if let Ok(notif) = JsonRpcNotification::typed(names::HARNESS_EVENT, &event)
                            && let Ok(serialized) = serde_json::to_string(&RpcMessage::Notification(notif))
                            && sink.send(Message::Text(serialized.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        }
    }
}
