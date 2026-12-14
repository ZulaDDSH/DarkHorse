pub mod cleaner;
pub mod edge_tts;
pub mod fallback;
pub mod inbox;
pub mod local_pack;
pub mod stt;

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use cleaner::{clean_for_speech, split_sentences};
pub use edge_tts::EdgeNeuralTtsProvider;
pub use fallback::{
    ExternalCommandTtsProvider, LocalFallbackTtsProvider, play_audio_bytes_blocking,
};
pub use inbox::{
    DEFAULT_HEARTBEAT_MAX_AGE_SECS, DesktopHeartbeat, MAX_INBOX_FILE_BYTES,
    MAX_INBOX_MESSAGE_BYTES, SparkyInboxEntry, SparkyInboxStore, SparkyPriority,
    default_heartbeat_path, default_inbox_path,
};
pub use local_pack::{
    DEFAULT_LOCAL_VOICE_ID, KokoroLocalTtsProvider, KokoroPaths, LocalVoicePackProgress,
    LocalVoicePackStatus, PiperPaths, WhisperPaths, curated_local_kokoro_voices,
    default_voice_pack_dir, inspect_local_voice_pack, install_local_voice_pack,
    install_piper_voice, installed_piper_voice_ids, kokoro_speaker_id, resolve_kokoro_paths,
    resolve_piper_paths, resolve_whisper_paths,
};
pub use stt::{
    MAX_STT_AUDIO_BYTES, SpeechToTextEngine, SttProviderKind, SttResult, validate_wav_bytes,
};

pub const DEFAULT_NEURAL_VOICE_ID: &str = DEFAULT_LOCAL_VOICE_ID;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum VoiceError {
    #[error("empty text after speech cleaning")]
    EmptyInput,
    #[error("voice synthesis failed via {provider}: {message}")]
    SynthesisFailed {
        provider: &'static str,
        message: String,
    },
    #[error("voice transcription failed via {provider}: {message}")]
    TranscriptionFailed {
        provider: &'static str,
        message: String,
    },
    #[error("voice network error: {0}")]
    Network(String),
    #[error("voice I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("voice serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("audio playback failed: {0}")]
    Playback(String),
    #[error("invalid inbox entry: {0}")]
    InvalidEntry(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum AudioFormat {
    Mp3,
    Wav,
}

impl AudioFormat {
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Mp3 => "audio/mpeg",
            Self::Wav => "audio/wav",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum VoiceProviderKind {
    KokoroLocal,
    EdgeNeural,
    LocalFallback,
    ExternalCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceDescriptor {
    pub id: String,
    pub name: String,
    pub locale: String,
    pub gender: String,
    pub style: String,
    pub provider: VoiceProviderKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceSynthesisRequest {
    pub text: String,
    pub voice_id: String,
    pub rate_percent: i16,
}

impl VoiceSynthesisRequest {
    pub fn new(text: impl Into<String>, voice_id: impl Into<String>, rate_percent: i16) -> Self {
        Self {
            text: text.into(),
            voice_id: voice_id.into(),
            rate_percent: rate_percent.clamp(-50, 100),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceSynthesisOutput {
    pub audio_bytes: Vec<u8>,
    pub format: AudioFormat,
    pub provider_used: VoiceProviderKind,
    pub cleaned_text: String,
}

#[async_trait]
pub trait TtsProvider: Send + Sync + fmt::Debug {
    fn kind(&self) -> VoiceProviderKind;
    fn name(&self) -> &'static str;
    async fn synthesize(
        &self,
        request: &VoiceSynthesisRequest,
    ) -> Result<VoiceSynthesisOutput, VoiceError>;
}

pub fn curated_neural_voices() -> Vec<VoiceDescriptor> {
    curated_local_kokoro_voices()
}

#[derive(Debug, Default)]
pub struct VoiceEngine {
    primary: KokoroLocalTtsProvider,
    external: Option<ExternalCommandTtsProvider>,
}

impl VoiceEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_external_provider(mut self, provider: ExternalCommandTtsProvider) -> Self {
        self.external = Some(provider);
        self
    }

    pub async fn synthesize(
        &self,
        raw_text: &str,
        voice_id: Option<&str>,
        rate_percent: i16,
    ) -> Result<VoiceSynthesisOutput, VoiceError> {
        let cleaned = clean_for_speech(raw_text);
        if cleaned.is_empty() {
            return Err(VoiceError::EmptyInput);
        }
        let chosen_voice = voice_id
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(DEFAULT_NEURAL_VOICE_ID);
        let req = VoiceSynthesisRequest::new(cleaned, chosen_voice, rate_percent);

        match self.primary.synthesize(&req).await {
            Ok(output) => Ok(output),
            Err(primary_err) => {
                if let Some(ext) = &self.external
                    && let Ok(output) = ext.synthesize(&req).await
                {
                    return Ok(output);
                }
                Err(primary_err)
            }
        }
    }
}
