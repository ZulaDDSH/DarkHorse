use std::net::SocketAddr;

use agent_protocol::{
    JsonRpcError, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, RpcMessage,
};
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};
use tracing::{debug, info, warn};

use crate::bridge::{DesktopApp, HARNESS_DISCONNECTED_CODE, UPSTREAM_TIMEOUT_CODE};
use crate::error::DesktopError;
use crate::state::{DesktopConfig, HealthResponse, MAX_CLIENT_WS_BYTES, StudioSnapshot};

pub const STUDIO_HTML: &str = include_str!("../../ui/index.html");

pub fn build_router(app: DesktopApp) -> Router {
    Router::new()
        .route("/", get(index_handler))
        .route("/api/health", get(health_handler))
        .route("/api/snapshot", get(snapshot_handler))
        .route("/ws", get(ws_handler))
        .with_state(app)
}

pub async fn serve_with_shutdown(
    config: DesktopConfig,
    shutdown_rx: watch::Receiver<bool>,
) -> Result<SocketAddr, DesktopError> {
    let bind_addr = format!("{}:{}", config.host, config.port);
    let listener = TcpListener::bind(&bind_addr)
        .await
        .map_err(|source| DesktopError::Bind {
            address: bind_addr.clone(),
            source,
        })?;
    let local_addr = listener.local_addr()?;

    let app = DesktopApp::new(config);
    app.spawn_upstream_bridge(shutdown_rx.clone());

    let router = build_router(app);
    info!(address = %local_addr, "darkhorse-desktop listening");

    let mut shutdown_wait = shutdown_rx;
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = shutdown_wait.wait_for(|v| *v).await;
        })
        .await?;

    Ok(local_addr)
}

async fn index_handler() -> Html<&'static str> {
    Html(STUDIO_HTML)
}

async fn health_handler(State(app): State<DesktopApp>) -> Json<HealthResponse> {
    Json(app.health().await)
}

async fn snapshot_handler(State(app): State<DesktopApp>) -> Json<StudioSnapshot> {
    Json(app.snapshot().await)
}

async fn ws_handler(ws: WebSocketUpgrade, State(app): State<DesktopApp>) -> impl IntoResponse {
    ws.max_message_size(MAX_CLIENT_WS_BYTES)
        .on_upgrade(move |socket| handle_client_socket(socket, app))
}

async fn handle_client_socket(socket: WebSocket, app: DesktopApp) {
    let active_clients = app.metrics().client_connected();
    debug!(active_clients, "studio browser client connected");

    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut broadcast_rx = app.subscribe();

    let snapshot = app.snapshot().await;
    if let Ok(notif) = JsonRpcNotification::typed("desktop/snapshot", &snapshot)
        && let Ok(payload) = serde_json::to_string(&notif)
        && ws_tx.send(Message::Text(payload.into())).await.is_err()
    {
        app.metrics().client_disconnected();
        return;
    }

    loop {
        tokio::select! {
            broadcast_msg = broadcast_rx.recv() => {
                match broadcast_msg {
                    Ok(payload) => {
                        if ws_tx.send(Message::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        warn!(skipped, "studio client lagged behind broadcast stream; sending fresh snapshot");
                        let snap = app.snapshot().await;
                        if let Ok(notif) = JsonRpcNotification::typed("desktop/snapshot", &snap)
                            && let Ok(payload) = serde_json::to_string(&notif)
                            && ws_tx.send(Message::Text(payload.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        let response = process_client_text(&app, &text).await;
                        if let Some(resp) = response
                            && let Ok(payload) = serde_json::to_string(&resp)
                            && ws_tx.send(Message::Text(payload.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        if ws_tx.send(Message::Pong(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(err)) => {
                        debug!(error = %err, "studio browser WebSocket error");
                        break;
                    }
                }
            }
        }
    }

    let remaining = app.metrics().client_disconnected();
    debug!(remaining, "studio browser client disconnected");
}

async fn process_client_text(app: &DesktopApp, text: &str) -> Option<JsonRpcResponse> {
    if text.len() > MAX_CLIENT_WS_BYTES {
        return Some(JsonRpcResponse::err(
            None,
            JsonRpcError::invalid_request("message exceeds maximum allowed payload size"),
        ));
    }

    let message: RpcMessage = match serde_json::from_str(text) {
        Ok(msg) => msg,
        Err(err) => {
            return Some(JsonRpcResponse::err(
                None,
                JsonRpcError::parse_error(format!("invalid JSON-RPC 2.0 payload: {err}")),
            ));
        }
    };

    match message {
        RpcMessage::Request(request) => Some(handle_client_request(app, request).await),
        RpcMessage::Notification(_) | RpcMessage::Response(_) => None,
        _ => Some(JsonRpcResponse::err(
            None,
            JsonRpcError::invalid_request("unsupported JSON-RPC message variant"),
        )),
    }
}

async fn handle_client_request(app: &DesktopApp, request: JsonRpcRequest) -> JsonRpcResponse {
    if let Err(err) = request.validate() {
        return JsonRpcResponse::err(
            Some(request.id),
            JsonRpcError::invalid_request(err.to_string()),
        );
    }

    match request.method.as_str() {
        "desktop/snapshot" => {
            let snapshot = app.snapshot().await;
            JsonRpcResponse::ok_typed(request.id.clone(), &snapshot).unwrap_or_else(|err| {
                JsonRpcResponse::err(
                    Some(request.id),
                    JsonRpcError::internal_error(err.to_string()),
                )
            })
        }
        "desktop/health" => {
            let health = app.health().await;
            JsonRpcResponse::ok_typed(request.id.clone(), &health).unwrap_or_else(|err| {
                JsonRpcResponse::err(
                    Some(request.id),
                    JsonRpcError::internal_error(err.to_string()),
                )
            })
        }
        _ => {
            let req_id = request.id.clone();
            match app.forward_request(request).await {
                Ok(resp) => resp,
                Err(DesktopError::HarnessDisconnected { url, reason }) => JsonRpcResponse::err(
                    Some(req_id),
                    JsonRpcError::with_data(
                        HARNESS_DISCONNECTED_CODE,
                        format!("agent-harness is disconnected ({url}): {reason}"),
                        json!({
                            "harness_url": url,
                            "harness_connected": false,
                            "reason": reason,
                        }),
                    ),
                ),
                Err(DesktopError::UpstreamTimeout { method }) => JsonRpcResponse::err(
                    Some(req_id),
                    JsonRpcError::new(
                        UPSTREAM_TIMEOUT_CODE,
                        format!("timed out waiting for agent-harness response to `{method}`"),
                    ),
                ),
                Err(err) => JsonRpcResponse::err(
                    Some(req_id),
                    JsonRpcError::internal_error(err.to_string()),
                ),
            }
        }
    }
}
