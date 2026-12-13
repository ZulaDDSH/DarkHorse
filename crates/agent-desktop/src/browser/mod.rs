mod manager;
mod mute;
mod persistence;
mod types;
mod webview;

pub use manager::BrowserTabManager;
pub use mute::{MEDIA_HOOK_INIT_SCRIPT, apply_webview_mute, build_mute_script};
pub use persistence::validate_http_url;
pub use types::{
    BrowserError, BrowserTab, BrowserTabList, BrowserViewportBounds, MAX_BROWSER_TABS,
    MAX_PERSIST_BYTES, MAX_TITLE_BYTES, MAX_URL_BYTES, PersistedBrowserState,
};
pub use webview::{
    close_webview, dock_webview, ensure_webview, ensure_webview_at, focus_webview, hide_webview,
    navigate_webview, open_webview, open_webview_at, reload_webview,
};
