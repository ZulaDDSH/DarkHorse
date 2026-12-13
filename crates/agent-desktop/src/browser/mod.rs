use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl, WebviewWindowBuilder,
};
use thiserror::Error;
use tokio::sync::RwLock;
use tracing::warn;

pub const MAX_BROWSER_TABS: usize = 32;

pub const MAX_LIVE_WEBVIEWS: usize = 2;

pub const DEFAULT_IDLE_SUSPEND_SECS: u64 = 300;

pub const MAX_URL_BYTES: usize = 8 * 1024;

pub const MAX_TITLE_BYTES: usize = 512;

const WEBVIEW_LABEL_PREFIX: &str = "darkhorse-browser-";

const PERSISTENCE_FILENAME: &str = "browser-tabs.json";

pub const MAX_PERSIST_BYTES: u64 = 256 * 1024;

static UNIQUE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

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

pub const MEDIA_HOOK_INIT_SCRIPT: &str = r#"(function() {
  if (window.__DARKHORSE_MEDIA_HOOKED__) return;
  window.__DARKHORSE_MEDIA_HOOKED__ = true;
  window.__DARKHORSE_MUTED__ = Boolean(window.__DARKHORSE_MUTED__);
  const contexts = new Set();
  const suspendedByHook = new Set();
  let observer = null;
  let observerTimer = null;

  async function suspendCtx(ctx) {
    if (typeof ctx.suspend !== "function") return;
    try {
      await ctx.suspend();
      suspendedByHook.add(ctx);
    } catch (_) {}
  }

  async function resumeCtx(ctx) {
    if (typeof ctx.resume !== "function") return;
    try {
      await ctx.resume();
      suspendedByHook.delete(ctx);
    } catch (_) {}
  }

  function wrapAudioContext(name) {
    const Orig = window[name];
    if (typeof Orig !== "function") return;
    const Wrapped = function(...args) {
      const ctx = new Orig(...args);
      contexts.add(ctx);
      if (window.__DARKHORSE_MUTED__) {
        suspendCtx(ctx);
      }
      return ctx;
    };
    Wrapped.prototype = Orig.prototype;
    try {
      Object.defineProperty(Wrapped, "prototype", { value: Orig.prototype });
    } catch (_) {}
    try {
      Object.defineProperty(window, name, { value: Wrapped, configurable: true, writable: true });
    } catch (_) {}
  }

  wrapAudioContext("AudioContext");
  wrapAudioContext("webkitAudioContext");

  function muteElement(el) {
    try {
      el.muted = true;
    } catch (_) {}
  }

  function applyMediaMute(muted) {
    document.querySelectorAll("audio, video").forEach((el) => {
      try {
        el.muted = muted;
      } catch (_) {}
    });
    contexts.forEach((ctx) => {
      if (muted) {
        suspendCtx(ctx);
      } else if (suspendedByHook.has(ctx)) {
        resumeCtx(ctx);
      }
    });
  }

  window.__darkhorseSetMuted = function(muted) {
    window.__DARKHORSE_MUTED__ = Boolean(muted);
    applyMediaMute(window.__DARKHORSE_MUTED__);
  };

  function isMediaNode(node) {
    return node.nodeType === 1 && (node.tagName === "AUDIO" || node.tagName === "VIDEO");
  }

  function muteAddedNodes(node) {
    if (isMediaNode(node)) {
      muteElement(node);
      return;
    }
    if (node.querySelectorAll) {
      node.querySelectorAll("audio, video").forEach(muteElement);
    }
  }

  function handleMutations(records) {
    if (!window.__DARKHORSE_MUTED__) return;
    for (const record of records) {
      record.addedNodes.forEach(muteAddedNodes);
    }
  }

  function startObserving() {
    if (observer || !document.documentElement) return;
    observer = new MutationObserver(handleMutations);
    observer.observe(document.documentElement, { childList: true, subtree: true });
    if (window.__DARKHORSE_MUTED__) {
      applyMediaMute(true);
    }
  }

  function scheduleObserving() {
    if (observer || observerTimer !== null) return;
    observerTimer = window.setTimeout(() => {
      observerTimer = null;
      startObserving();
      if (!observer) scheduleObserving();
    }, 50);
  }

  if (document.documentElement) {
    startObserving();
  } else {
    window.addEventListener("DOMContentLoaded", startObserving, { once: true });
    scheduleObserving();
  }
})();"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTab {
    pub id: String,
    pub title: String,
    pub url: String,
    pub is_muted: bool,
    pub is_playing_audio: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedBrowserState {
    pub tabs: Vec<BrowserTab>,
    pub active_tab_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTabList {
    pub tabs: Vec<BrowserTab>,
    pub active_tab_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct BrowserTabManager {
    state: Arc<RwLock<PersistedBrowserState>>,
    last_active: Arc<RwLock<std::collections::HashMap<String, std::time::Instant>>>,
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
        let now = std::time::Instant::now();
        let last_active = loaded
            .tabs
            .iter()
            .map(|tab| (tab.id.clone(), now))
            .collect();
        Self {
            state: Arc::new(RwLock::new(loaded)),
            last_active: Arc::new(RwLock::new(last_active)),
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

        self.touch_tab(&snapshot.0.id).await;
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

        self.last_active.write().await.remove(id);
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

        self.touch_tab(id).await;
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

    pub async fn idle_tab_ids(&self, max_idle: std::time::Duration) -> Vec<String> {
        let (tabs, active_id) = {
            let state = self.state.read().await;
            (state.tabs.clone(), state.active_tab_id.clone())
        };
        if tabs.is_empty() {
            return Vec::new();
        }
        let timestamps = self.last_active.read().await;
        tabs.into_iter()
            .filter(|tab| active_id.as_deref() != Some(tab.id.as_str()))
            .filter(|tab| {
                timestamps
                    .get(&tab.id)
                    .is_some_and(|seen| seen.elapsed() >= max_idle)
            })
            .map(|tab| tab.id)
            .collect()
    }

    async fn touch_tab(&self, id: &str) {
        self.last_active
            .write()
            .await
            .insert(id.to_owned(), std::time::Instant::now());
    }

    fn persist_if_configured(&self, state: &PersistedBrowserState) -> Result<(), BrowserError> {
        let Some(path) = self.storage_path.as_deref() else {
            return Ok(());
        };
        save_persisted_state(path, state)
    }
}

fn load_persisted_state(path: &Path) -> PersistedBrowserState {
    let raw = match std::fs::File::open(path).and_then(|mut file| {
        let mut buf = String::new();
        file.by_ref()
            .take(MAX_PERSIST_BYTES + 1)
            .read_to_string(&mut buf)?;
        if (buf.len() as u64) > MAX_PERSIST_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("persisted browser tabs exceed {MAX_PERSIST_BYTES} bytes"),
            ));
        }
        Ok(buf)
    }) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return PersistedBrowserState::default();
        }
        Err(err) => {
            warn!(path = %path.display(), error = %err, "failed to read persisted browser tabs");
            return PersistedBrowserState::default();
        }
    };

    let parsed: PersistedBrowserState = match serde_json::from_str(&raw) {
        Ok(state) => state,
        Err(err) => {
            warn!(path = %path.display(), error = %err, "failed to parse persisted browser tabs");
            return PersistedBrowserState::default();
        }
    };

    let mut sanitized_tabs = Vec::new();
    for mut tab in parsed.tabs.into_iter().take(MAX_BROWSER_TABS) {
        let Ok(valid_url) = validate_http_url(&tab.url) else {
            continue;
        };
        if tab.id.trim().is_empty() {
            tab.id = format!("tab-{}", uuid::Uuid::new_v4());
        }
        tab.url = valid_url.to_string();
        tab.title = resolve_title(Some(&tab.title), &valid_url);
        tab.is_playing_audio = false;
        sanitized_tabs.push(tab);
    }

    let active_tab_id = parsed
        .active_tab_id
        .filter(|id| sanitized_tabs.iter().any(|tab| &tab.id == id))
        .or_else(|| sanitized_tabs.first().map(|tab| tab.id.clone()));

    PersistedBrowserState {
        tabs: sanitized_tabs,
        active_tab_id,
    }
}

fn save_persisted_state(path: &Path, state: &PersistedBrowserState) -> Result<(), BrowserError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| BrowserError::PersistenceIo {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let payload =
        serde_json::to_string_pretty(state).map_err(|source| BrowserError::PersistenceJson {
            path: path.to_path_buf(),
            source,
        })?;

    let tmp_path = {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let counter = UNIQUE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file_name = format!(".browser-tabs.{}.{stamp}.{counter}.tmp", std::process::id());
        match path.parent() {
            Some(parent) => parent.join(file_name),
            None => PathBuf::from(file_name),
        }
    };
    if let Err(source) = std::fs::write(&tmp_path, payload) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(BrowserError::PersistenceIo {
            path: tmp_path.clone(),
            source,
        });
    }
    match std::fs::rename(&tmp_path, path) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            if std::fs::copy(&tmp_path, path).is_ok() {
                let _ = std::fs::remove_file(&tmp_path);
                Ok(())
            } else {
                let _ = std::fs::remove_file(&tmp_path);
                Err(BrowserError::PersistenceIo {
                    path: path.to_path_buf(),
                    source: rename_err,
                })
            }
        }
    }
}

pub fn validate_http_url(raw: &str) -> Result<Url, BrowserError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(BrowserError::EmptyUrl);
    }
    if trimmed.len() > MAX_URL_BYTES {
        return Err(BrowserError::UrlTooLong {
            max_bytes: MAX_URL_BYTES,
        });
    }
    let parsed = Url::parse(trimmed).map_err(|err| BrowserError::InvalidUrl {
        url: trimmed.to_owned(),
        reason: err.to_string(),
    })?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        scheme => Err(BrowserError::UnsupportedScheme {
            scheme: scheme.to_owned(),
        }),
    }
}

pub fn build_mute_script(muted: bool) -> String {
    let flag = if muted { "true" } else { "false" };
    format!(
        "(function(){{window.__DARKHORSE_MUTED__={flag};if(typeof window.__darkhorseSetMuted==='function'){{window.__darkhorseSetMuted({flag});}}else{{document.querySelectorAll('audio,video').forEach(function(el){{try{{el.muted={flag};}}catch(_){{}}}});}}}})();"
    )
}

pub fn open_webview(app: &AppHandle, tab: &BrowserTab) -> Result<(), BrowserError> {
    open_webview_at(app, tab, None)
}

pub fn open_webview_at(
    app: &AppHandle,
    tab: &BrowserTab,
    bounds: Option<BrowserViewportBounds>,
) -> Result<(), BrowserError> {
    let label = BrowserTabManager::webview_label(&tab.id);
    if app.get_webview_window(&label).is_some() {
        if let Some(bounds) = bounds {
            dock_webview(app, &tab.id, bounds)?;
        }
        return Ok(());
    }
    let parsed = validate_http_url(&tab.url)?;
    let (width, height) = bounds
        .filter(|b| b.width > 0.0 && b.height > 0.0)
        .map_or((1100.0, 760.0), |b| (b.width, b.height));
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(parsed))
        .title(&tab.title)
        .inner_size(width, height)
        .initialization_script(MEDIA_HOOK_INIT_SCRIPT)
        .visible(false);
    if let Some(b) = bounds.filter(|b| b.width > 0.0 && b.height > 0.0) {
        builder = builder.position(b.x, b.y);
    }
    builder
        .build()
        .map_err(|err| BrowserError::WebviewCreationFailed {
            label: label.clone(),
            reason: err.to_string(),
        })?;

    if tab.is_muted {
        apply_webview_mute(app, &tab.id, true)?;
    }
    if let Some(bounds) = bounds {
        dock_webview(app, &tab.id, bounds)?;
    }
    Ok(())
}

pub fn ensure_webview(app: &AppHandle, tab: &BrowserTab) -> Result<(), BrowserError> {
    ensure_webview_at(app, tab, None)
}

pub fn ensure_webview_at(
    app: &AppHandle,
    tab: &BrowserTab,
    bounds: Option<BrowserViewportBounds>,
) -> Result<(), BrowserError> {
    open_webview_at(app, tab, bounds)
}

pub fn enforce_live_webview_cap(app: &AppHandle, keep_tab_ids: &[String]) {
    let mut live_browser_labels: Vec<String> = app
        .webview_windows()
        .keys()
        .filter(|label| label.starts_with(WEBVIEW_LABEL_PREFIX))
        .cloned()
        .collect();
    if live_browser_labels.len() <= MAX_LIVE_WEBVIEWS {
        return;
    }
    let keep_labels: std::collections::HashSet<String> = keep_tab_ids
        .iter()
        .take(MAX_LIVE_WEBVIEWS)
        .map(|id| BrowserTabManager::webview_label(id))
        .collect();
    live_browser_labels.sort();
    let mut remaining = live_browser_labels.len();
    for label in live_browser_labels {
        if remaining <= MAX_LIVE_WEBVIEWS {
            break;
        }
        if keep_labels.contains(&label) {
            continue;
        }
        if let Some(win) = app.get_webview_window(&label)
            && let Err(err) = win.close()
        {
            warn!(label = %label, error = %err, "failed to suspend excess browser webview");
        }
        remaining = remaining.saturating_sub(1);
    }
}

pub async fn suspend_idle_webviews(
    app: &AppHandle,
    manager: &BrowserTabManager,
    max_idle: std::time::Duration,
) -> usize {
    let idle_ids = manager.idle_tab_ids(max_idle).await;
    let mut suspended = 0usize;
    for tab_id in idle_ids {
        let label = BrowserTabManager::webview_label(&tab_id);
        if let Some(win) = app.get_webview_window(&label) {
            if let Err(err) = win.close() {
                warn!(label = %label, error = %err, "failed to suspend idle browser webview");
            } else {
                suspended = suspended.saturating_add(1);
            }
        }
    }
    suspended
}

pub fn dock_webview(
    app: &AppHandle,
    tab_id: &str,
    bounds: BrowserViewportBounds,
) -> Result<(), BrowserError> {
    enforce_live_webview_cap(app, &[tab_id.to_owned()]);
    let label = BrowserTabManager::webview_label(tab_id);
    let Some(win) = app.get_webview_window(&label) else {
        return Err(BrowserError::WebviewUnavailable {
            tab_id: tab_id.to_owned(),
            label,
        });
    };
    if bounds.width <= 0.0 || bounds.height <= 0.0 {
        return Err(BrowserError::WebviewCreationFailed {
            label,
            reason: "viewport bounds must have positive width/height".to_owned(),
        });
    }
    let (ox, oy) = app
        .get_webview_window("main")
        .and_then(|main| main.outer_position().ok())
        .map_or((0.0, 0.0), |p| (f64::from(p.x), f64::from(p.y)));
    let scale = app
        .get_webview_window("main")
        .and_then(|main| main.scale_factor().ok())
        .unwrap_or(1.0);
    let _ = win.set_position(LogicalPosition::new(
        bounds.x + ox / scale.max(f64::EPSILON),
        bounds.y + oy / scale.max(f64::EPSILON),
    ));
    let _ = win.set_size(LogicalSize::new(bounds.width, bounds.height));
    if let Err(err) = win.show() {
        warn!(label = %label, error = %err, "failed to show docked browser webview");
    }
    Ok(())
}

pub fn hide_webview(app: &AppHandle, tab_id: &str) {
    let label = BrowserTabManager::webview_label(tab_id);
    if let Some(win) = app.get_webview_window(&label)
        && let Err(err) = win.hide()
    {
        warn!(label = %label, error = %err, "failed to hide browser webview");
    }
}

pub fn reload_webview(app: &AppHandle, tab_id: &str) -> Result<(), BrowserError> {
    let label = BrowserTabManager::webview_label(tab_id);
    let Some(win) = app.get_webview_window(&label) else {
        return Err(BrowserError::WebviewUnavailable {
            tab_id: tab_id.to_owned(),
            label,
        });
    };
    win.reload()
        .map_err(|err| BrowserError::WebviewNavigationFailed {
            label: label.clone(),
            reason: err.to_string(),
        })
}

pub fn close_webview(app: &AppHandle, tab_id: &str) {
    let label = BrowserTabManager::webview_label(tab_id);
    if let Some(win) = app.get_webview_window(&label)
        && let Err(err) = win.close()
    {
        warn!(label = %label, error = %err, "failed to close browser webview");
    }
}

pub fn focus_webview(app: &AppHandle, tab_id: &str) {
    let label = BrowserTabManager::webview_label(tab_id);
    if let Some(win) = app.get_webview_window(&label) {
        if let Err(err) = win.show() {
            warn!(label = %label, error = %err, "failed to show browser webview");
        }
        if let Err(err) = win.set_focus() {
            warn!(label = %label, error = %err, "failed to focus browser webview");
        }
    }
}

pub fn navigate_webview(app: &AppHandle, tab: &BrowserTab) -> Result<(), BrowserError> {
    let label = BrowserTabManager::webview_label(&tab.id);
    let Some(win) = app.get_webview_window(&label) else {
        return Err(BrowserError::WebviewUnavailable {
            tab_id: tab.id.clone(),
            label,
        });
    };
    let parsed = validate_http_url(&tab.url)?;
    win.navigate(parsed)
        .map_err(|err| BrowserError::WebviewNavigationFailed {
            label: label.clone(),
            reason: err.to_string(),
        })?;
    if tab.is_muted {
        apply_webview_mute(app, &tab.id, true)?;
    }
    Ok(())
}

pub fn apply_webview_mute(app: &AppHandle, tab_id: &str, muted: bool) -> Result<(), BrowserError> {
    let label = BrowserTabManager::webview_label(tab_id);
    let Some(win) = app.get_webview_window(&label) else {
        return Err(BrowserError::WebviewUnavailable {
            tab_id: tab_id.to_owned(),
            label,
        });
    };

    #[cfg(target_os = "linux")]
    {
        win.with_webview(move |webview| {
            use webkit2gtk::WebViewExt;
            webview.inner().set_is_muted(muted);
        })
        .map_err(|err| BrowserError::NativeMuteFailed {
            label: label.clone(),
            platform: "linux-webkit2gtk",
            reason: err.to_string(),
        })?;
    }

    #[cfg(target_os = "windows")]
    let platform = "windows-webview2";

    #[cfg(target_os = "macos")]
    let platform = "macos-wkwebview";

    #[cfg(target_os = "linux")]
    let platform = "linux-webkit2gtk";

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let platform = "unknown";

    win.eval(build_mute_script(muted))
        .map_err(|err| BrowserError::NativeMuteFailed {
            label,
            platform,
            reason: err.to_string(),
        })?;
    Ok(())
}

fn resolve_title(title: Option<&str>, url: &Url) -> String {
    if let Some(raw) = title {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return truncate_utf8(trimmed, MAX_TITLE_BYTES);
        }
    }
    let host = url.host_str().unwrap_or("New Tab");
    truncate_utf8(host, MAX_TITLE_BYTES)
}

fn is_host_like(title: &str) -> bool {
    !title.contains(' ') && title.contains('.')
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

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
    async fn persists_tabs_urls_and_muted_state_across_restarts()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = TempDir::new()?;
        let storage_path = tmp.path().join("browser-tabs.json");

        let mgr = BrowserTabManager::with_storage_path(storage_path.clone());
        let tab1 = mgr
            .open_tab("https://docs.anthropic.com/en/docs", Some("Anthropic Docs"))
            .await?;
        let tab2 = mgr
            .open_tab("https://doc.rust-lang.org/book/", Some("Rust Book"))
            .await?;
        mgr.set_muted(&tab1.id, true).await?;
        mgr.set_playing_audio(&tab1.id, true).await?;
        mgr.focus_tab(&tab1.id).await?;

        let restored = BrowserTabManager::with_storage_path(storage_path);
        let loaded_tabs = restored.list_tabs().await;
        assert_eq!(loaded_tabs.len(), 2);
        assert_eq!(loaded_tabs[0].id, tab1.id);
        assert_eq!(loaded_tabs[0].url, "https://docs.anthropic.com/en/docs");
        assert_eq!(loaded_tabs[0].title, "Anthropic Docs");
        assert!(loaded_tabs[0].is_muted);
        assert!(!loaded_tabs[0].is_playing_audio);
        assert_eq!(loaded_tabs[1].id, tab2.id);
        assert!(!loaded_tabs[1].is_muted);
        assert_eq!(
            restored.active_tab_id().await.as_deref(),
            Some(tab1.id.as_str())
        );
        Ok(())
    }

    #[tokio::test]
    async fn persistence_filters_disallowed_urls_on_reload()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = TempDir::new()?;
        let storage_path = tmp.path().join("browser-tabs.json");
        let seed = PersistedBrowserState {
            tabs: vec![
                BrowserTab {
                    id: "tab-bad".to_owned(),
                    title: "Bad".to_owned(),
                    url: "javascript:alert(1)".to_owned(),
                    is_muted: true,
                    is_playing_audio: true,
                },
                BrowserTab {
                    id: "tab-good".to_owned(),
                    title: "Good".to_owned(),
                    url: "https://example.com".to_owned(),
                    is_muted: true,
                    is_playing_audio: true,
                },
            ],
            active_tab_id: Some("tab-bad".to_owned()),
        };
        std::fs::write(&storage_path, serde_json::to_string(&seed)?)?;

        let restored = BrowserTabManager::with_storage_path(storage_path);
        let tabs = restored.list_tabs().await;
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].id, "tab-good");
        assert!(tabs[0].is_muted);
        assert!(!tabs[0].is_playing_audio);
        assert_eq!(restored.active_tab_id().await.as_deref(), Some("tab-good"));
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

    #[test]
    fn mute_script_encodes_boolean_flag() {
        let muted = build_mute_script(true);
        assert!(muted.contains("__DARKHORSE_MUTED__=true"));
        assert!(muted.contains("__darkhorseSetMuted(true)"));

        let unmuted = build_mute_script(false);
        assert!(unmuted.contains("__DARKHORSE_MUTED__=false"));
        assert!(unmuted.contains("__darkhorseSetMuted(false)"));
    }

    #[tokio::test]
    async fn idle_tab_ids_excludes_active_and_returns_expired_background_tabs()
    -> Result<(), BrowserError> {
        let mgr = BrowserTabManager::new();
        let tab1 = mgr.open_tab("https://example.com/one", None).await?;
        let tab2 = mgr.open_tab("https://example.com/two", None).await?;
        let idle = mgr.idle_tab_ids(std::time::Duration::ZERO).await;
        assert!(idle.contains(&tab1.id));
        assert!(!idle.contains(&tab2.id));
        Ok(())
    }
}
