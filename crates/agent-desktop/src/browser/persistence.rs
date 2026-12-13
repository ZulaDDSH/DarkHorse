use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::Url;
use tracing::warn;

use crate::browser::manager::{BrowserError, BrowserTab, MAX_BROWSER_TABS, MAX_TITLE_BYTES};

pub const MAX_URL_BYTES: usize = 8 * 1024;

pub const MAX_PERSIST_BYTES: u64 = 256 * 1024;

pub(crate) const PERSISTENCE_FILENAME: &str = "browser-tabs.json";

static UNIQUE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedBrowserState {
    pub tabs: Vec<BrowserTab>,
    pub active_tab_id: Option<String>,
}

pub(crate) fn load_persisted_state(path: &Path) -> PersistedBrowserState {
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

pub(crate) fn save_persisted_state(
    path: &Path,
    state: &PersistedBrowserState,
) -> Result<(), BrowserError> {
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

pub(crate) fn resolve_title(title: Option<&str>, url: &Url) -> String {
    if let Some(raw) = title {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return truncate_utf8(trimmed, MAX_TITLE_BYTES);
        }
    }
    let host = url.host_str().unwrap_or("New Tab");
    truncate_utf8(host, MAX_TITLE_BYTES)
}

pub(crate) fn is_host_like(title: &str) -> bool {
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
    use tempfile::TempDir;

    use crate::browser::{BrowserTab, BrowserTabManager, PersistedBrowserState};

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
}
