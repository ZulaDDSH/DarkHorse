use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_BROWSER_TABS: usize = 32;

pub const MAX_TITLE_BYTES: usize = 512;

pub const MAX_URL_BYTES: usize = 8 * 1024;

pub const MAX_PERSIST_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrowserViewportBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum BrowserError {
    #[error("browser URL cannot be empty")]
    EmptyUrl,

    #[error("browser URL exceeds maximum length of {max_bytes} bytes")]
    UrlTooLong { max_bytes: usize },

    #[error("invalid URL `{url}`: {reason}")]
    InvalidUrl { url: String, reason: String },

    #[error("refusing to open `{scheme}` URL; only http:// and https:// are allowed")]
    UnsupportedScheme { scheme: String },

    #[error("browser tab limit reached ({max_tabs} max tabs)")]
    TabLimitReached { max_tabs: usize },

    #[error("browser tab `{id}` not found")]
    TabNotFound { id: String },

    #[error("failed to persist browser tabs to `{path}`: {source}")]
    PersistenceIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to serialize browser tabs for `{path}`: {source}")]
    PersistenceJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("child webview `{label}` for tab `{tab_id}` is unavailable")]
    WebviewUnavailable { tab_id: String, label: String },

    #[error("failed to create browser webview `{label}`: {reason}")]
    WebviewCreationFailed { label: String, reason: String },

    #[error("failed to navigate browser webview `{label}`: {reason}")]
    WebviewNavigationFailed { label: String, reason: String },

    #[error("native audio mute failed on {platform} for webview `{label}`: {reason}")]
    NativeMuteFailed {
        label: String,
        platform: &'static str,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTab {
    pub id: String,
    pub title: String,
    pub url: String,
    pub is_muted: bool,
    pub is_playing_audio: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTabList {
    pub tabs: Vec<BrowserTab>,
    pub active_tab_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedBrowserState {
    pub tabs: Vec<BrowserTab>,
    pub active_tab_id: Option<String>,
}
