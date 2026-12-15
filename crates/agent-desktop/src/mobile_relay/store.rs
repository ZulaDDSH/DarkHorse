use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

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

impl MobileRelayStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_store() -> Self {
        let base = directories::ProjectDirs::from("dev", "darkhorse", "DarkHorse")
            .map_or_else(std::env::temp_dir, |d| d.config_dir().to_path_buf());
        Self::new(base.join("mobile-relay.json"))
    }

    pub fn load(&self) -> MobileRelayConfig {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return MobileRelayConfig::default();
        };
        serde_json::from_str::<MobileRelayConfig>(&raw).unwrap_or_default()
    }

    pub fn save(&self, cfg: &MobileRelayConfig) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir failed: {e}"))?;
        }
        let body = serde_json::to_string_pretty(cfg)
            .map_err(|e| format!("serialize mobile relay config failed: {e}"))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| format!("write temp config failed: {e}"))?;
        fs::rename(&tmp, &self.path)
            .map_err(|e| format!("save mobile relay config failed: {e}"))?;
        Ok(())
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
