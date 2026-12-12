#![forbid(unsafe_code)]

pub mod auth;
pub mod compaction;
pub mod error;
pub mod provider;
pub mod session;
pub mod skill;
pub mod tool;
pub mod truncation;

pub use auth::{
    AuthOverrides, AuthResolver, CredentialStore, DeviceCodeResponse, OAuthConfig, OAuthFlow,
    PkceChallenge, ResolvedCredential, StoredToken,
};
pub use compaction::{CompactionResult, ContextCompactor};
pub use error::CoreError;
pub use provider::{
    AnthropicProvider, ChatMessage, CompletionRequest, LlmProvider, MessageRole, MockProvider,
    OpenAiCompatibleProvider, OpenAiProvider, ProviderEventStream, StreamEvent, TokenUsage,
    ToolCallRequest, ToolSpec,
};
pub use session::{JsonlSessionStore, SessionRecord};
pub use skill::{Skill, SkillLoader, WorkspaceRules};
pub use tool::{Tool, ToolContext, ToolRegistry};
pub use truncation::{TruncatedOutput, truncate_head_tail};
