use std::fs;
use std::path::PathBuf;

use agent_protocol::{BoardColumn, HarnessEvent};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct NotificationPreferences {
    pub enabled: bool,
    pub on_approval_needed: bool,
    pub on_card_in_testing: bool,
    pub on_quota_or_stall: bool,
}

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            on_approval_needed: true,
            on_card_in_testing: true,
            on_quota_or_stall: true,
        }
    }
}

pub fn default_notification_prefs_path() -> PathBuf {
    agent_core::default_darkhorse_dir().join("desktop_notifications.json")
}

pub fn load_notification_prefs() -> NotificationPreferences {
    let path = default_notification_prefs_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<NotificationPreferences>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_notification_prefs(
    prefs: &NotificationPreferences,
) -> Result<NotificationPreferences, String> {
    let path = default_notification_prefs_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let body = serde_json::to_vec_pretty(prefs).map_err(|err| err.to_string())?;
    fs::write(&path, body).map_err(|err| err.to_string())?;
    Ok(*prefs)
}

pub fn evaluate_harness_event_notification(
    prefs: &NotificationPreferences,
    event: &HarnessEvent,
) -> Option<(String, String)> {
    if !prefs.enabled {
        return None;
    }
    match event {
        HarnessEvent::ApprovalRequested { request, .. } if prefs.on_approval_needed => Some((
            "DarkHorse — Approval Required".to_owned(),
            request.summary.clone(),
        )),
        HarnessEvent::BoardUpdated { card, .. }
            if prefs.on_card_in_testing && card.column == BoardColumn::InTesting =>
        {
            Some((
                "DarkHorse — Ready for Testing".to_owned(),
                format!("Card `{}` moved to In Testing", card.title),
            ))
        }
        HarnessEvent::BudgetWarning {
            provider,
            pct_used,
            paused,
            ..
        } if prefs.on_quota_or_stall => {
            let status = if *paused {
                "dispatch paused"
            } else {
                "warning threshold reached"
            };
            Some((
                "DarkHorse — Provider Quota Alert".to_owned(),
                format!("Provider `{provider}` reached {pct_used}% daily quota ({status})"),
            ))
        }
        HarnessEvent::SwarmProgress {
            role,
            status,
            message,
            ..
        } if prefs.on_quota_or_stall
            && (status.to_ascii_lowercase().contains("stall")
                || status.to_ascii_lowercase().contains("fail")) =>
        {
            let detail = message.as_deref().unwrap_or("worker needs attention");
            Some((
                "DarkHorse — Worker Alert".to_owned(),
                format!("{role} ({status}): {detail}"),
            ))
        }
        _ => None,
    }
}

pub fn send_native_notification_via_handle(
    app: &AppHandle,
    title: &str,
    body: &str,
) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|err| format!("native desktop notification failed: {err}"))
}
