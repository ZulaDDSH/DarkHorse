#![forbid(unsafe_code)]

pub mod auth;
pub mod board;
pub mod budget;
pub mod codec;
pub mod compaction;
pub mod error;
pub mod hierarchy;
pub mod hooks;
pub mod memory;
pub mod plugins;
pub mod profile;
pub mod provider;
pub mod scheduler;
pub mod session;
pub mod skill;
pub mod tool;
pub mod truncation;
pub mod voice;

pub use auth::{
    AuthOverrides, AuthResolver, CredentialFile, CredentialStore, DeviceCodeResponse, OAuthConfig,
    OAuthFlow, PkceChallenge, ResolvedCredential, StoredAccount, StoredOAuthClient, StoredToken,
};
pub use board::{BoardStore, DEFAULT_BOARD_PROJECT_ID};
pub use budget::{
    BudgetCallReservation, BudgetRecordOutcome, ProviderBudgetStore, estimate_model_cost_micro_usd,
    infer_provider_budget_key, normalize_provider_key,
};
pub use codec::{read_message_async, write_message_async};
pub use compaction::{
    CompactionResult, ContextCompactor, clamp_compact_to_window, clamp_compact_tokens,
    default_compact_tokens, model_max_context_tokens,
};
pub use error::CoreError;
pub use hierarchy::{
    HierarchyStore, MAX_LIST_LIMIT, SessionRunLock, ThreadRecord, lock_session_for_planning,
};
pub use hooks::{
    HooksConfigFile, load_effective_hooks, load_hooks_toml, matches_hook, parse_hooks_toml_str,
    save_hooks_toml,
};
pub use memory::{
    DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_LIST_LIMIT, DEFAULT_MAX_PINNED_BLOCK_BYTES,
    DEFAULT_MAX_SEARCH_RESULTS, DEFAULT_MAX_SNIPPET_BYTES, MAX_MEMORY_FILES, MemoryError,
    MemoryReadRecord, MemoryStore, SaveMemoryRequest, default_global_memory_dir,
    extract_commitments, project_memory_dir,
};
pub use plugins::{
    DEFAULT_REGISTRY_URL, DiscoveredPlugin, GitRegistry, PluginError, PluginStore,
    default_darkhorse_dir, parse_manifest, parse_manifest_catalog, validate_manifest_catalog,
    validate_relative_plugin_path, validate_supported_kind,
};
pub use profile::{
    DEFAULT_PROFILE_NAME, ProfileBudgetStore, ProfileConfig, ProfileManager, ProfilePaths,
    validate_profile_name,
};
pub use provider::{
    AnthropicProvider, ChatMessage, CliProvider, CompletionRequest, LlmProvider, MessageRole,
    MockProvider, OpenAiCompatibleProvider, OpenAiProvider, ProviderEventStream, StreamEvent,
    TokenUsage, ToolCallRequest, ToolSpec, is_truncated_stop,
};
pub use scheduler::{CronSchedule, ScheduleStore};
pub use session::{CheckpointStore, JsonlSessionStore, RewindOutcome, SessionRecord};
pub use skill::{Skill, SkillLoader, WorkspaceRules};
pub use tool::{Tool, ToolContext, ToolRegistry};
pub use truncation::{
    DEFAULT_RING_BUFFER_BYTES, OutputRingBuffer, TruncatedOutput, collapse_ansi_and_spinners,
    truncate_head_tail,
};
pub use voice::{
    AudioFormat, DEFAULT_HEARTBEAT_MAX_AGE_SECS, DEFAULT_LOCAL_VOICE_ID, DEFAULT_NEURAL_VOICE_ID,
    DesktopHeartbeat, EdgeNeuralTtsProvider, ExternalCommandTtsProvider, KokoroLocalTtsProvider,
    KokoroPaths, LocalFallbackTtsProvider, LocalVoicePackProgress, LocalVoicePackStatus,
    MAX_INBOX_FILE_BYTES, MAX_INBOX_MESSAGE_BYTES, MAX_STT_AUDIO_BYTES, PiperPaths,
    SparkyInboxEntry, SparkyInboxStore, SparkyPriority, SpeechToTextEngine, SttProviderKind,
    SttResult, TtsProvider, VoiceDescriptor, VoiceEngine, VoiceError, VoiceProviderKind,
    VoiceSynthesisOutput, VoiceSynthesisRequest, WhisperPaths, clean_for_speech,
    curated_local_kokoro_voices, curated_neural_voices, default_heartbeat_path, default_inbox_path,
    default_voice_pack_dir, inspect_local_voice_pack, install_local_voice_pack,
    install_piper_voice, installed_piper_voice_ids, kokoro_speaker_id, play_audio_bytes_blocking,
    resolve_kokoro_paths, resolve_piper_paths, resolve_whisper_paths, split_sentences,
    validate_wav_bytes,
};
