use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agent_protocol::{JsonRpcRequest, RequestId};
use chrono::Utc;
use futures_util::{SinkExt as _, StreamExt as _};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::Emitter as _;
use tokio::sync::{OwnedSemaphorePermit, RwLock, Semaphore, mpsc, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use tracing::{info, warn};
use url::Url;

use crate::bridge::DesktopApp;
use crate::sparky_memory::load_ask_history_at;
use crate::sparky_persona::default_sparky_persona_dir;

use super::crypto::{decode_key, generate_random_token, open_json_with_watermark, seal_json};
use super::store::{
    MobileRelayConfig, MobileRelayStore, PairedDeviceView, PairingTicket, PendingPairToken,
    build_pairing_url, create_pending_pair_token,
};

const MAX_QUEUED_SPARKY_REPLIES: usize = 32;
const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const WS_SEND_TIMEOUT: Duration = Duration::from_secs(10);
const WS_CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_CONCURRENT_MOBILE_RPCS: usize = 4;
const MAX_PENDING_MOBILE_RPCS: usize = 16;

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
    SendEncrypted { target: String, payload: Value },
}

/// Bounds the RPCs phones may have running or waiting to run.
#[derive(Debug, Clone)]
struct RpcGate {
    pending: Arc<Semaphore>,
    running: Arc<Semaphore>,
}

impl RpcGate {
    fn new(max_pending: usize, max_running: usize) -> Self {
        Self {
            pending: Arc::new(Semaphore::new(max_pending)),
            running: Arc::new(Semaphore::new(max_running)),
        }
    }

    fn admit(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.pending).try_acquire_owned().ok()
    }

    /// Runs `forward` once a slot is free. `still_paired` is asked at that
    /// point, so a device revoked while queued gets `None`.
    async fn run(
        self,
        _admitted: OwnedSemaphorePermit,
        still_paired: impl Future<Output = bool> + Send,
        forward: impl Future<Output = Value> + Send,
    ) -> Option<Value> {
        let _slot = self.running.acquire_owned().await.ok()?;
        if !still_paired.await {
            return None;
        }
        Some(forward.await)
    }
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
    pending_sparky_replies: VecDeque<String>,
}

#[derive(Debug, Clone)]
pub struct MobileRelayManager {
    inner: Arc<RwLock<RelayInner>>,
    cmd_tx: mpsc::UnboundedSender<HostCommand>,
    cmd_rx: Arc<tokio::sync::Mutex<Option<mpsc::UnboundedReceiver<HostCommand>>>>,
    rpc_gate: RpcGate,
}

impl Default for MobileRelayManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MobileRelayManager {
    pub fn new() -> Self {
        let store = MobileRelayStore::default_store();
        let (config, last_error) = match store.try_load() {
            Ok(Some(existing)) => (existing, None),
            Ok(None) => {
                let fresh = MobileRelayConfig::default();
                let save_err = store.save(&fresh).err();
                (fresh, save_err)
            }
            Err(err) => {
                warn!(error = %err, "preserving unreadable mobile relay config on disk");
                (MobileRelayConfig::default(), Some(err))
            }
        };
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        Self {
            inner: Arc::new(RwLock::new(RelayInner {
                store,
                config,
                connected: false,
                connected_clients: 0,
                last_error,
                pending_pairs: Vec::new(),
                send_seq: 1,
                client_recv_seq: HashMap::new(),
                pending_sparky_replies: VecDeque::new(),
            })),
            cmd_tx,
            cmd_rx: Arc::new(tokio::sync::Mutex::new(Some(cmd_rx))),
            rpc_gate: RpcGate::new(MAX_PENDING_MOBILE_RPCS, MAX_CONCURRENT_MOBILE_RPCS),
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
            let old_origin = relay_origin(&guard.config.relay_url);
            let new_origin = relay_origin(&clean_url);
            let origin_changed = old_origin.is_some() && old_origin != new_origin;
            let (updated_cfg, ()) = guard.store.update(|cfg| {
                cfg.relay_url.clone_from(&clean_url);
                cfg.enabled = enabled;
                if origin_changed {
                    cfg.extra_headers.clear();
                    cfg.host_secret = generate_random_token(32);
                }
                Ok(())
            })?;
            guard.config = updated_cfg;
            if !enabled {
                guard.pending_pairs.clear();
            }
            guard.last_error = None;
        }
        let _ = self.cmd_tx.send(HostCommand::Reconnect);
        Ok(self.status().await)
    }

    pub async fn create_pairing(&self, auto_renew: bool) -> Result<PairingTicket, String> {
        let mut guard = self.inner.write().await;
        let relay_url = normalize_relay_url(&guard.config.relay_url)?;
        if relay_url.is_empty() {
            return Err("Set your remote relay URL first.".to_owned());
        }
        if !guard.config.enabled {
            if auto_renew {
                return Err("Mobile Companion is turned off.".to_owned());
            }
            let (updated_cfg, ()) = guard.store.update(|cfg| {
                cfg.enabled = true;
                Ok(())
            })?;
            guard.config = updated_cfg;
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
            let (updated_cfg, hash) = guard.store.update(|cfg| Ok(cfg.revoke_device(device_id)))?;
            guard.config = updated_cfg;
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
            let (updated_cfg, host_hash) = guard.store.update(|cfg| {
                cfg.rotate_keys();
                Ok(cfg.host_auth_hash())
            })?;
            guard.config = updated_cfg;
            guard.pending_pairs.clear();
            guard.client_recv_seq.clear();
            host_hash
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
                            match cmd {
                                None => break,
                                Some(HostCommand::SendSparkyReply { text }) => {
                                    manager.queue_sparky_reply(text).await;
                                }
                                Some(_) => {}
                            }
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
                            cmd = cmd_rx.recv() => {
                                match cmd {
                                    None => break,
                                    Some(HostCommand::SendSparkyReply { text }) => {
                                        manager.queue_sparky_reply(text).await;
                                    }
                                    Some(_) => {}
                                }
                            }
                            () = tokio::time::sleep(Duration::from_secs(10)) => {}
                        }
                        continue;
                    }
                };

                let connect_outcome = tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() { break; }
                        continue;
                    }
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            None => break,
                            Some(HostCommand::SendSparkyReply { text }) => {
                                manager.queue_sparky_reply(text).await;
                            }
                            Some(_) => {}
                        }
                        continue;
                    }
                    res = tokio::time::timeout(WS_CONNECT_TIMEOUT, connect_async(ws_req)) => res,
                };

                match connect_outcome {
                    Ok(Ok((ws_stream, _))) => {
                        backoff_secs = 2;
                        info!("connected outbound to mobile relay");
                        {
                            let mut g = manager.inner.write().await;
                            g.connected = true;
                            g.last_error = None;
                        }
                        let (mut write, mut read) = ws_stream.split();
                        let auth_sync_msg = manager.build_auth_sync_frame().await;
                        if !send_text_bounded(&mut write, auth_sync_msg).await {
                            continue;
                        }
                        let queued_replies = manager.drain_queued_sparky_replies().await;
                        let mut flush_ok = true;
                        for (idx, reply_text) in queued_replies.iter().enumerate() {
                            if let Ok(frame) = manager
                                .seal_for_target(
                                    "*",
                                    json!({ "kind": "sparky_reply", "text": reply_text }),
                                )
                                .await
                                && !send_text_bounded(&mut write, frame).await
                            {
                                manager.requeue_sparky_replies(&queued_replies[idx..]).await;
                                flush_ok = false;
                                break;
                            }
                        }
                        if !flush_ok {
                            continue;
                        }

                        let mut ping_interval = tokio::time::interval(Duration::from_secs(25));
                        ping_interval
                            .set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

                        loop {
                            tokio::select! {
                                _ = shutdown_rx.changed() => {
                                    if *shutdown_rx.borrow() {
                                        close_bounded(&mut write).await;
                                        return;
                                    }
                                }
                                _ = ping_interval.tick() => {
                                    if !send_text_bounded(&mut write, r#"{"t":"ping"}"#.to_owned()).await {
                                        break;
                                    }
                                }
                                ev = harness_events.recv() => {
                                    if ev.is_ok() {
                                        let has_clients = manager.inner.read().await.connected_clients > 0;
                                        if has_clients
                                            && let Ok(frame) = manager.build_encrypted_snapshot(&bridge, "*").await
                                            && !send_text_bounded(&mut write, frame).await
                                        {
                                            break;
                                        }
                                    }
                                }
                                cmd = cmd_rx.recv() => {
                                    let Some(cmd) = cmd else { return; };
                                    match cmd {
                                        HostCommand::Reconnect => {
                                            close_bounded(&mut write).await;
                                            break;
                                        }
                                        HostCommand::SyncAuth => {
                                            let msg = manager.build_auth_sync_frame().await;
                                            if !send_text_bounded(&mut write, msg).await {
                                                break;
                                            }
                                        }
                                        HostCommand::RevokeHash(hash) => {
                                            let msg = json!({ "t": "revoke", "device_hash": hash }).to_string();
                                            if !send_text_bounded(&mut write, msg).await {
                                                break;
                                            }
                                        }
                                        HostCommand::RotateHost(new_hash) => {
                                            let msg = json!({ "t": "rotate_host", "new_host_hash": new_hash }).to_string();
                                            let _ = send_text_bounded(&mut write, msg).await;
                                        }
                                        HostCommand::BroadcastSnapshot => {
                                            if let Ok(frame) = manager.build_encrypted_snapshot(&bridge, "*").await
                                                && !send_text_bounded(&mut write, frame).await
                                            {
                                                break;
                                            }
                                        }
                                        HostCommand::SendSparkyReply { text } => {
                                            if let Ok(frame) = manager.seal_for_target("*", json!({ "kind": "sparky_reply", "text": text })).await
                                                && !send_text_bounded(&mut write, frame).await
                                            {
                                                manager.queue_sparky_reply(text).await;
                                                break;
                                            }
                                        }
                                        HostCommand::SendEncrypted { target, payload } => {
                                            if let Ok(frame) = manager.seal_for_target(&target, payload).await
                                                && !send_text_bounded(&mut write, frame).await
                                            {
                                                break;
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
                                        let mut send_failed = false;
                                        for out in responses {
                                            if !send_text_bounded(&mut write, out).await {
                                                send_failed = true;
                                                break;
                                            }
                                        }
                                        if send_failed {
                                            break;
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
                    Ok(Err(err)) => {
                        warn!(error = %err, "mobile relay outbound connect failed");
                        {
                            let mut g = manager.inner.write().await;
                            g.connected = false;
                            g.connected_clients = 0;
                            g.last_error = Some(redact_urls(&err.to_string()));
                        }
                        tokio::select! {
                            _ = shutdown_rx.changed() => {
                                if *shutdown_rx.borrow() { break; }
                            }
                            cmd = cmd_rx.recv() => {
                                match cmd {
                                    None => break,
                                    Some(HostCommand::SendSparkyReply { text }) => {
                                        manager.queue_sparky_reply(text).await;
                                    }
                                    Some(_) => {}
                                }
                            }
                            () = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                        }
                        backoff_secs = (backoff_secs * 2).min(30);
                    }
                    Err(_) => {
                        warn!("mobile relay outbound connect timed out");
                        {
                            let mut g = manager.inner.write().await;
                            g.connected = false;
                            g.connected_clients = 0;
                            g.last_error = Some("Timed out connecting to mobile relay.".to_owned());
                        }
                        tokio::select! {
                            _ = shutdown_rx.changed() => {
                                if *shutdown_rx.borrow() { break; }
                            }
                            cmd = cmd_rx.recv() => {
                                match cmd {
                                    None => break,
                                    Some(HostCommand::SendSparkyReply { text }) => {
                                        manager.queue_sparky_reply(text).await;
                                    }
                                    Some(_) => {}
                                }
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
            let mut g = self.inner.write().await;
            if event == "joined" {
                g.connected_clients = g.connected_clients.saturating_add(1);
            } else if event == "left" {
                g.connected_clients = g.connected_clients.saturating_sub(1);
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
            match open_json_with_watermark(&key, cipher_b64, |payload| {
                let auth_key = payload
                    .get("device_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(
                        || {
                            if payload.get("kind").and_then(Value::as_str) == Some("pair_hello") {
                                "__pair__".to_owned()
                            } else {
                                "__authenticated_peer__".to_owned()
                            }
                        },
                        str::to_owned,
                    );
                g.client_recv_seq.entry(auth_key).or_insert(0)
            }) {
                Ok(v) => v,
                Err(err) => {
                    warn!(error = %err, "rejected invalid mobile E2EE frame");
                    return Vec::new();
                }
            }
        };

        let kind = decrypted.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind != "pair_hello" {
            let paired = {
                let g = self.inner.read().await;
                is_frame_from_paired_device(&g.config, &decrypted)
            };
            if !paired {
                warn!(
                    kind,
                    "rejected mobile relay frame from unpaired or revoked device"
                );
                let Some(reply) = unpaired_rpc_reply(kind, &decrypted) else {
                    return Vec::new();
                };
                return self
                    .seal_for_target(&from, reply)
                    .await
                    .into_iter()
                    .collect();
            }
        }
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
                        match g.store.update(|cfg| Ok(cfg.register_device(device_name))) {
                            Ok((updated_cfg, (rec, secret))) => {
                                g.config = updated_cfg;
                                g.pending_pairs.remove(pos);
                                Ok((rec.id, secret))
                            }
                            Err(err) => Err(format!("Could not save paired device: {err}")),
                        }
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
                let Some(admitted) = self.rpc_gate.admit() else {
                    warn!("rejected mobile RPC: too many requests pending");
                    let reply = json!({
                        "kind": "rpc_res",
                        "id": req_id,
                        "error": "The desktop is busy. Try again in a moment.",
                    });
                    return self
                        .seal_for_target(&from, reply)
                        .await
                        .into_iter()
                        .collect();
                };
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
                    RequestId::new(bridge.next_request_id()),
                    method,
                    Some(params),
                );
                // Run the request off the relay loop so pings and host commands keep
                // flowing; the reply is sealed by the loop to keep sequence numbers ordered.
                let bridge = bridge.clone();
                let cmd_tx = self.cmd_tx.clone();
                let gate = self.rpc_gate.clone();
                let inner = Arc::clone(&self.inner);
                let frame = decrypted.clone();
                tauri::async_runtime::spawn(async move {
                    let device = frame.clone();
                    let still_paired = async move {
                        is_frame_from_paired_device(&inner.read().await.config, &device)
                    };
                    let forward = async move {
                        match bridge.forward_request(rpc_req).await {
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
                        }
                    };
                    let outcome = gate.run(admitted, still_paired, forward).await;
                    let Some(res_payload) =
                        outcome.or_else(|| unpaired_rpc_reply("rpc_req", &frame))
                    else {
                        return;
                    };
                    let _ = cmd_tx.send(HostCommand::SendEncrypted {
                        target: from,
                        payload: res_payload,
                    });
                    let _ = cmd_tx.send(HostCommand::BroadcastSnapshot);
                });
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

    async fn queue_sparky_reply(&self, text: String) {
        let mut g = self.inner.write().await;
        if g.pending_sparky_replies.len() >= MAX_QUEUED_SPARKY_REPLIES {
            g.pending_sparky_replies.pop_front();
        }
        g.pending_sparky_replies.push_back(text);
    }

    async fn drain_queued_sparky_replies(&self) -> Vec<String> {
        let mut g = self.inner.write().await;
        g.pending_sparky_replies.drain(..).collect()
    }

    async fn requeue_sparky_replies(&self, remaining: &[String]) {
        let mut g = self.inner.write().await;
        for text in remaining.iter().rev() {
            if g.pending_sparky_replies.len() >= MAX_QUEUED_SPARKY_REPLIES {
                g.pending_sparky_replies.pop_back();
            }
            g.pending_sparky_replies.push_front(text.clone());
        }
    }
}

/// Every phone-originated frame except `pair_hello` must name a device that is
/// still in the paired list, so a revoked device that kept the shared key is ignored.
fn is_frame_from_paired_device(config: &MobileRelayConfig, payload: &Value) -> bool {
    payload
        .get("device_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .is_some_and(|id| config.is_paired_device(id))
}

/// A rejected RPC still gets an answer so an outdated phone does not wait forever.
fn unpaired_rpc_reply(kind: &str, payload: &Value) -> Option<Value> {
    if kind != "rpc_req" {
        return None;
    }
    let id = payload.get("id").and_then(Value::as_str)?;
    Some(json!({
        "kind": "rpc_res",
        "id": id,
        "error": "This device is not paired. Pair it again from the desktop app.",
    }))
}

async fn send_text_bounded<S>(write: &mut S, text: String) -> bool
where
    S: futures_util::Sink<Message> + Unpin,
{
    matches!(
        tokio::time::timeout(WS_SEND_TIMEOUT, write.send(Message::Text(text.into()))).await,
        Ok(Ok(()))
    )
}

async fn close_bounded<S>(write: &mut S)
where
    S: futures_util::Sink<Message> + Unpin,
{
    let _ = tokio::time::timeout(WS_CLOSE_TIMEOUT, write.close()).await;
}

fn redact_urls(input: &str) -> String {
    input
        .split_whitespace()
        .map(|token| {
            let lower = token.to_ascii_lowercase();
            if lower.contains("http://")
                || lower.contains("https://")
                || lower.contains("ws://")
                || lower.contains("wss://")
            {
                "[redacted-endpoint]"
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn relay_origin(raw: &str) -> Option<(String, String, Option<u16>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    Some((
        parsed.scheme().to_ascii_lowercase(),
        host,
        parsed.port_or_known_default(),
    ))
}

fn normalize_relay_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid relay URL: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("Relay URL must use https:// (TLS is required).".to_owned());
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
    if url.scheme() != "https" {
        return Err(format!(
            "Unsupported relay URL scheme `{}` (https:// is required)",
            url.scheme()
        ));
    }
    url.set_scheme("wss")
        .map_err(|()| "Failed to convert relay URL to WebSocket scheme".to_owned())?;
    url.set_path("/ws");
    url.query_pairs_mut()
        .clear()
        .append_pair("room", relay_id)
        .append_pair("role", "host")
        .append_pair("auth", host_hash);
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use serde_json::json;

    use super::*;

    #[tokio::test]
    #[allow(clippy::expect_used)]
    async fn mobile_rpcs_are_bounded_and_rechecked_when_their_turn_comes() {
        let gate = RpcGate::new(2, 1);
        let first = gate.admit().expect("first admission");
        let second = gate.admit().expect("second admission");
        assert!(gate.admit().is_none());

        let slot = Arc::clone(&gate.running)
            .acquire_owned()
            .await
            .expect("slot");
        let paired = Arc::new(AtomicBool::new(true));
        let flag = Arc::clone(&paired);
        let queued = tokio::spawn(gate.clone().run(
            first,
            async move { flag.load(Ordering::SeqCst) },
            async { json!("ran") },
        ));
        tokio::task::yield_now().await;
        paired.store(false, Ordering::SeqCst);
        drop(slot);
        assert_eq!(queued.await.expect("queued rpc"), None);

        let ran = gate
            .clone()
            .run(second, async { true }, async { json!("ran") })
            .await;
        assert_eq!(ran, Some(json!("ran")));
        assert!(gate.admit().is_some());
    }

    #[test]
    fn rejected_rpc_requests_get_an_error_reply() {
        let req = json!({ "kind": "rpc_req", "id": "7", "method": "ping" });
        let reply = unpaired_rpc_reply("rpc_req", &req);
        assert!(reply.is_some_and(|r| {
            r["kind"] == "rpc_res" && r["id"] == "7" && r["error"].is_string()
        }));
        assert!(unpaired_rpc_reply("snapshot_req", &req).is_none());
        assert!(unpaired_rpc_reply("rpc_req", &json!({ "kind": "rpc_req" })).is_none());
    }

    #[test]
    fn frames_must_name_a_currently_paired_device() {
        let mut cfg = MobileRelayConfig::default();
        let (dev, _secret) = cfg.register_device("Phone");

        let ok = json!({ "kind": "rpc_req", "device_id": dev.id, "method": "ping" });
        assert!(is_frame_from_paired_device(&cfg, &ok));

        let missing = json!({ "kind": "rpc_req", "method": "ping" });
        assert!(!is_frame_from_paired_device(&cfg, &missing));

        let empty = json!({ "kind": "snapshot_req", "device_id": "" });
        assert!(!is_frame_from_paired_device(&cfg, &empty));

        let unknown = json!({ "kind": "sparky_ask", "device_id": "not-a-device" });
        assert!(!is_frame_from_paired_device(&cfg, &unknown));

        cfg.revoke_device(&dev.id);
        assert!(!is_frame_from_paired_device(&cfg, &ok));
    }
}
