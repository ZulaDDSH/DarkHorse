use std::sync::Arc;

use agent_core::CredentialStore;
use agent_protocol::ProviderKind;
use futures_util::{SinkExt as _, StreamExt as _};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};
use tokio::sync::{RwLock, mpsc};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

pub const SPARKY_LIVE_AUDIO_EVENT: &str = "sparky-live-audio";
pub const SPARKY_LIVE_TRANSCRIPT_EVENT: &str = "sparky-live-transcript";
pub const SPARKY_LIVE_STATE_EVENT: &str = "sparky-live-state";

pub const DEFAULT_LIVE_VOICE_NAME: &str = "Fenrir";
pub const PRIMARY_GEMINI_LIVE_MODEL: &str = "models/gemini-4-live";
pub const FALLBACK_GEMINI_LIVE_MODEL: &str = "models/gemini-2.5-flash-native-audio-preview-12-2025";

const GEMINI_LIVE_WS_BASE: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
const MAX_OUTBOUND_QUEUE: usize = 64;
const MAX_PCM_CHUNK_BASE64_BYTES: usize = 256 * 1024;
const MAX_SYSTEM_INSTRUCTION_CHARS: usize = 12_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveAudioPayload {
    pub pcm24_base64: String,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveTranscriptPayload {
    pub role: String,
    pub text: String,
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveStatePayload {
    pub state: String,
    pub model: String,
    pub voice_name: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeminiLiveIncomingEvent {
    SetupComplete,
    AudioChunk { pcm24_base64: String },
    InputTranscript { text: String, finished: bool },
    OutputTranscript { text: String, finished: bool },
    Interrupted,
    TurnComplete,
}

enum OutboundFrame {
    Audio(String),
    Text(String),
    Close,
}

#[derive(Debug, Clone, Default)]
pub struct GeminiLiveSessionManager {
    tx: Arc<RwLock<Option<mpsc::Sender<OutboundFrame>>>>,
}

pub fn resolve_gemini_api_key() -> Option<String> {
    if let Ok(store) = CredentialStore::default_store()
        && let Ok(Some(token)) = store.get(&ProviderKind::Custom("gemini".to_owned()))
    {
        let access = token.access_token.trim();
        if !access.is_empty() && !access.starts_with("http://") && !access.starts_with("https://") {
            return Some(access.to_owned());
        }
        if let Some(scope) = token.scope.as_deref().map(str::trim)
            && !scope.is_empty()
        {
            return Some(scope.to_owned());
        }
    }
    if let Ok(key) = std::env::var("GEMINI_API_KEY") {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    None
}

pub fn sanitize_live_voice_name(raw: Option<&str>) -> String {
    let candidate = raw.map_or("", str::trim);
    match candidate {
        "Fenrir" | "Puck" | "Charon" | "Orus" | "Aoede" | "Kore" | "Leda" | "Zephyr" => {
            candidate.to_owned()
        }
        _ => DEFAULT_LIVE_VOICE_NAME.to_owned(),
    }
}

pub fn build_live_setup_payload(model: &str, voice_name: &str, system_instruction: &str) -> Value {
    let clipped: String = system_instruction
        .chars()
        .take(MAX_SYSTEM_INSTRUCTION_CHARS)
        .collect();
    json!({
        "setup": {
            "model": model,
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": {
                    "voiceConfig": {
                        "prebuiltVoiceConfig": {
                            "voiceName": voice_name
                        }
                    }
                }
            },
            "inputAudioTranscription": {},
            "outputAudioTranscription": {},
            "systemInstruction": {
                "parts": [
                    { "text": clipped }
                ]
            }
        }
    })
}

pub fn build_realtime_audio_payload(pcm16_base64: &str) -> Value {
    json!({
        "realtimeInput": {
            "mediaChunks": [
                {
                    "mimeType": "audio/pcm;rate=16000",
                    "data": pcm16_base64
                }
            ]
        }
    })
}

pub fn build_client_text_payload(text: &str) -> Value {
    json!({
        "clientContent": {
            "turns": [
                {
                    "role": "user",
                    "parts": [{ "text": text }]
                }
            ],
            "turnComplete": true
        }
    })
}

pub fn parse_server_message(raw: &str) -> Vec<GeminiLiveIncomingEvent> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut events = Vec::new();

    if val.get("setupComplete").is_some() {
        events.push(GeminiLiveIncomingEvent::SetupComplete);
    }

    if let Some(sc) = val.get("serverContent") {
        if sc
            .get("interrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            events.push(GeminiLiveIncomingEvent::Interrupted);
        }
        if let Some(in_tr) = sc.get("inputTranscription")
            && let Some(text) = in_tr.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            events.push(GeminiLiveIncomingEvent::InputTranscript {
                text: text.to_owned(),
                finished: in_tr
                    .get("finished")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        if let Some(out_tr) = sc.get("outputTranscription")
            && let Some(text) = out_tr.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            events.push(GeminiLiveIncomingEvent::OutputTranscript {
                text: text.to_owned(),
                finished: out_tr
                    .get("finished")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        if let Some(parts) = sc
            .get("modelTurn")
            .and_then(|mt| mt.get("parts"))
            .and_then(Value::as_array)
        {
            for part in parts {
                if let Some(inline) = part.get("inlineData") {
                    let mime = inline.get("mimeType").and_then(Value::as_str).unwrap_or("");
                    if mime.starts_with("audio/")
                        && let Some(data) = inline.get("data").and_then(Value::as_str)
                        && !data.is_empty()
                    {
                        events.push(GeminiLiveIncomingEvent::AudioChunk {
                            pcm24_base64: data.to_owned(),
                        });
                    }
                }
            }
        }
        if sc
            .get("turnComplete")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            events.push(GeminiLiveIncomingEvent::TurnComplete);
        }
    }

    events
}

fn emit_state(app: &AppHandle, state: &str, model: &str, voice_name: &str, detail: Option<String>) {
    let _ = app.emit(
        SPARKY_LIVE_STATE_EVENT,
        SparkyLiveStatePayload {
            state: state.to_owned(),
            model: model.to_owned(),
            voice_name: voice_name.to_owned(),
            detail,
        },
    );
}

impl GeminiLiveSessionManager {
    pub async fn start(
        &self,
        app: AppHandle,
        voice_name: Option<String>,
        system_instruction: String,
    ) -> Result<SparkyLiveStatePayload, String> {
        let Some(api_key) = resolve_gemini_api_key() else {
            return Err(
                "No Google Gemini API key found. Connect Gemini in Settings -> Connectors or Sparky Setup to use Gemini Live."
                    .to_owned(),
            );
        };

        self.stop().await;

        let resolved_voice = sanitize_live_voice_name(voice_name.as_deref());
        let (tx, rx) = mpsc::channel::<OutboundFrame>(MAX_OUTBOUND_QUEUE);
        {
            let mut guard = self.tx.write().await;
            *guard = Some(tx);
        }

        let tx_slot = self.tx.clone();
        let voice_clone = resolved_voice.clone();
        let initial_state = SparkyLiveStatePayload {
            state: "connecting".to_owned(),
            model: PRIMARY_GEMINI_LIVE_MODEL.to_owned(),
            voice_name: resolved_voice,
            detail: Some("Connecting to Gemini Live native audio...".to_owned()),
        };

        tokio::spawn(async move {
            run_live_loop(app, api_key, voice_clone, system_instruction, rx, tx_slot).await;
        });

        Ok(initial_state)
    }

    pub async fn send_audio(&self, pcm16_base64: String) -> Result<(), String> {
        if pcm16_base64.len() > MAX_PCM_CHUNK_BASE64_BYTES {
            return Err("audio chunk exceeds size limit".to_owned());
        }
        let sender = self.tx.read().await.clone();
        let Some(tx) = sender else {
            return Err("no active live voice session".to_owned());
        };
        let _ = tx.try_send(OutboundFrame::Audio(pcm16_base64));
        Ok(())
    }

    pub async fn send_text(&self, text: String) -> Result<(), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let sender = self.tx.read().await.clone();
        let Some(tx) = sender else {
            return Err("no active live voice session".to_owned());
        };
        tx.send(OutboundFrame::Text(trimmed.to_owned()))
            .await
            .map_err(|_| "live voice session closed".to_owned())
    }

    pub async fn stop(&self) {
        let prev = self.tx.write().await.take();
        if let Some(tx) = prev {
            let _ = tx.try_send(OutboundFrame::Close);
        }
    }
}

fn handle_server_text(
    app: &AppHandle,
    model: &str,
    voice_name: &str,
    txt: &str,
    setup_done: &mut bool,
) {
    for ev in parse_server_message(txt) {
        match ev {
            GeminiLiveIncomingEvent::SetupComplete => {
                *setup_done = true;
                emit_state(app, "listening", model, voice_name, None);
            }
            GeminiLiveIncomingEvent::AudioChunk { pcm24_base64 } => {
                emit_state(app, "speaking", model, voice_name, None);
                let _ = app.emit(
                    SPARKY_LIVE_AUDIO_EVENT,
                    SparkyLiveAudioPayload {
                        pcm24_base64,
                        sample_rate: 24_000,
                    },
                );
            }
            GeminiLiveIncomingEvent::InputTranscript { text, finished } => {
                let _ = app.emit(
                    SPARKY_LIVE_TRANSCRIPT_EVENT,
                    SparkyLiveTranscriptPayload {
                        role: "user".to_owned(),
                        text,
                        finished,
                    },
                );
            }
            GeminiLiveIncomingEvent::OutputTranscript { text, finished } => {
                let _ = app.emit(
                    SPARKY_LIVE_TRANSCRIPT_EVENT,
                    SparkyLiveTranscriptPayload {
                        role: "assistant".to_owned(),
                        text,
                        finished,
                    },
                );
            }
            GeminiLiveIncomingEvent::Interrupted => {
                emit_state(app, "interrupted", model, voice_name, None);
            }
            GeminiLiveIncomingEvent::TurnComplete => {
                emit_state(app, "listening", model, voice_name, None);
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn run_live_loop(
    app: AppHandle,
    api_key: String,
    voice_name: String,
    system_instruction: String,
    mut rx: mpsc::Receiver<OutboundFrame>,
    tx_slot: Arc<RwLock<Option<mpsc::Sender<OutboundFrame>>>>,
) {
    let models = [PRIMARY_GEMINI_LIVE_MODEL, FALLBACK_GEMINI_LIVE_MODEL];
    let mut last_error: Option<String> = None;

    for (idx, model) in models.iter().enumerate() {
        emit_state(
            &app,
            "connecting",
            model,
            &voice_name,
            Some(format!("Connecting to {model}...")),
        );
        let url = format!("{GEMINI_LIVE_WS_BASE}?key={api_key}");
        let Ok((ws_stream, _)) = connect_async(&url).await else {
            last_error = Some("Unable to reach Gemini Live WebSocket endpoint.".to_owned());
            break;
        };

        let (mut write, mut read) = ws_stream.split();
        let setup_msg = build_live_setup_payload(model, &voice_name, &system_instruction);
        if write
            .send(Message::Text(setup_msg.to_string().into()))
            .await
            .is_err()
        {
            last_error = Some("Failed to send Gemini Live setup handshake.".to_owned());
            continue;
        }

        let mut setup_done = false;
        let mut should_try_fallback = false;
        let mut user_closed = false;

        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    match outbound {
                        Some(OutboundFrame::Audio(chunk)) => {
                            if setup_done {
                                let msg = build_realtime_audio_payload(&chunk);
                                if write.send(Message::Text(msg.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Some(OutboundFrame::Text(text)) => {
                            if setup_done {
                                let msg = build_client_text_payload(&text);
                                if write.send(Message::Text(msg.to_string().into())).await.is_err() {
                                    break;
                                }
                                emit_state(&app, "thinking", model, &voice_name, None);
                            }
                        }
                        Some(OutboundFrame::Close) | None => {
                            let _ = write.send(Message::Close(None)).await;
                            user_closed = true;
                            break;
                        }
                    }
                }
                incoming = read.next() => {
                    match incoming {
                        Some(Ok(Message::Text(txt))) => {
                            handle_server_text(&app, model, &voice_name, txt.as_str(), &mut setup_done);
                        }
                        Some(Ok(Message::Binary(bin))) => {
                            if let Ok(txt) = std::str::from_utf8(&bin) {
                                handle_server_text(&app, model, &voice_name, txt, &mut setup_done);
                            }
                        }
                        Some(Ok(Message::Close(frame))) => {
                            let reason = frame
                                .as_ref()
                                .map(|f| f.reason.to_string())
                                .unwrap_or_default();
                            if !setup_done && idx + 1 < models.len() {
                                should_try_fallback = true;
                            }
                            if !reason.is_empty() {
                                last_error = Some(reason);
                            }
                            break;
                        }
                        Some(Ok(Message::Ping(payload))) => {
                            let _ = write.send(Message::Pong(payload)).await;
                        }
                        Some(Ok(Message::Pong(_) | Message::Frame(_))) => {}
                        Some(Err(err)) => {
                            last_error = Some(format!("Live voice stream interrupted: {err}"));
                            if !setup_done && idx + 1 < models.len() {
                                should_try_fallback = true;
                            }
                            break;
                        }
                        None => {
                            if !setup_done && idx + 1 < models.len() {
                                should_try_fallback = true;
                            }
                            break;
                        }
                    }
                }
            }
        }

        if user_closed || !should_try_fallback {
            let mut guard = tx_slot.write().await;
            *guard = None;
            emit_state(
                &app,
                "closed",
                model,
                &voice_name,
                if user_closed { None } else { last_error },
            );
            return;
        }
    }

    let mut guard = tx_slot.write().await;
    *guard = None;
    emit_state(
        &app,
        "closed",
        FALLBACK_GEMINI_LIVE_MODEL,
        &voice_name,
        last_error,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_setup_and_realtime_audio_payloads() {
        let setup = build_live_setup_payload(
            PRIMARY_GEMINI_LIVE_MODEL,
            "Fenrir",
            "You are Sparky, warm and concise.",
        );
        assert_eq!(setup["setup"]["model"], PRIMARY_GEMINI_LIVE_MODEL);
        assert_eq!(
            setup["setup"]["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]
                ["voiceName"],
            "Fenrir"
        );
        assert_eq!(
            setup["setup"]["systemInstruction"]["parts"][0]["text"],
            "You are Sparky, warm and concise."
        );

        let audio = build_realtime_audio_payload("AAAA");
        assert_eq!(
            audio["realtimeInput"]["mediaChunks"][0]["mimeType"],
            "audio/pcm;rate=16000"
        );
        assert_eq!(audio["realtimeInput"]["mediaChunks"][0]["data"], "AAAA");
    }

    #[test]
    fn parses_setup_audio_transcripts_and_interrupted_events() {
        assert_eq!(
            parse_server_message(r#"{"setupComplete":{}}"#),
            vec![GeminiLiveIncomingEvent::SetupComplete]
        );

        let server_msg = r#"{
            "serverContent": {
                "interrupted": true,
                "inputTranscription": {"text": "Hey Sparky", "finished": true},
                "outputTranscription": {"text": "Hey there, what are we building?", "finished": false},
                "modelTurn": {
                    "parts": [
                        {"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": "AQID"}}
                    ]
                },
                "turnComplete": true
            }
        }"#;
        let parsed = parse_server_message(server_msg);
        assert_eq!(parsed.len(), 5);
        assert_eq!(parsed[0], GeminiLiveIncomingEvent::Interrupted);
        assert_eq!(
            parsed[1],
            GeminiLiveIncomingEvent::InputTranscript {
                text: "Hey Sparky".to_owned(),
                finished: true
            }
        );
        assert_eq!(
            parsed[2],
            GeminiLiveIncomingEvent::OutputTranscript {
                text: "Hey there, what are we building?".to_owned(),
                finished: false
            }
        );
        assert_eq!(
            parsed[3],
            GeminiLiveIncomingEvent::AudioChunk {
                pcm24_base64: "AQID".to_owned()
            }
        );
        assert_eq!(parsed[4], GeminiLiveIncomingEvent::TurnComplete);
    }

    #[test]
    fn sanitizes_voice_name_to_warm_male_default() {
        assert_eq!(sanitize_live_voice_name(None), "Fenrir");
        assert_eq!(sanitize_live_voice_name(Some("unknown")), "Fenrir");
        assert_eq!(sanitize_live_voice_name(Some("Charon")), "Charon");
        assert_eq!(sanitize_live_voice_name(Some("Puck")), "Puck");
    }
}
