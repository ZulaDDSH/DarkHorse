pub mod gemini_live;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agent_core::{
    DEFAULT_NEURAL_VOICE_ID, DesktopHeartbeat, LocalVoicePackProgress, SparkyInboxStore,
    SpeechToTextEngine, SttProviderKind, VoiceDescriptor, VoiceEngine, VoiceProviderKind,
    clean_for_speech, curated_neural_voices, default_heartbeat_path, default_inbox_path,
    default_voice_pack_dir, inspect_local_voice_pack, install_local_voice_pack,
    install_piper_voice, split_sentences,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::{RwLock, watch};
use tracing::debug;

use self::gemini_live::{
    DEFAULT_LIVE_VOICE_NAME, GeminiLiveSessionManager, SparkyLiveProjectRef,
    SparkyLiveStatePayload, resolve_gemini_api_key, sanitize_live_voice_name,
};

pub const SPARKY_INBOX_EVENT: &str = "sparky-inbox-message";
pub const SPARKY_VOICE_PACK_PROGRESS_EVENT: &str = "sparky-voice-pack-progress";

fn default_voice_engine() -> String {
    "auto".to_owned()
}

fn default_live_voice_name() -> String {
    DEFAULT_LIVE_VOICE_NAME.to_owned()
}

fn default_response_mode() -> String {
    "talk".to_owned()
}

fn default_audio_profile() -> String {
    "clean".to_owned()
}

const fn default_volume_percent() -> u8 {
    100
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct SparkyVoicePreferences {
    pub muted: bool,
    pub speak_proactive_alerts: bool,
    pub voice_id: String,
    pub rate_percent: i16,
    pub conversation_mode: bool,
    pub push_to_talk_hotkey: String,
    #[serde(default = "default_response_mode")]
    pub response_mode: String,
    #[serde(default = "default_audio_profile")]
    pub audio_profile: String,
    #[serde(default)]
    pub pitch_semitones: i8,
    #[serde(default)]
    pub bass_db: i8,
    #[serde(default)]
    pub presence_db: i8,
    #[serde(default = "default_volume_percent")]
    pub volume_percent: u8,
    #[serde(default = "default_true")]
    pub auto_learn: bool,
    #[serde(default = "default_true")]
    pub auto_tune_audio: bool,
    #[serde(default)]
    pub monitor_external_agents: bool,
    #[serde(default = "default_voice_engine")]
    pub voice_engine: String,
    #[serde(default = "default_live_voice_name")]
    pub live_voice_name: String,
}

impl Default for SparkyVoicePreferences {
    fn default() -> Self {
        Self {
            muted: false,
            speak_proactive_alerts: false,
            voice_id: DEFAULT_NEURAL_VOICE_ID.to_owned(),
            rate_percent: 0,
            conversation_mode: false,
            push_to_talk_hotkey: "Alt+V".to_owned(),
            response_mode: default_response_mode(),
            audio_profile: default_audio_profile(),
            pitch_semitones: 0,
            bass_db: 0,
            presence_db: 0,
            volume_percent: default_volume_percent(),
            auto_learn: true,
            auto_tune_audio: true,
            monitor_external_agents: false,
            voice_engine: default_voice_engine(),
            live_voice_name: default_live_voice_name(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkySynthesizedAudio {
    pub audio_base64: String,
    pub mime_type: String,
    pub provider_used: VoiceProviderKind,
    pub cleaned_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyCleanedSpeech {
    pub cleaned: String,
    pub sentences: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyTranscribedSpeech {
    pub text: String,
    pub provider_used: SttProviderKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct SparkyVoiceStatus {
    pub installed: bool,
    pub tts_installed: bool,
    pub stt_installed: bool,
    pub install_dir: String,
    pub tts_label: String,
    pub stt_provider: SttProviderKind,
    pub stt_label: String,
    #[serde(default)]
    pub installed_piper_voices: Vec<String>,
    #[serde(default)]
    pub has_gemini_key: bool,
}

#[derive(Debug, Clone)]
pub struct SparkyVoiceManager {
    engine: Arc<VoiceEngine>,
    stt: Arc<SpeechToTextEngine>,
    prefs_path: PathBuf,
    prefs: Arc<RwLock<SparkyVoicePreferences>>,
    inbox: SparkyInboxStore,
    heartbeat: DesktopHeartbeat,
    live: GeminiLiveSessionManager,
}

impl Default for SparkyVoiceManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SparkyVoiceManager {
    pub fn new() -> Self {
        let prefs_path = default_voice_prefs_path();
        let loaded = load_voice_prefs_at(&prefs_path);
        Self {
            engine: Arc::new(VoiceEngine::new()),
            stt: Arc::new(SpeechToTextEngine::new()),
            prefs_path,
            prefs: Arc::new(RwLock::new(loaded)),
            inbox: SparkyInboxStore::new(default_inbox_path()),
            heartbeat: DesktopHeartbeat::new(default_heartbeat_path()),
            live: GeminiLiveSessionManager::default(),
        }
    }

    pub async fn get_preferences(&self) -> SparkyVoicePreferences {
        self.prefs.read().await.clone()
    }

    pub async fn set_preferences(
        &self,
        mut next: SparkyVoicePreferences,
    ) -> Result<SparkyVoicePreferences, String> {
        next.rate_percent = next.rate_percent.clamp(-50, 100);
        next.pitch_semitones = next.pitch_semitones.clamp(-4, 4);
        next.bass_db = next.bass_db.clamp(-6, 6);
        next.presence_db = next.presence_db.clamp(-6, 6);
        next.volume_percent = next.volume_percent.min(100);
        if next.response_mode != "talk" && next.response_mode != "chat" {
            "talk".clone_into(&mut next.response_mode);
        }
        if !matches!(
            next.audio_profile.as_str(),
            "clean" | "warm_radio" | "deep_broadcast" | "vault_clean"
        ) {
            "clean".clone_into(&mut next.audio_profile);
        }
        if next.voice_id.trim().is_empty() {
            DEFAULT_NEURAL_VOICE_ID.clone_into(&mut next.voice_id);
        }
        if next.push_to_talk_hotkey.trim().is_empty() {
            "Alt+V".clone_into(&mut next.push_to_talk_hotkey);
        }
        if !matches!(
            next.voice_engine.as_str(),
            "auto" | "gemini_live" | "local_only"
        ) {
            "auto".clone_into(&mut next.voice_engine);
        }
        next.live_voice_name = sanitize_live_voice_name(Some(&next.live_voice_name));
        save_voice_prefs_at(&self.prefs_path, &next)?;
        let mut guard = self.prefs.write().await;
        *guard = next.clone();
        Ok(next)
    }

    pub fn list_voices(&self) -> Vec<VoiceDescriptor> {
        curated_neural_voices()
    }

    pub fn status(&self) -> SparkyVoiceStatus {
        let pack = inspect_local_voice_pack(&default_voice_pack_dir());
        let (stt_provider, stt_label) = self.stt.active_provider_summary();
        SparkyVoiceStatus {
            installed: pack.installed,
            tts_installed: pack.tts_installed,
            stt_installed: pack.stt_installed,
            install_dir: pack.install_dir,
            tts_label: pack.tts_engine,
            stt_provider,
            stt_label,
            installed_piper_voices: pack.installed_piper_voices,
            has_gemini_key: resolve_gemini_api_key().is_some(),
        }
    }

    pub async fn live_start(
        &self,
        app: AppHandle,
        voice_name: Option<String>,
        system_instruction: String,
        known_projects: Vec<SparkyLiveProjectRef>,
    ) -> Result<SparkyLiveStatePayload, String> {
        let fallback_voice = self.prefs.read().await.live_voice_name.clone();
        self.live
            .start(
                app,
                voice_name.or(Some(fallback_voice)),
                system_instruction,
                known_projects,
            )
            .await
    }

    pub async fn live_send_audio(&self, pcm16_base64: String) -> Result<(), String> {
        self.live.send_audio(pcm16_base64).await
    }

    pub async fn live_send_text(&self, text: String) -> Result<(), String> {
        self.live.send_text(text).await
    }

    pub async fn live_send_tool_response(
        &self,
        id: String,
        name: String,
        response: serde_json::Value,
    ) -> Result<(), String> {
        self.live.send_tool_response(id, name, response).await
    }

    pub async fn live_stop(&self) {
        self.live.stop().await;
    }

    pub async fn install_local_pack(&self, app: AppHandle) -> Result<SparkyVoiceStatus, String> {
        let root = default_voice_pack_dir();
        let emitter = app.clone();
        install_local_voice_pack(&root, move |progress: LocalVoicePackProgress| {
            let _ = emitter.emit(SPARKY_VOICE_PACK_PROGRESS_EVENT, &progress);
        })
        .await
        .map_err(|err| err.to_string())?;
        Ok(self.status())
    }

    pub async fn install_piper_voice(
        &self,
        app: AppHandle,
        voice_id: &str,
    ) -> Result<SparkyVoiceStatus, String> {
        let root = default_voice_pack_dir();
        let emitter = app.clone();
        install_piper_voice(&root, voice_id, move |progress: LocalVoicePackProgress| {
            let _ = emitter.emit(SPARKY_VOICE_PACK_PROGRESS_EVENT, &progress);
        })
        .await
        .map_err(|err| err.to_string())?;
        Ok(self.status())
    }

    pub fn clean_text(&self, raw: &str) -> SparkyCleanedSpeech {
        let cleaned = clean_for_speech(raw);
        let sentences = split_sentences(&cleaned);
        SparkyCleanedSpeech { cleaned, sentences }
    }

    pub async fn synthesize(
        &self,
        text: &str,
        voice_id: Option<&str>,
        rate_percent: Option<i16>,
    ) -> Result<SparkySynthesizedAudio, String> {
        let prefs = self.prefs.read().await.clone();
        let effective_voice = voice_id
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(&prefs.voice_id);
        let effective_rate = rate_percent.unwrap_or(prefs.rate_percent).clamp(-50, 100);
        let output = self
            .engine
            .synthesize(text, Some(effective_voice), effective_rate)
            .await
            .map_err(|err| err.to_string())?;
        Ok(SparkySynthesizedAudio {
            audio_base64: STANDARD.encode(&output.audio_bytes),
            mime_type: output.format.mime_type().to_owned(),
            provider_used: output.provider_used,
            cleaned_text: output.cleaned_text,
        })
    }

    pub async fn transcribe_wav_base64(
        &self,
        audio_base64: &str,
    ) -> Result<SparkyTranscribedSpeech, String> {
        let wav_bytes = STANDARD
            .decode(audio_base64.trim())
            .map_err(|err| format!("invalid base64 audio payload: {err}"))?;
        let result = self
            .stt
            .transcribe_wav_bytes(&wav_bytes)
            .await
            .map_err(|err| err.to_string())?;
        Ok(SparkyTranscribedSpeech {
            text: result.text,
            provider_used: result.provider_used,
        })
    }

    pub fn remove_heartbeat(&self) {
        self.heartbeat.remove();
    }

    pub fn spawn_inbox_watcher(
        &self,
        app: AppHandle,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> tokio::task::JoinHandle<()> {
        let inbox = self.inbox.clone();
        let heartbeat = self.heartbeat.clone();
        tokio::spawn(async move {
            let _ = heartbeat.touch();
            let mut last_seen_id = inbox.latest_entry_id();
            let mut poll_tick = tokio::time::interval(Duration::from_millis(500));
            poll_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut ticks: u64 = 0;

            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    _ = poll_tick.tick() => {
                        ticks = ticks.saturating_add(1);
                        if ticks.is_multiple_of(10) {
                            let _ = heartbeat.touch();
                        }
                        match inbox.read_after_id(last_seen_id.as_deref()) {
                            Ok((entries, next_last_id)) => {
                                last_seen_id = next_last_id;
                                for entry in entries {
                                    let _ = app.emit(SPARKY_INBOX_EVENT, &entry);
                                }
                            }
                            Err(err) => {
                                debug!(error = %err, "sparky inbox poll skipped");
                            }
                        }
                    }
                }
            }
            heartbeat.remove();
        })
    }
}

fn default_voice_prefs_path() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("dev", "darkhorse", "DarkHorse") {
        return dirs.config_dir().join("sparky-voice.json");
    }
    PathBuf::from(".darkhorse").join("sparky-voice.json")
}

pub fn load_voice_prefs_at(path: &Path) -> SparkyVoicePreferences {
    let Ok(raw) = fs::read_to_string(path) else {
        return SparkyVoicePreferences::default();
    };
    let mut prefs: SparkyVoicePreferences = serde_json::from_str(&raw).unwrap_or_default();
    if !prefs.voice_id.starts_with("kokoro:") && !prefs.voice_id.starts_with("piper:") {
        DEFAULT_NEURAL_VOICE_ID.clone_into(&mut prefs.voice_id);
    }
    prefs
}

pub fn save_voice_prefs_at(path: &Path, prefs: &SparkyVoicePreferences) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create voice config dir: {err}"))?;
    }
    let payload = serde_json::to_string_pretty(prefs)
        .map_err(|err| format!("failed to serialize voice preferences: {err}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, payload).map_err(|err| format!("failed to write voice config: {err}"))?;
    fs::rename(&tmp, path).map_err(|err| format!("failed to commit voice config: {err}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_preferences_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sparky-voice.json");
        assert_eq!(
            load_voice_prefs_at(&path),
            SparkyVoicePreferences::default()
        );

        let custom = SparkyVoicePreferences {
            muted: true,
            speak_proactive_alerts: false,
            voice_id: "kokoro:bm_lewis".to_owned(),
            rate_percent: 15,
            conversation_mode: true,
            push_to_talk_hotkey: "Alt+V".to_owned(),
            response_mode: "chat".to_owned(),
            audio_profile: "warm_radio".to_owned(),
            pitch_semitones: -2,
            bass_db: 3,
            presence_db: 1,
            volume_percent: 85,
            auto_learn: true,
            auto_tune_audio: true,
            monitor_external_agents: true,
            voice_engine: "gemini_live".to_owned(),
            live_voice_name: "Charon".to_owned(),
        };
        save_voice_prefs_at(&path, &custom)?;
        assert_eq!(load_voice_prefs_at(&path), custom);
        Ok(())
    }
}
