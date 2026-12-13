use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use agent_protocol::{
    JsonRpcError, JsonRpcNotification, JsonRpcResponse, RpcMessage, StdioCodec, methods::names,
};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Extension, State};
use axum::http::{HeaderMap, StatusCode};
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
use crate::server::routing::{DispatchOrigin, dispatch_request_as};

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
                            let resp =
                                dispatch_request_as(&runtime, req, DispatchOrigin::Trusted);
                            agent_core::codec::write_message_async(&self.codec, &mut writer, &RpcMessage::Response(resp)).await?;
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => break,
                        Err(err) => {
                            warn!(error = %err, "stdio parse error");
                            let resp = JsonRpcResponse::err(None, JsonRpcError::parse_error("parse error"));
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
        let resolved: Vec<SocketAddr> = match addr.parse::<SocketAddr>() {
            Ok(sock) => vec![sock],
            Err(_) => tokio::net::lookup_host(addr)
                .await
                .map_err(|_| {
                    HarnessError::InvalidState(
                        "invalid bind address; expected host:port".to_owned(),
                    )
                })?
                .collect(),
        };
        if resolved.is_empty() || resolved.iter().any(|sock| !sock.ip().is_loopback()) {
            return Err(HarnessError::PolicyDenied {
                action: "server/bind".to_owned(),
                reason: "refusing to bind WS server to a non-loopback address".to_owned(),
            });
        }
        let requested = resolved[0];
        let listener = TcpListener::bind(requested).await?;
        let bound_addr = listener.local_addr()?;
        if let Err(err) = runtime.recover_incomplete_turns() {
            warn!(error = %err, "startup session recovery failed");
        }
        let app = Self::router(runtime).into_make_service_with_connect_info::<SocketAddr>();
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

fn is_loopback_peer(peer: &SocketAddr) -> bool {
    peer.ip().is_loopback()
}

fn is_allowed_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(
        scheme,
        "http" | "https" | "tauri" | "app" | "asset" | "ws" | "wss"
    ) {
        return false;
    }
    let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some(rest) = authority.strip_prefix('[') {
        match rest.split_once(']') {
            Some((host, _)) => host,
            None => return false,
        }
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    if host.eq_ignore_ascii_case("localhost") || host.to_ascii_lowercase().ends_with(".localhost") {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

async fn ws_upgrade_handler(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    State(runtime): State<Arc<HarnessRuntime>>,
) -> impl IntoResponse {
    let loopback_peer = peer
        .as_ref()
        .is_none_or(|Extension(info)| is_loopback_peer(&info.0));
    if !loopback_peer {
        return StatusCode::FORBIDDEN.into_response();
    }
    let origin_header = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    if let Some(origin) = origin_header
        && !is_allowed_origin(origin)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let trusted_local = loopback_peer
        && match origin_header {
            None => true,
            Some(origin) => origin.starts_with("tauri://") || origin.starts_with("app://"),
        };
    let dispatch_origin = if trusted_local {
        DispatchOrigin::Trusted
    } else {
        DispatchOrigin::Remote
    };
    ws.on_upgrade(move |socket| handle_ws_connection(socket, runtime, dispatch_origin))
        .into_response()
}

async fn handle_ws_connection(
    socket: WebSocket,
    runtime: Arc<HarnessRuntime>,
    origin: DispatchOrigin,
) {
    let (mut sink, mut stream) = socket.split();
    let mut events = runtime.subscribe();

    loop {
        tokio::select! {
            ws_msg = stream.next() => {
                match ws_msg {
                    Some(Ok(Message::Text(text))) => {
                        let resp = match serde_json::from_str::<RpcMessage>(text.as_str()) {
                            Ok(RpcMessage::Request(req)) => {
                                dispatch_request_as(&runtime, req, origin)
                            }
                            Ok(_) => continue,
                            Err(err) => {
                                warn!(error = %err, "websocket parse error");
                                JsonRpcResponse::err(None, JsonRpcError::parse_error("parse error"))
                            }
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
