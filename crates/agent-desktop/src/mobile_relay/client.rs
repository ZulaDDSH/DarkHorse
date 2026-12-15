use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use agent_protocol::{JsonRpcRequest, RequestId};
use chrono::Utc;
use futures_util::{SinkExt as _, StreamExt as _};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::Emitter as _;
use tokio::sync::{RwLock, mpsc, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use tracing::{info, warn};
use url::Url;

use crate::bridge::DesktopApp;
use crate::sparky_memory::load_ask_history_at;
use crate::sparky_persona::default_sparky_persona_dir;

use super::crypto::{decode_key, open_json, seal_json};
use super::store::{
    MobileRelayConfig, MobileRelayStore, PairedDeviceView, PairingTicket, PendingPairToken,
    build_pairing_url, create_pending_pair_token,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileRelayStatus {
    pub enabled: bool,
    pub connected: bool,
    pub relay_url: String,
    pub connected_clients: usize,
    pub last_error: Option<String>,
    pub paired_devices: Vec<PairedDeviceView>,
}

#[derive(Debug)]
enum HostCommand {
    Reconnect,
    SyncAuth,
    RevokeHash(String),
    RotateHost(String),
    BroadcastSnapshot,
    SendSparkyReply { text: String },
}

#[derive(Debug)]
struct RelayInner {
    store: MobileRelayStore,
    config: MobileRelayConfig,
    connected: bool,
    connected_clients: usize,
    last_error: Option<String>,
    pending_pairs: Vec<PendingPairToken>,
    send_seq: u64,
    client_recv_seq: HashMap<String, u64>,
}

#[derive(Debug, Clone)]
pub struct MobileRelayManager {
    inner: Arc<RwLock<RelayInner>>,
    cmd_tx: mpsc::UnboundedSender<HostCommand>,
    cmd_rx: Arc<tokio::sync::Mutex<Option<mpsc::UnboundedReceiver<HostCommand>>>>,
}

impl Default for MobileRelayManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MobileRelayManager {
    pub fn new() -> Self {
        let store = MobileRelayStore::default_store();
        let mut config = store.load();
        if store.save(&config).is_err() {
            config = MobileRelayConfig::default();
        }
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        Self {
            inner: Arc::new(RwLock::new(RelayInner {
                store,
                config,
                connected: false,
                connected_clients: 0,
                last_error: None,
                pending_pairs: Vec::new(),
                send_seq: 1,
                client_recv_seq: HashMap::new(),
            })),
            cmd_tx,
            cmd_rx: Arc::new(tokio::sync::Mutex::new(Some(cmd_rx))),
        }
    }

    pub async fn status(&self) -> MobileRelayStatus {
        let guard = self.inner.read().await;
        MobileRelayStatus {
            enabled: guard.config.enabled,
            connected: guard.connected,
            relay_url: guard.config.relay_url.clone(),
            connected_clients: guard.connected_clients,
            last_error: guard.last_error.clone(),
            paired_devices: guard.config.device_views(),
        }
    }

    pub async fn configure(
        &self,
        relay_url: String,
        enabled: bool,
    ) -> Result<MobileRelayStatus, String> {
        let clean_url = normalize_relay_url(&relay_url)?;
        {
            let mut guard = self.inner.write().await;
            guard.config.relay_url = clean_url;
            guard.config.enabled = enabled;
            guard.last_error = None;
            guard.store.save(&guard.config)?;
        }
        let _ = self.cmd_tx.send(HostCommand::Reconnect);
        Ok(self.status().await)
    }

    pub async fn create_pairing(&self) -> Result<PairingTicket, String> {
        let mut guard = self.inner.write().await;
        let relay_url = normalize_relay_url(&guard.config.relay_url)?;
        if relay_url.is_empty() {
            return Err("Set your remote relay URL first.".to_owned());
        }
        if !guard.config.enabled {
            guard.config.enabled = true;
            guard.store.save(&guard.config)?;
            let _ = self.cmd_tx.send(HostCommand::Reconnect);
        }
        let now = Utc::now();
        guard.pending_pairs.clear();
        let pending = create_pending_pair_token();
        let pairing_url = build_pairing_url(
            &relay_url,
            &guard.config.relay_id,
            &pending.token,
            &guard.config.e2ee_key,
        );
        let expires_at = pending.expires_at;
        let expires_in_seconds = (expires_at - now).num_seconds().max(1);
        guard.pending_pairs.push(pending);
        drop(guard);

        let _ = self.cmd_tx.send(HostCommand::SyncAuth);
        Ok(PairingTicket {
            pairing_url,
            relay_url,
            expires_at,
            expires_in_seconds,
        })
    }

    pub async fn revoke_device(&self, device_id: &str) -> Result<MobileRelayStatus, String> {
        let revoked_hash = {
            let mut guard = self.inner.write().await;
            let hash = guard.config.revoke_device(device_id);
            guard.store.save(&guard.config)?;
            hash
        };
        if let Some(hash) = revoked_hash {
            let _ = self.cmd_tx.send(HostCommand::RevokeHash(hash));
            let _ = self.cmd_tx.send(HostCommand::SyncAuth);
        }
        Ok(self.status().await)
    }

    pub async fn rotate_keys(&self) -> Result<MobileRelayStatus, String> {
        let new_host_hash = {
            let mut guard = self.inner.write().await;
            guard.config.rotate_keys();
            guard.pending_pairs.clear();
            guard.client_recv_seq.clear();
            guard.store.save(&guard.config)?;
            guard.config.host_auth_hash()
        };
        let _ = self.cmd_tx.send(HostCommand::RotateHost(new_host_hash));
        let _ = self.cmd_tx.send(HostCommand::Reconnect);
        Ok(self.status().await)
    }

    pub fn send_sparky_reply(&self, text: String) {
        let _ = self.cmd_tx.send(HostCommand::SendSparkyReply { text });
    }

    pub fn notify_snapshot_changed(&self) {
        let _ = self.cmd_tx.send(HostCommand::BroadcastSnapshot);
    }

    #[allow(clippy::too_many_lines)]
    pub fn spawn(
        &self,
        bridge: DesktopApp,
        app_handle: tauri::AppHandle,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        let manager = self.clone();
        tauri::async_runtime::spawn(async move {
            let Some(mut cmd_rx) = manager.cmd_rx.lock().await.take() else {
                return;
            };
            let mut harness_events = bridge.subscribe_harness_events();
            let mut backoff_secs = 2u64;

            loop {
                if *shutdown_rx.borrow() {
                    break;
                }
                let (enabled, relay_url, relay_id, host_hash, extra_headers) = {
                    let g = manager.inner.read().await;
                    (
                        g.config.enabled,
                        g.config.relay_url.clone(),
                        g.config.relay_id.clone(),
                        g.config.host_auth_hash(),
                        g.config.extra_headers.clone(),
                    )
                };

                if !enabled || relay_url.trim().is_empty() {
                    {
                        let mut g = manager.inner.write().await;
                        g.connected = false;
                        g.connected_clients = 0;
                    }
                    tokio::select! {
                        _ = shutdown_rx.changed() => {
                            if *shutdown_rx.borrow() { break; }
                        }
                        cmd = cmd_rx.recv() => {
                            if cmd.is_none() { break; }
                        }
                    }
                    backoff_secs = 2;
                    continue;
                }

                let ws_req = match build_host_ws_request(
                    &relay_url,
                    &relay_id,
                    &host_hash,
                    &extra_headers,
                ) {
                    Ok(req) => req,
                    Err(err) => {
                        let mut g = manager.inner.write().await;
                        g.connected = false;
                        g.last_error = Some(err);
                        drop(g);
                        tokio::select! {
                            _ = shutdown_rx.changed() => { if *shutdown_rx.borrow() { break; } }
                            _ = cmd_rx.recv() => {}
                            () = tokio::time::sleep(Duration::from_secs(10)) => {}
                        }
                        continue;
                    }
                };

                match connect_async(ws_req).await {
                    Ok((ws_stream, _)) => {
                        backoff_secs = 2;
                        info!("connected outbound to mobile relay");
                        {
                            let mut g = manager.inner.write().await;
                            g.connected = true;
                            g.last_error = None;
                        }
                        let (mut write, mut read) = ws_stream.split();
                        let auth_sync_msg = manager.build_auth_sync_frame().await;
                        if write
                            .send(Message::Text(auth_sync_msg.into()))
                            .await
                            .is_err()
                        {
                            continue;
                        }

                        let mut ping_interval = tokio::time::interval(Duration::from_secs(25));
                        ping_interval
                            .set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

                        loop {
                            tokio::select! {
                                _ = shutdown_rx.changed() => {
                                    if *shutdown_rx.borrow() {
                                        let _ = write.close().await;
                                        return;
                                    }
                                }
                                _ = ping_interval.tick() => {
                                    if write.send(Message::Text(r#"{"t":"ping"}"#.into())).await.is_err() {
                                        break;
                                    }
                                }
                                ev = harness_events.recv() => {
                                    if ev.is_ok() {
                                        let has_clients = manager.inner.read().await.connected_clients > 0;
                                        if has_clients {
                                            if let Ok(frame) = manager.build_encrypted_snapshot(&bridge, "*").await {
                                                if write.send(Message::Text(frame.into())).await.is_err() {
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                                cmd = cmd_rx.recv() => {
                                    let Some(cmd) = cmd else { return; };
                                    match cmd {
                                        HostCommand::Reconnect => {
                                            let _ = write.close().await;
                                            break;
                                        }
                                        HostCommand::SyncAuth => {
                                            let msg = manager.build_auth_sync_frame().await;
                                            if write.send(Message::Text(msg.into())).await.is_err() {
                                                break;
                                            }
                                        }
                                        HostCommand::RevokeHash(hash) => {
                                            let msg = json!({ "t": "revoke", "device_hash": hash }).to_string();
                                            if write.send(Message::Text(msg.into())).await.is_err() {
                                                break;
                                            }
                                        }
                                        HostCommand::RotateHost(new_hash) => {
                                            let msg = json!({ "t": "rotate_host", "new_host_hash": new_hash }).to_string();
                                            let _ = write.send(Message::Text(msg.into())).await;
                                        }
                                        HostCommand::BroadcastSnapshot => {
                                            if let Ok(frame) = manager.build_encrypted_snapshot(&bridge, "*").await {
                                                if write.send(Message::Text(frame.into())).await.is_err() {
                                                    break;
                                                }
                                            }
                                        }
                                        HostCommand::SendSparkyReply { text } => {
                                            if let Ok(frame) = manager.seal_for_target("*", json!({ "kind": "sparky_reply", "text": text })).await {
                                                if write.send(Message::Text(frame.into())).await.is_err() {
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                                incoming = read.next() => {
                                    let Some(Ok(frame)) = incoming else {
                                        break;
                                    };
                                    if let Message::Text(txt) = frame {
                                        let responses = manager
                                            .handle_relay_text(&txt, &bridge, &app_handle)
                                            .await;
                                        for out in responses {
                                            if write.send(Message::Text(out.into())).await.is_err() {
                                                break;
                                            }
                                        }
                                    } else if matches!(frame, Message::Close(_)) {
                                        break;
                                    }
                                }
                            }
                        }

                        {
                            let mut g = manager.inner.write().await;
                            g.connected = false;
                            g.connected_clients = 0;
                        }
                    }
                    Err(err) => {
                        warn!(error = %err, "mobile relay outbound connect failed");
                        {
                            let mut g = manager.inner.write().await;
                            g.connected = false;
                            g.connected_clients = 0;
                            g.last_error = Some(err.to_string());
                        }
                        tokio::select! {
                            _ = shutdown_rx.changed() => {
                                if *shutdown_rx.borrow() { break; }
                            }
                            cmd = cmd_rx.recv() => {
                                if cmd.is_none() { break; }
                            }
                            () = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                        }
                        backoff_secs = (backoff_secs * 2).min(30);
                    }
                }
            }
        });
    }

    async fn build_auth_sync_frame(&self) -> String {
        let mut g = self.inner.write().await;
        let now = Utc::now();
        g.pending_pairs.retain(|p| p.expires_at > now);
        let pair_hashes: Vec<String> = g
            .pending_pairs
            .iter()
            .map(|p| p.token_hash.clone())
            .collect();
        let device_hashes = g.config.device_hashes();
        json!({
            "t": "auth_sync",
            "pair_hashes": pair_hashes,
            "device_hashes": device_hashes,
        })
        .to_string()
    }

    async fn seal_for_target(&self, target: &str, payload: Value) -> Result<String, String> {
        let (key_str, seq) = {
            let mut g = self.inner.write().await;
            let seq = g.send_seq;
            g.send_seq = g.send_seq.saturating_add(1);
            (g.config.e2ee_key.clone(), seq)
        };
        let key = decode_key(&key_str).map_err(|e| e.to_string())?;
        let sealed = seal_json(&key, seq, payload).map_err(|e| e.to_string())?;
        Ok(json!({ "t": "data", "to": target, "p": sealed }).to_string())
    }

    async fn build_encrypted_snapshot(
        &self,
        bridge: &DesktopApp,
        target: &str,
    ) -> Result<String, String> {
        let snapshot = bridge.snapshot().await;
        let history = load_ask_history_at(&default_sparky_persona_dir(), 30).unwrap_or_default();
        let history_json: Vec<Value> = history
            .into_iter()
            .map(|h| json!({ "role": h.role, "text": h.text, "ts": h.timestamp }))
            .collect();
        self.seal_for_target(
            target,
            json!({
                "kind": "snapshot",
                "snapshot": snapshot,
                "sparky_history": history_json,
            }),
        )
        .await
    }

    #[allow(clippy::too_many_lines)]
    async fn handle_relay_text(
        &self,
        raw: &str,
        bridge: &DesktopApp,
        app_handle: &tauri::AppHandle,
    ) -> Vec<String> {
        let Ok(msg) = serde_json::from_str::<Value>(raw) else {
            return Vec::new();
        };
        let t = msg.get("t").and_then(Value::as_str).unwrap_or("");
        if t == "peer" {
            let event = msg.get("event").and_then(Value::as_str).unwrap_or("");
            let cid = msg.get("client_id").and_then(Value::as_str).unwrap_or("");
            let mut g = self.inner.write().await;
            if event == "joined" {
                g.connected_clients = g.connected_clients.saturating_add(1);
                if !cid.is_empty() {
                    g.client_recv_seq.insert(cid.to_owned(), 0);
                }
            } else if event == "left" {
                g.connected_clients = g.connected_clients.saturating_sub(1);
                if !cid.is_empty() {
                    g.client_recv_seq.remove(cid);
                }
            }
            return Vec::new();
        }

        if t != "data" {
            return Vec::new();
        }
        let from = msg
            .get("from")
            .and_then(Value::as_str)
            .unwrap_or("*")
            .to_owned();
        let Some(cipher_b64) = msg.get("p").and_then(Value::as_str) else {
            return Vec::new();
        };

        let decrypted = {
            let mut g = self.inner.write().await;
            let Ok(key) = decode_key(&g.config.e2ee_key) else {
                return Vec::new();
            };
            let seq_entry = g.client_recv_seq.entry(from.clone()).or_insert(0);
            match open_json(&key, cipher_b64, seq_entry) {
                Ok(v) => v,
                Err(err) => {
                    warn!(error = %err, "rejected invalid mobile E2EE frame");
                    return Vec::new();
                }
            }
        };

        let kind = decrypted.get("kind").and_then(Value::as_str).unwrap_or("");
        let mut out = Vec::new();

        match kind {
            "pair_hello" => {
                let pair_token = decrypted
                    .get("pair_token")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let device_name = decrypted
                    .get("device_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Mobile Device");
                let pair_result = {
                    let mut g = self.inner.write().await;
                    let now = Utc::now();
                    g.pending_pairs.retain(|p| p.expires_at > now);
                    if let Some(pos) = g.pending_pairs.iter().position(|p| p.token == pair_token) {
                        g.pending_pairs.remove(pos);
                        let (rec, secret) = g.config.register_device(device_name);
                        let _ = g.store.save(&g.config);
                        Ok((rec.id, secret))
                    } else {
                        Err("Pairing code expired or already used.".to_owned())
                    }
                };
                match pair_result {
                    Ok((device_id, device_secret)) => {
                        out.push(self.build_auth_sync_frame().await);
                        if let Ok(frame) = self
                            .seal_for_target(
                                &from,
                                json!({
                                    "kind": "pair_ok",
                                    "device_id": device_id,
                                    "device_secret": device_secret,
                                }),
                            )
                            .await
                        {
                            out.push(frame);
                        }
                        if let Ok(snap) = self.build_encrypted_snapshot(bridge, &from).await {
                            out.push(snap);
                        }
                    }
                    Err(err) => {
                        if let Ok(frame) = self
                            .seal_for_target(&from, json!({ "kind": "pair_err", "error": err }))
                            .await
                        {
                            out.push(frame);
                        }
                    }
                }
            }
            "hello" | "snapshot_req" => {
                if let Some(device_id) = decrypted.get("device_id").and_then(Value::as_str) {
                    if !device_id.is_empty() {
                        let mut g = self.inner.write().await;
                        if g.config.touch_device(device_id) {
                            let _ = g.store.save(&g.config);
                        }
                    }
                }
                if let Ok(snap) = self.build_encrypted_snapshot(bridge, &from).await {
                    out.push(snap);
                }
            }
            "rpc_req" => {
                let req_id = decrypted
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let method = decrypted
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let params = decrypted
                    .get("params")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let rpc_req = JsonRpcRequest::new(
                    RequestId::new(if req_id.is_empty() {
                        bridge.next_request_id()
                    } else {
                        req_id.clone()
                    }),
                    method,
                    Some(params),
                );
                let res_payload = match bridge.forward_request(rpc_req).await {
                    Ok(resp) => {
                        if let Some(err) = resp.error {
                            json!({ "kind": "rpc_res", "id": req_id, "error": err.message })
                        } else {
                            json!({ "kind": "rpc_res", "id": req_id, "result": resp.result })
                        }
                    }
                    Err(err) => {
                        json!({ "kind": "rpc_res", "id": req_id, "error": err.to_string() })
                    }
                };
                if let Ok(frame) = self.seal_for_target(&from, res_payload).await {
                    out.push(frame);
                }
                if let Ok(snap) = self.build_encrypted_snapshot(bridge, "*").await {
                    out.push(snap);
                }
            }
            "sparky_ask" => {
                let prompt = decrypted
                    .get("prompt")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if !prompt.is_empty() {
                    let _ = app_handle.emit("mobile-sparky-ask", json!({ "prompt": prompt }));
                }
            }
            _ => {}
        }

        out
    }
}

fn normalize_relay_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid relay URL: {e}"))?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err("Relay URL must start with https://".to_owned());
    }
    Ok(trimmed.to_owned())
}

fn build_host_ws_request(
    relay_url: &str,
    relay_id: &str,
    host_hash: &str,
    extra_headers: &HashMap<String, String>,
) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, String> {
    let ws_url = build_host_ws_url(relay_url, relay_id, host_hash)?;
    let mut req = ws_url
        .into_client_request()
        .map_err(|e| format!("Failed to build relay WebSocket request: {e}"))?;
    for (k, v) in extra_headers {
        let name = HeaderName::from_bytes(k.trim().as_bytes())
            .map_err(|e| format!("Invalid header name {k}: {e}"))?;
        let val = HeaderValue::from_str(v.trim())
            .map_err(|e| format!("Invalid header value for {k}: {e}"))?;
        req.headers_mut().insert(name, val);
    }
    Ok(req)
}

fn build_host_ws_url(relay_url: &str, relay_id: &str, host_hash: &str) -> Result<String, String> {
    let mut url = Url::parse(relay_url).map_err(|e| format!("Invalid relay URL: {e}"))?;
    let ws_scheme = match url.scheme() {
        "https" => "wss",
        "http" => "ws",
        other => return Err(format!("Unsupported relay URL scheme: {other}")),
    };
    url.set_scheme(ws_scheme)
        .map_err(|()| "Failed to convert relay URL to WebSocket scheme".to_owned())?;
    url.set_path("/ws");
    url.query_pairs_mut()
        .clear()
        .append_pair("room", relay_id)
        .append_pair("role", "host")
        .append_pair("auth", host_hash);
    Ok(url.to_string())
}
