use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::crypto::{generate_e2ee_key, generate_random_token, sha256_hex};

const PAIRING_TTL_SECONDS: i64 = 60;
const MAX_PAIRED_DEVICES: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDeviceRecord {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub paired_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDeviceView {
    pub id: String,
    pub name: String,
    pub paired_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPairToken {
    pub token: String,
    pub token_hash: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileRelayConfig {
    pub enabled: bool,
    pub relay_url: String,
    pub relay_id: String,
    pub host_secret: String,
    pub e2ee_key: String,
    #[serde(default)]
    pub paired_devices: Vec<PairedDeviceRecord>,
    #[serde(default)]
    pub extra_headers: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingTicket {
    pub pairing_url: String,
    pub relay_url: String,
    pub expires_at: DateTime<Utc>,
    pub expires_in_seconds: i64,
}

impl Default for MobileRelayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            relay_url: String::new(),
            relay_id: generate_random_token(24),
            host_secret: generate_random_token(32),
            e2ee_key: generate_e2ee_key(),
            paired_devices: Vec::new(),
            extra_headers: HashMap::new(),
        }
    }
}

impl MobileRelayConfig {
    pub fn host_auth_hash(&self) -> String {
        sha256_hex(&self.host_secret)
    }

    pub fn device_views(&self) -> Vec<PairedDeviceView> {
        self.paired_devices
            .iter()
            .map(|d| PairedDeviceView {
                id: d.id.clone(),
                name: d.name.clone(),
                paired_at: d.paired_at,
                last_seen_at: d.last_seen_at,
            })
            .collect()
    }

    pub fn device_hashes(&self) -> Vec<String> {
        self.paired_devices
            .iter()
            .map(|d| d.token_hash.clone())
            .collect()
    }

    pub fn rotate_keys(&mut self) {
        self.relay_id = generate_random_token(24);
        self.host_secret = generate_random_token(32);
        self.e2ee_key = generate_e2ee_key();
        self.paired_devices.clear();
    }

    pub fn register_device(&mut self, device_name: &str) -> (PairedDeviceRecord, String) {
        let secret = generate_random_token(32);
        let now = Utc::now();
        let clean_name = if device_name.trim().is_empty() {
            "Mobile Device".to_owned()
        } else {
            device_name.trim().chars().take(48).collect()
        };
        let record = PairedDeviceRecord {
            id: Uuid::new_v4().to_string(),
            name: clean_name,
            token_hash: sha256_hex(&secret),
            paired_at: now,
            last_seen_at: now,
        };
        self.paired_devices.push(record.clone());
        if self.paired_devices.len() > MAX_PAIRED_DEVICES {
            let excess = self.paired_devices.len() - MAX_PAIRED_DEVICES;
            self.paired_devices.drain(0..excess);
        }
        (record, secret)
    }

    pub fn revoke_device(&mut self, device_id: &str) -> Option<String> {
        let pos = self.paired_devices.iter().position(|d| d.id == device_id)?;
        let removed = self.paired_devices.remove(pos);
        Some(removed.token_hash)
    }

    pub fn is_paired_device(&self, device_id: &str) -> bool {
        !device_id.is_empty() && self.paired_devices.iter().any(|d| d.id == device_id)
    }

    pub fn touch_device(&mut self, device_id: &str) -> bool {
        if let Some(dev) = self.paired_devices.iter_mut().find(|d| d.id == device_id) {
            dev.last_seen_at = Utc::now();
            return true;
        }
        false
    }
}

pub fn create_pending_pair_token() -> PendingPairToken {
    let token = generate_random_token(24);
    let token_hash = sha256_hex(&token);
    PendingPairToken {
        token,
        token_hash,
        expires_at: Utc::now() + Duration::seconds(PAIRING_TTL_SECONDS),
    }
}

pub fn build_pairing_url(
    relay_url: &str,
    relay_id: &str,
    pair_token: &str,
    e2ee_key: &str,
) -> String {
    let base = relay_url.trim().trim_end_matches('/');
    format!("{base}/#r={relay_id}&t={pair_token}&k={e2ee_key}")
}

#[derive(Debug, Clone)]
pub struct MobileRelayStore {
    path: PathBuf,
}

struct LockGuard {
    path: PathBuf,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn acquire_lock_file(lock_path: &Path) -> Result<LockGuard, String> {
    if let Some(parent) = lock_path.parent() {
        create_private_dir(parent)?;
    }
    let deadline = Instant::now() + StdDuration::from_secs(5);
    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(lock_path)
        {
            Ok(mut f) => {
                let _ = writeln!(f, "{}", std::process::id());
                return Ok(LockGuard {
                    path: lock_path.to_path_buf(),
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Ok(meta) = fs::metadata(lock_path)
                    && let Ok(modified) = meta.modified()
                    && modified
                        .elapsed()
                        .is_ok_and(|age| age > StdDuration::from_secs(30))
                {
                    let _ = fs::remove_file(lock_path);
                    continue;
                }
                if Instant::now() >= deadline {
                    return Err(
                        "Timed out waiting for another DarkHorse instance to finish saving mobile relay config."
                            .to_owned(),
                    );
                }
                std::thread::sleep(StdDuration::from_millis(25));
            }
            Err(err) => {
                return Err(format!("acquire mobile relay config lock failed: {err}"));
            }
        }
    }
}

fn create_private_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("create config dir failed: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn write_private_atomic(path: &Path, body: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "mobile relay config path has no parent directory".to_owned())?;
    create_private_dir(parent)?;
    let tmp_name = format!(
        ".mobile-relay.{}.{}.tmp",
        std::process::id(),
        Uuid::new_v4()
    );
    let tmp_path = parent.join(tmp_name);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp_path)
        .map_err(|e| format!("create temp config failed: {e}"))?;
    if let Err(e) = file.write_all(body).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("write temp config failed: {e}"));
    }
    drop(file);
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("save mobile relay config failed: {e}"));
    }
    Ok(())
}

impl MobileRelayStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_store() -> Self {
        let base = directories::ProjectDirs::from("dev", "darkhorse", "DarkHorse")
            .map_or_else(std::env::temp_dir, |d| d.config_dir().to_path_buf());
        Self::new(base.join("mobile-relay.json"))
    }

    pub fn try_load(&self) -> Result<Option<MobileRelayConfig>, String> {
        match fs::read_to_string(&self.path) {
            Ok(raw) => serde_json::from_str::<MobileRelayConfig>(&raw)
                .map(Some)
                .map_err(|e| format!("parse mobile relay config failed: {e}")),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("read mobile relay config failed: {err}")),
        }
    }

    pub fn load(&self) -> MobileRelayConfig {
        self.try_load().ok().flatten().unwrap_or_default()
    }

    pub fn save(&self, cfg: &MobileRelayConfig) -> Result<(), String> {
        let lock_path = self.path.with_extension("json.lock");
        let _guard = acquire_lock_file(&lock_path)?;
        let body = serde_json::to_string_pretty(cfg)
            .map_err(|e| format!("serialize mobile relay config failed: {e}"))?;
        write_private_atomic(&self.path, body.as_bytes())
    }

    pub fn update<F, R>(&self, mutate: F) -> Result<(MobileRelayConfig, R), String>
    where
        F: FnOnce(&mut MobileRelayConfig) -> Result<R, String>,
    {
        let lock_path = self.path.with_extension("json.lock");
        let _guard = acquire_lock_file(&lock_path)?;
        let mut cfg = self.try_load()?.unwrap_or_default();
        let outcome = mutate(&mut cfg)?;
        let body = serde_json::to_string_pretty(&cfg)
            .map_err(|e| format!("serialize mobile relay config failed: {e}"))?;
        write_private_atomic(&self.path, body.as_bytes())?;
        Ok((cfg, outcome))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_round_trip_and_device_revocation() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let store = MobileRelayStore::new(dir.path().join("mobile-relay.json"));
        let mut cfg = MobileRelayConfig {
            enabled: true,
            relay_url: "https://relay.example.com".to_owned(),
            ..Default::default()
        };
        let (dev, secret) = cfg.register_device("Test Phone");
        assert_eq!(dev.token_hash, sha256_hex(&secret));
        store.save(&cfg)?;

        let loaded = store.load();
        assert!(loaded.enabled);
        assert_eq!(loaded.paired_devices.len(), 1);
        assert_eq!(loaded.paired_devices[0].name, "Test Phone");

        let mut mutable = loaded;
        let revoked_hash = mutable.revoke_device(&dev.id);
        assert_eq!(revoked_hash.as_deref(), Some(dev.token_hash.as_str()));
        assert!(mutable.paired_devices.is_empty());
        Ok(())
    }

    #[test]
    fn pairing_url_keeps_secrets_in_fragment() {
        let url = build_pairing_url("https://relay.example.com/", "room123", "tok456", "key789");
        assert_eq!(
            url,
            "https://relay.example.com/#r=room123&t=tok456&k=key789"
        );
    }
}
