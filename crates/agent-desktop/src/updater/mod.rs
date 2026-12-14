use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use directories::ProjectDirs;
use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;
use tokio::sync::RwLock;

pub const UPDATER_PROGRESS_EVENT: &str = "updater-progress";

const GITHUB_OWNER: &str = "ZulaDDSH";
const GITHUB_REPO: &str = "DarkHorse";
const STABLE_LATEST_JSON_URL: &str =
    "https://github.com/ZulaDDSH/DarkHorse/releases/latest/download/latest.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatePreferences {
    pub auto_check: bool,
    pub auto_download: bool,
    pub channel: UpdateChannel,
    pub skipped_version: Option<String>,
    pub last_checked_at: Option<String>,
}

impl Default for UpdatePreferences {
    fn default() -> Self {
        Self {
            auto_check: true,
            auto_download: false,
            channel: UpdateChannel::Stable,
            skipped_version: None,
            last_checked_at: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub available: bool,
    pub latest_version: Option<String>,
    pub release_notes: Option<String>,
    pub published_at: Option<String>,
    pub download_url: Option<String>,
    pub can_auto_install: bool,
    pub channel: UpdateChannel,
    pub checked_at: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStateSnapshot {
    pub current_version: String,
    pub preferences: UpdatePreferences,
    pub last_check: Option<UpdateCheckResult>,
    pub active_turns: bool,
}

struct UpdaterInner {
    prefs_path: PathBuf,
    preferences: UpdatePreferences,
    last_check: Option<UpdateCheckResult>,
    pending_update: Option<tauri_plugin_updater::Update>,
}

impl std::fmt::Debug for UpdaterInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdaterInner")
            .field("prefs_path", &self.prefs_path)
            .field("preferences", &self.preferences)
            .field("last_check", &self.last_check)
            .field("has_pending_update", &self.pending_update.is_some())
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct UpdaterManager {
    inner: Arc<RwLock<UpdaterInner>>,
}

impl Default for UpdaterManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdaterManager {
    pub fn new() -> Self {
        let prefs_path = default_updater_prefs_path();
        let preferences = load_preferences_at(&prefs_path);
        Self {
            inner: Arc::new(RwLock::new(UpdaterInner {
                prefs_path,
                preferences,
                last_check: None,
                pending_update: None,
            })),
        }
    }

    pub async fn snapshot(
        &self,
        current_version: String,
        active_turns: bool,
    ) -> UpdateStateSnapshot {
        let guard = self.inner.read().await;
        UpdateStateSnapshot {
            current_version,
            preferences: guard.preferences.clone(),
            last_check: guard.last_check.clone(),
            active_turns,
        }
    }

    pub async fn set_preferences(
        &self,
        prefs: UpdatePreferences,
    ) -> Result<UpdatePreferences, String> {
        let mut guard = self.inner.write().await;
        save_preferences_at(&guard.prefs_path, &prefs)?;
        guard.preferences = prefs.clone();
        Ok(prefs)
    }

    #[allow(clippy::too_many_lines)]
    pub async fn check_for_updates(
        &self,
        app: &AppHandle,
        manual: bool,
    ) -> Result<UpdateCheckResult, String> {
        let current_version = app.package_info().version.to_string();
        let (channel, skipped_version) = {
            let guard = self.inner.read().await;
            (
                guard.preferences.channel,
                guard.preferences.skipped_version.clone(),
            )
        };
        let checked_at = Utc::now().to_rfc3339();

        let (result, pending) = match check_via_tauri_updater(app, channel).await {
            Ok(Some(update)) => {
                let latest = update.version.clone();
                let notes = update.body.clone();
                let published = update.date.map(|d| d.to_string());
                let available = should_report_update(
                    &current_version,
                    &latest,
                    skipped_version.as_deref(),
                    manual,
                );
                let url = Some(format!(
                    "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/tag/v{}",
                    latest.trim_start_matches('v')
                ));
                (
                    UpdateCheckResult {
                        current_version: current_version.clone(),
                        available,
                        latest_version: Some(latest),
                        release_notes: notes,
                        published_at: published,
                        download_url: url,
                        can_auto_install: true,
                        channel,
                        checked_at: checked_at.clone(),
                        error: None,
                    },
                    if available { Some(update) } else { None },
                )
            }
            Ok(None) => (
                UpdateCheckResult {
                    current_version: current_version.clone(),
                    available: false,
                    latest_version: Some(current_version.clone()),
                    release_notes: None,
                    published_at: None,
                    download_url: Some(format!(
                        "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases"
                    )),
                    can_auto_install: true,
                    channel,
                    checked_at: checked_at.clone(),
                    error: None,
                },
                None,
            ),
            Err(updater_err) => match check_via_github_releases(&current_version, channel).await {
                Ok(mut fallback) => {
                    if let Some(ref latest) = fallback.latest_version {
                        fallback.available = should_report_update(
                            &current_version,
                            latest,
                            skipped_version.as_deref(),
                            manual,
                        );
                    }
                    fallback.checked_at.clone_from(&checked_at);
                    (fallback, None)
                }
                Err(fallback_err) => (
                    UpdateCheckResult {
                        current_version: current_version.clone(),
                        available: false,
                        latest_version: None,
                        release_notes: None,
                        published_at: None,
                        download_url: Some(format!(
                            "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases"
                        )),
                        can_auto_install: false,
                        channel,
                        checked_at: checked_at.clone(),
                        error: Some(format!(
                            "Update check failed ({updater_err}); GitHub fallback failed ({fallback_err})"
                        )),
                    },
                    None,
                ),
            },
        };

        {
            let mut guard = self.inner.write().await;
            guard.preferences.last_checked_at = Some(checked_at);
            let _ = save_preferences_at(&guard.prefs_path, &guard.preferences);
            guard.last_check = Some(result.clone());
            guard.pending_update = pending;
        }

        Ok(result)
    }

    pub async fn download_and_install(
        &self,
        app: &AppHandle,
        active_turns: bool,
        force: bool,
    ) -> Result<(), String> {
        validate_restart_guard(active_turns, force)?;

        let pending = {
            let mut guard = self.inner.write().await;
            guard.pending_update.take()
        };

        let update = if let Some(u) = pending {
            u
        } else {
            let channel = { self.inner.read().await.preferences.channel };
            let Some(u) = check_via_tauri_updater(app, channel).await? else {
                return Err("No signed update package is currently available.".to_owned());
            };
            u
        };

        emit_progress(
            app,
            UpdateProgressEvent {
                stage: "downloading".to_owned(),
                downloaded_bytes: 0,
                total_bytes: None,
                percent: Some(0),
                message: Some(format!("Downloading v{}...", update.version)),
            },
        );

        let app_for_chunk = app.clone();
        let app_for_finish = app.clone();
        let mut downloaded_total: u64 = 0;

        let install_res = update
            .download_and_install(
                move |chunk_len, content_len| {
                    downloaded_total = downloaded_total.saturating_add(chunk_len as u64);
                    let percent = content_len.and_then(|total| {
                        downloaded_total
                            .saturating_mul(100)
                            .checked_div(total)
                            .and_then(|v| u8::try_from(v).ok())
                    });
                    emit_progress(
                        &app_for_chunk,
                        UpdateProgressEvent {
                            stage: "downloading".to_owned(),
                            downloaded_bytes: downloaded_total,
                            total_bytes: content_len,
                            percent: percent.map(|p| p.min(100)),
                            message: None,
                        },
                    );
                },
                move || {
                    emit_progress(
                        &app_for_finish,
                        UpdateProgressEvent {
                            stage: "installing".to_owned(),
                            downloaded_bytes: 0,
                            total_bytes: None,
                            percent: Some(100),
                            message: Some(
                                "Verifying signature and installing update...".to_owned(),
                            ),
                        },
                    );
                },
            )
            .await;

        if let Err(err) = install_res {
            emit_progress(
                app,
                UpdateProgressEvent {
                    stage: "error".to_owned(),
                    downloaded_bytes: 0,
                    total_bytes: None,
                    percent: None,
                    message: Some(err.to_string()),
                },
            );
            return Err(format!("Update install failed: {err}"));
        }

        emit_progress(
            app,
            UpdateProgressEvent {
                stage: "ready".to_owned(),
                downloaded_bytes: 0,
                total_bytes: None,
                percent: Some(100),
                message: Some("Update installed. Restarting DarkHorse...".to_owned()),
            },
        );

        Ok(())
    }
}

fn emit_progress(app: &AppHandle, event: UpdateProgressEvent) {
    let _ = app.emit(UPDATER_PROGRESS_EVENT, event);
}

async fn check_via_tauri_updater(
    app: &AppHandle,
    channel: UpdateChannel,
) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let endpoint = match channel {
        UpdateChannel::Stable => STABLE_LATEST_JSON_URL.to_owned(),
        UpdateChannel::Beta => {
            resolve_beta_latest_json_url(&app.package_info().version.to_string())
                .await
                .unwrap_or_else(|| STABLE_LATEST_JSON_URL.to_owned())
        }
    };
    let parsed_url = endpoint
        .parse()
        .map_err(|err| format!("invalid updater endpoint URL: {err}"))?;
    let updater = app
        .updater_builder()
        .endpoints(vec![parsed_url])
        .map_err(|err| format!("failed to configure updater endpoints: {err}"))?
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|err| format!("failed to initialize updater: {err}"))?;
    updater
        .check()
        .await
        .map_err(|err| format!("signed manifest check failed: {err}"))
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    body: Option<String>,
    published_at: Option<String>,
    html_url: String,
    draft: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

async fn resolve_beta_latest_json_url(current_version: &str) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("DarkHorse/{current_version}"))
        .build()
        .ok()?;
    let url =
        format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases?per_page=10");
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let releases = resp.json::<Vec<GitHubRelease>>().await.ok()?;
    let newest = releases.into_iter().find(|r| !r.draft)?;
    newest
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case("latest.json"))
        .map(|a| a.browser_download_url)
}

async fn check_via_github_releases(
    current_version: &str,
    channel: UpdateChannel,
) -> Result<UpdateCheckResult, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("DarkHorse/{current_version}"))
        .build()
        .map_err(|err| format!("HTTP client error: {err}"))?;

    let release = match channel {
        UpdateChannel::Stable => {
            let url = format!(
                "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest"
            );
            let resp = client
                .get(url)
                .send()
                .await
                .map_err(|err| format!("request error: {err}"))?;
            if !resp.status().is_success() {
                return Err(format!("GitHub API HTTP {}", resp.status()));
            }
            resp.json::<GitHubRelease>()
                .await
                .map_err(|err| format!("invalid release JSON: {err}"))?
        }
        UpdateChannel::Beta => {
            let url = format!(
                "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases?per_page=10"
            );
            let resp = client
                .get(url)
                .send()
                .await
                .map_err(|err| format!("request error: {err}"))?;
            if !resp.status().is_success() {
                return Err(format!("GitHub API HTTP {}", resp.status()));
            }
            let releases = resp
                .json::<Vec<GitHubRelease>>()
                .await
                .map_err(|err| format!("invalid releases JSON: {err}"))?;
            releases
                .into_iter()
                .find(|r| !r.draft)
                .ok_or_else(|| "no published releases found".to_owned())?
        }
    };

    let latest = release.tag_name.trim().trim_start_matches('v').to_owned();
    let available = is_newer_version(current_version, &latest);

    Ok(UpdateCheckResult {
        current_version: current_version.to_owned(),
        available,
        latest_version: Some(latest),
        release_notes: release.body.filter(|b| !b.trim().is_empty()),
        published_at: release.published_at,
        download_url: Some(release.html_url),
        can_auto_install: false,
        channel,
        checked_at: Utc::now().to_rfc3339(),
        error: None,
    })
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let cur = current.trim().trim_start_matches('v');
    let cand = candidate.trim().trim_start_matches('v');
    match (Version::parse(cur), Version::parse(cand)) {
        (Ok(c), Ok(n)) => n > c,
        _ => false,
    }
}

pub fn should_report_update(
    current: &str,
    candidate: &str,
    skipped_version: Option<&str>,
    manual: bool,
) -> bool {
    if !is_newer_version(current, candidate) {
        return false;
    }
    if !manual
        && let Some(skipped) = skipped_version
        && skipped.trim().trim_start_matches('v') == candidate.trim().trim_start_matches('v')
    {
        return false;
    }
    true
}

pub fn validate_restart_guard(active_turns: bool, force: bool) -> Result<(), String> {
    if active_turns && !force {
        return Err(
            "An agent turn is still running. Finish or cancel active turns before installing, or confirm Restart Anyway."
                .to_owned(),
        );
    }
    Ok(())
}

fn default_updater_prefs_path() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("dev", "darkhorse", "DarkHorse") {
        return dirs.config_dir().join("updater.json");
    }
    PathBuf::from(".darkhorse").join("updater.json")
}

pub fn load_preferences_at(path: &Path) -> UpdatePreferences {
    let Ok(raw) = fs::read_to_string(path) else {
        return UpdatePreferences::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_preferences_at(path: &Path, prefs: &UpdatePreferences) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create updater config dir: {err}"))?;
    }
    let payload = serde_json::to_string_pretty(prefs)
        .map_err(|err| format!("failed to serialize updater preferences: {err}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, payload).map_err(|err| format!("failed to write updater config: {err}"))?;
    fs::rename(&tmp, path).map_err(|err| format!("failed to commit updater config: {err}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_stable_and_prerelease() {
        assert!(is_newer_version("0.1.1", "0.1.2"));
        assert!(is_newer_version("v0.1.1", "v0.2.0"));
        assert!(is_newer_version("0.1.1", "0.2.0-beta.1"));
        assert!(is_newer_version("0.2.0-beta.1", "0.2.0"));
        assert!(!is_newer_version("0.1.1", "0.1.1"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        assert!(!is_newer_version("0.1.1", "not-a-version"));
    }

    #[test]
    fn skipped_version_suppresses_auto_check_but_allows_manual_check() {
        assert!(!should_report_update(
            "0.1.1",
            "0.1.2",
            Some("0.1.2"),
            false
        ));
        assert!(!should_report_update(
            "0.1.1",
            "v0.1.2",
            Some("0.1.2"),
            false
        ));
        assert!(should_report_update("0.1.1", "0.1.2", Some("0.1.2"), true));
        assert!(should_report_update("0.1.1", "0.1.3", Some("0.1.2"), false));
    }

    #[test]
    fn restart_guard_blocks_active_turns_unless_forced() {
        assert!(validate_restart_guard(false, false).is_ok());
        assert!(validate_restart_guard(true, false).is_err());
        assert!(validate_restart_guard(true, true).is_ok());
    }

    #[test]
    fn preferences_round_trip_on_disk() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("updater.json");
        assert_eq!(load_preferences_at(&path), UpdatePreferences::default());

        let custom = UpdatePreferences {
            auto_check: false,
            auto_download: true,
            channel: UpdateChannel::Beta,
            skipped_version: Some("0.1.2".to_owned()),
            last_checked_at: Some("2026-12-13T22:00:00Z".to_owned()),
        };
        save_preferences_at(&path, &custom)?;
        assert_eq!(load_preferences_at(&path), custom);
        Ok(())
    }
}
