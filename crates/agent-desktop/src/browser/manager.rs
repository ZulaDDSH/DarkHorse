use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::RwLock;

use crate::browser::persistence::{
    PERSISTENCE_FILENAME, PersistedBrowserState, is_host_like, load_persisted_state, resolve_title,
    save_persisted_state, validate_http_url,
};

pub const MAX_BROWSER_TABS: usize = 32;

pub const MAX_TITLE_BYTES: usize = 512;

pub(crate) const WEBVIEW_LABEL_PREFIX: &str = "darkhorse-browser-";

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

#[derive(Debug, Clone, Default)]
pub struct BrowserTabManager {
    state: Arc<RwLock<PersistedBrowserState>>,
    storage_path: Option<PathBuf>,
}

impl BrowserTabManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn default_storage_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("com", "darkhorse", "DarkHorseStudio")
            .map(|dirs| dirs.config_dir().join(PERSISTENCE_FILENAME))
    }

    pub fn with_storage_path(path: PathBuf) -> Self {
        let loaded = load_persisted_state(&path);
        Self {
            state: Arc::new(RwLock::new(loaded)),
            storage_path: Some(path),
        }
    }

    pub fn with_default_storage() -> Self {
        match Self::default_storage_path() {
            Some(path) => Self::with_storage_path(path),
            None => Self::new(),
        }
    }

    pub fn webview_label(tab_id: &str) -> String {
        format!("{WEBVIEW_LABEL_PREFIX}{tab_id}")
    }

    pub async fn get_tab(&self, id: &str) -> Result<BrowserTab, BrowserError> {
        self.state
            .read()
            .await
            .tabs
            .iter()
            .find(|tab| tab.id == id)
            .cloned()
            .ok_or_else(|| BrowserError::TabNotFound { id: id.to_owned() })
    }

    pub async fn open_tab(
        &self,
        url: &str,
        title: Option<&str>,
    ) -> Result<BrowserTab, BrowserError> {
        let parsed = validate_http_url(url)?;
        let normalized_url = parsed.to_string();
        let resolved_title = resolve_title(title, &parsed);

        let snapshot = {
            let mut state = self.state.write().await;
            if state.tabs.len() >= MAX_BROWSER_TABS {
                return Err(BrowserError::TabLimitReached {
                    max_tabs: MAX_BROWSER_TABS,
                });
            }

            let tab = BrowserTab {
                id: format!("tab-{}", uuid::Uuid::new_v4()),
                title: resolved_title,
                url: normalized_url,
                is_muted: false,
                is_playing_audio: false,
            };
            state.active_tab_id = Some(tab.id.clone());
            state.tabs.push(tab.clone());
            (tab, state.clone())
        };

        self.persist_if_configured(&snapshot.1)?;
        Ok(snapshot.0)
    }

    pub async fn close_tab(&self, id: &str) -> Result<BrowserTab, BrowserError> {
        let snapshot = {
            let mut state = self.state.write().await;
            let Some(pos) = state.tabs.iter().position(|tab| tab.id == id) else {
                return Err(BrowserError::TabNotFound { id: id.to_owned() });
            };
            let removed = state.tabs.remove(pos);
            if state.active_tab_id.as_deref() == Some(id) {
                state.active_tab_id = state
                    .tabs
                    .get(pos)
                    .or_else(|| state.tabs.last())
                    .map(|tab| tab.id.clone());
            }
            (removed, state.clone())
        };

        self.persist_if_configured(&snapshot.1)?;
        Ok(snapshot.0)
    }

    pub async fn focus_tab(&self, id: &str) -> Result<BrowserTab, BrowserError> {
        let snapshot = {
            let mut state = self.state.write().await;
            let Some(tab) = state.tabs.iter().find(|tab| tab.id == id).cloned() else {
                return Err(BrowserError::TabNotFound { id: id.to_owned() });
            };
            state.active_tab_id = Some(tab.id.clone());
            (tab, state.clone())
        };

        self.persist_if_configured(&snapshot.1)?;
        Ok(snapshot.0)
    }

    pub async fn navigate_tab(&self, id: &str, url: &str) -> Result<BrowserTab, BrowserError> {
        let parsed = validate_http_url(url)?;
        let normalized_url = parsed.to_string();

        let snapshot = {
            let mut state = self.state.write().await;
            let Some(tab) = state.tabs.iter_mut().find(|tab| tab.id == id) else {
                return Err(BrowserError::TabNotFound { id: id.to_owned() });
            };
            tab.url = normalized_url;
            if tab.title.trim().is_empty() || is_host_like(&tab.title) {
                tab.title = resolve_title(None, &parsed);
            }
            let updated = tab.clone();
            (updated, state.clone())
        };

        self.persist_if_configured(&snapshot.1)?;
        Ok(snapshot.0)
    }

    pub async fn set_muted(&self, id: &str, muted: bool) -> Result<BrowserTab, BrowserError> {
        let snapshot = {
            let mut state = self.state.write().await;
            let Some(tab) = state.tabs.iter_mut().find(|tab| tab.id == id) else {
                return Err(BrowserError::TabNotFound { id: id.to_owned() });
            };
            tab.is_muted = muted;
            let updated = tab.clone();
            (updated, state.clone())
        };

        self.persist_if_configured(&snapshot.1)?;
        Ok(snapshot.0)
    }

    pub async fn set_playing_audio(
        &self,
        id: &str,
        playing: bool,
    ) -> Result<BrowserTab, BrowserError> {
        let mut state = self.state.write().await;
        let Some(tab) = state.tabs.iter_mut().find(|tab| tab.id == id) else {
            return Err(BrowserError::TabNotFound { id: id.to_owned() });
        };
        tab.is_playing_audio = playing;
        Ok(tab.clone())
    }

    pub async fn list_tabs(&self) -> Vec<BrowserTab> {
        self.state.read().await.tabs.clone()
    }

    pub async fn list_tab_state(&self) -> BrowserTabList {
        let state = self.state.read().await;
        BrowserTabList {
            tabs: state.tabs.clone(),
            active_tab_id: state.active_tab_id.clone(),
        }
    }

    pub async fn active_tab_id(&self) -> Option<String> {
        self.state.read().await.active_tab_id.clone()
    }

    fn persist_if_configured(&self, state: &PersistedBrowserState) -> Result<(), BrowserError> {
        let Some(path) = self.storage_path.as_deref() else {
            return Ok(());
        };
        save_persisted_state(path, state)
    }
}

#[cfg(test)]
mod tests {
    use crate::browser::manager::{BrowserError, BrowserTabManager, MAX_BROWSER_TABS};
    use crate::browser::persistence::MAX_URL_BYTES;

    #[tokio::test]
    async fn open_focus_navigate_mute_and_close_tabs() -> Result<(), BrowserError> {
        let mgr = BrowserTabManager::new();

        let tab1 = mgr
            .open_tab("https://example.com/docs", Some("Example Docs"))
            .await?;
        assert_eq!(tab1.title, "Example Docs");
        assert_eq!(tab1.url, "https://example.com/docs");
        assert!(!tab1.is_muted);
        assert!(!tab1.is_playing_audio);
        assert_eq!(mgr.active_tab_id().await.as_deref(), Some(tab1.id.as_str()));

        let tab2 = mgr.open_tab("https://rust-lang.org", None).await?;
        assert_eq!(tab2.title, "rust-lang.org");
        assert_eq!(mgr.list_tabs().await.len(), 2);

        let muted = mgr.set_muted(&tab1.id, true).await?;
        assert!(muted.is_muted);

        let playing = mgr.set_playing_audio(&tab1.id, true).await?;
        assert!(playing.is_playing_audio);

        let navigated = mgr.navigate_tab(&tab2.id, "https://docs.rs/tauri").await?;
        assert_eq!(navigated.url, "https://docs.rs/tauri");
        assert_eq!(navigated.title, "docs.rs");

        let focused = mgr.focus_tab(&tab1.id).await?;
        assert_eq!(focused.id, tab1.id);
        assert_eq!(mgr.active_tab_id().await.as_deref(), Some(tab1.id.as_str()));

        let closed = mgr.close_tab(&tab1.id).await?;
        assert_eq!(closed.id, tab1.id);
        assert_eq!(mgr.list_tabs().await.len(), 1);
        assert_eq!(mgr.active_tab_id().await.as_deref(), Some(tab2.id.as_str()));
        Ok(())
    }

    #[tokio::test]
    async fn mute_state_transitions_and_missing_tab_error() -> Result<(), BrowserError> {
        let mgr = BrowserTabManager::new();
        let tab = mgr.open_tab("https://example.com", None).await?;
        assert!(!tab.is_muted);

        let muted = mgr.set_muted(&tab.id, true).await?;
        assert!(muted.is_muted);
        assert!(mgr.get_tab(&tab.id).await?.is_muted);

        let unmuted = mgr.set_muted(&tab.id, false).await?;
        assert!(!unmuted.is_muted);
        assert!(!mgr.get_tab(&tab.id).await?.is_muted);

        let missing = mgr.set_muted("tab-nonexistent", true).await;
        assert!(matches!(missing, Err(BrowserError::TabNotFound { .. })));
        Ok(())
    }

    #[tokio::test]
    async fn rejects_non_http_and_oversized_urls() {
        let mgr = BrowserTabManager::new();
        assert!(matches!(
            mgr.open_tab("javascript:alert(1)", None).await,
            Err(BrowserError::UnsupportedScheme { .. })
        ));
        assert!(matches!(
            mgr.open_tab("file:///etc/passwd", None).await,
            Err(BrowserError::UnsupportedScheme { .. })
        ));
        assert!(matches!(
            mgr.open_tab("   ", None).await,
            Err(BrowserError::EmptyUrl)
        ));

        let huge = format!("https://example.com/{}", "a".repeat(MAX_URL_BYTES));
        assert!(matches!(
            mgr.open_tab(&huge, None).await,
            Err(BrowserError::UrlTooLong { .. })
        ));
    }

    #[tokio::test]
    async fn enforces_max_browser_tabs_bound() -> Result<(), BrowserError> {
        let mgr = BrowserTabManager::new();
        for idx in 0..MAX_BROWSER_TABS {
            mgr.open_tab(&format!("https://example.com/{idx}"), None)
                .await?;
        }
        let res = mgr.open_tab("https://example.com/overflow", None).await;
        assert!(matches!(res, Err(BrowserError::TabLimitReached { .. })));
        Ok(())
    }
}
