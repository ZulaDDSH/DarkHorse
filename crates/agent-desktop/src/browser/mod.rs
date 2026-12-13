pub mod manager;
pub mod mute;
pub mod persistence;
pub mod webview;

pub use manager::{
    BrowserError, BrowserTab, BrowserTabList, BrowserTabManager, BrowserViewportBounds,
    MAX_BROWSER_TABS, MAX_TITLE_BYTES,
};
pub use mute::{MEDIA_HOOK_INIT_SCRIPT, apply_webview_mute, build_mute_script};
pub use persistence::{MAX_PERSIST_BYTES, MAX_URL_BYTES, PersistedBrowserState, validate_http_url};
pub use webview::{
    close_webview, dock_webview, ensure_webview, ensure_webview_at, focus_webview, hide_webview,
    navigate_webview, open_webview, open_webview_at, reload_webview,
};
