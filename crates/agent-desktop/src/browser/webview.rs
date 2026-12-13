use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder};
use tracing::warn;

use crate::browser::manager::{BrowserError, BrowserTab, BrowserTabManager, BrowserViewportBounds};
use crate::browser::mute::{MEDIA_HOOK_INIT_SCRIPT, apply_webview_mute};
use crate::browser::persistence::validate_http_url;

pub(crate) fn webview_label(tab_id: &str) -> String {
    BrowserTabManager::webview_label(tab_id)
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

pub fn dock_webview(
    app: &AppHandle,
    tab_id: &str,
    bounds: BrowserViewportBounds,
) -> Result<(), BrowserError> {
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
