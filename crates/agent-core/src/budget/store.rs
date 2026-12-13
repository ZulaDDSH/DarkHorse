use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agent_protocol::{
    BudgetEnforcementMode, DEFAULT_BUDGET_WARN_PCT, ProviderBudgetLimit, ProviderQuotaSnapshot,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::plugins::default_darkhorse_dir;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DailyProviderUsage {
    used_tokens: u64,
    used_micro_usd: u64,
    warning_emitted: bool,
    paused: bool,
    paused_acknowledged: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedBudgetState {
    #[serde(default)]
    limits: BTreeMap<String, ProviderBudgetLimit>,
    #[serde(default)]
    daily: BTreeMap<String, BTreeMap<String, DailyProviderUsage>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BudgetRecordOutcome {
    pub snapshot: ProviderQuotaSnapshot,
    pub emit_warning: bool,
}

#[derive(Debug)]
pub struct ProviderBudgetStore {
    path: PathBuf,
    state: Mutex<PersistedBudgetState>,
}

impl ProviderBudgetStore {
    pub fn open(path: PathBuf) -> Result<Self, CoreError> {
        let state = if path.is_file() {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str::<PersistedBudgetState>(&raw)?
        } else {
            PersistedBudgetState::default()
        };
        Ok(Self {
            path,
            state: Mutex::new(state),
        })
    }

    pub fn default_home() -> Self {
        let path = default_darkhorse_dir().join("budget.json");
        Self::open(path.clone()).unwrap_or_else(|_| Self {
            path,
            state: Mutex::new(PersistedBudgetState::default()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_limit(
        &self,
        mut limit: ProviderBudgetLimit,
    ) -> Result<ProviderQuotaSnapshot, CoreError> {
        let key = normalize_provider_key(&limit.provider);
        limit.provider.clone_from(&key);
        if limit.warn_pct == 0 || limit.warn_pct > 100 {
            limit.warn_pct = DEFAULT_BUDGET_WARN_PCT;
        }
        let mut guard = self.lock_state()?;
        guard.limits.insert(key.clone(), limit);
        self.persist_locked(&guard)?;
        Ok(build_snapshot(&guard, &key, &today_utc()))
    }

    pub fn check_call_allowed(&self, provider: &str) -> Result<(), CoreError> {
        let key = normalize_provider_key(provider);
        let guard = self.lock_state()?;
        let Some(limit) = guard.limits.get(&key) else {
            return Ok(());
        };
        if limit.mode != BudgetEnforcementMode::Stop {
            return Ok(());
        }
        let date = today_utc();
        let usage = guard
            .daily
            .get(&date)
            .and_then(|day| day.get(&key))
            .cloned()
            .unwrap_or_default();

        if let Some(max_tokens) = limit.max_tokens {
            if max_tokens > 0 && usage.used_tokens >= max_tokens {
                return Err(CoreError::ProviderQuotaExceeded {
                    provider: key,
                    reason: format!(
                        "daily token limit exceeded ({} / {max_tokens} tokens)",
                        usage.used_tokens
                    ),
                });
            }
        }
        if let Some(max_micro) = limit.max_micro_usd() {
            if max_micro > 0 && usage.used_micro_usd >= max_micro {
                return Err(CoreError::ProviderQuotaExceeded {
                    provider: key,
                    reason: format!(
                        "daily spend limit exceeded (${:.4} / ${:.4})",
                        micro_to_usd(usage.used_micro_usd),
                        micro_to_usd(max_micro)
                    ),
                });
            }
        }
        Ok(())
    }

    pub fn is_dispatch_paused(&self, provider: Option<&str>) -> bool {
        let Ok(guard) = self.state.lock() else {
            return false;
        };
        let date = today_utc();
        let Some(day) = guard.daily.get(&date) else {
            return false;
        };
        match provider {
            Some(name) => {
                let key = normalize_provider_key(name);
                day.get(&key)
                    .is_some_and(|usage| usage.paused && !usage.paused_acknowledged)
            }
            None => day
                .values()
                .any(|usage| usage.paused && !usage.paused_acknowledged),
        }
    }

    pub fn record_usage(
        &self,
        provider: &str,
        tokens: u64,
        micro_usd: u64,
    ) -> Result<BudgetRecordOutcome, CoreError> {
        let key = normalize_provider_key(provider);
        let date = today_utc();
        let mut guard = self.lock_state()?;
        let limit = guard.limits.get(&key).cloned();

        let day = guard.daily.entry(date.clone()).or_default();
        let usage = day.entry(key.clone()).or_default();
        usage.used_tokens = usage.used_tokens.saturating_add(tokens);
        usage.used_micro_usd = usage.used_micro_usd.saturating_add(micro_usd);

        let mut emit_warning = false;
        if let Some(limit) = limit {
            let pct = compute_pct_used(usage.used_tokens, usage.used_micro_usd, &limit);
            if pct >= limit.warn_pct && !usage.warning_emitted {
                usage.warning_emitted = true;
                emit_warning = true;
            }
            if pct >= 100 && limit.mode == BudgetEnforcementMode::Pause && !usage.paused {
                usage.paused = true;
                usage.paused_acknowledged = false;
                emit_warning = true;
            }
        }

        self.persist_locked(&guard)?;
        let snapshot = build_snapshot(&guard, &key, &date);
        Ok(BudgetRecordOutcome {
            snapshot,
            emit_warning,
        })
    }

    pub fn acknowledge_pause(&self, provider: &str) -> Result<ProviderQuotaSnapshot, CoreError> {
        let key = normalize_provider_key(provider);
        let date = today_utc();
        let mut guard = self.lock_state()?;
        let day = guard.daily.entry(date.clone()).or_default();
        let usage = day.entry(key.clone()).or_default();
        usage.paused_acknowledged = true;
        usage.paused = false;
        self.persist_locked(&guard)?;
        Ok(build_snapshot(&guard, &key, &date))
    }

    pub fn reset_today(
        &self,
        provider: Option<&str>,
    ) -> Result<Vec<ProviderQuotaSnapshot>, CoreError> {
        let date = today_utc();
        let mut guard = self.lock_state()?;
        if let Some(name) = provider {
            let key = normalize_provider_key(name);
            if let Some(day) = guard.daily.get_mut(&date) {
                day.remove(&key);
            }
            self.persist_locked(&guard)?;
            Ok(vec![build_snapshot(&guard, &key, &date)])
        } else {
            guard.daily.remove(&date);
            self.persist_locked(&guard)?;
            Ok(collect_snapshots(&guard, None, &date))
        }
    }

    pub fn status(&self, provider: Option<&str>) -> Vec<ProviderQuotaSnapshot> {
        let Ok(guard) = self.state.lock() else {
            return Vec::new();
        };
        let date = today_utc();
        collect_snapshots(&guard, provider, &date)
    }

    fn lock_state(&self) -> Result<std::sync::MutexGuard<'_, PersistedBudgetState>, CoreError> {
        self.state
            .lock()
            .map_err(|_| CoreError::InvalidConfig("budget store lock poisoned".to_owned()))
    }

    fn persist_locked(&self, state: &PersistedBudgetState) -> Result<(), CoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(state)?;
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

pub fn normalize_provider_key(provider: &str) -> String {
    let lowered = provider.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        "default".to_owned()
    } else {
        lowered
    }
}

fn today_utc() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
}

#[allow(clippy::cast_precision_loss)]
fn micro_to_usd(micro: u64) -> f64 {
    micro as f64 / 1_000_000.0
}

#[allow(clippy::cast_possible_truncation)]
fn compute_pct_used(used_tokens: u64, used_micro_usd: u64, limit: &ProviderBudgetLimit) -> u8 {
    let token_pct = limit.max_tokens.map_or(0, |max| {
        if max == 0 {
            0
        } else {
            let scaled = u128::from(used_tokens)
                .saturating_mul(100)
                .checked_div(u128::from(max))
                .unwrap_or(0);
            scaled.min(100) as u8
        }
    });
    let usd_pct = limit.max_micro_usd().map_or(0, |max| {
        if max == 0 {
            0
        } else {
            let scaled = u128::from(used_micro_usd)
                .saturating_mul(100)
                .checked_div(u128::from(max))
                .unwrap_or(0);
            scaled.min(100) as u8
        }
    });
    token_pct.max(usd_pct)
}

fn build_snapshot(
    state: &PersistedBudgetState,
    provider: &str,
    date_utc: &str,
) -> ProviderQuotaSnapshot {
    let limit = state
        .limits
        .get(provider)
        .cloned()
        .unwrap_or_else(|| ProviderBudgetLimit::new(provider));
    let usage = state
        .daily
        .get(date_utc)
        .and_then(|day| day.get(provider))
        .cloned()
        .unwrap_or_default();
    let pct_used = compute_pct_used(usage.used_tokens, usage.used_micro_usd, &limit);
    ProviderQuotaSnapshot {
        provider: provider.to_owned(),
        date_utc: date_utc.to_owned(),
        used_tokens: usage.used_tokens,
        used_micro_usd: usage.used_micro_usd,
        max_tokens: limit.max_tokens,
        max_usd: limit.max_usd,
        warn_pct: limit.warn_pct,
        mode: limit.mode,
        pct_used,
        warning_emitted: usage.warning_emitted,
        paused: usage.paused,
        paused_acknowledged: usage.paused_acknowledged,
    }
}

fn collect_snapshots(
    state: &PersistedBudgetState,
    provider: Option<&str>,
    date_utc: &str,
) -> Vec<ProviderQuotaSnapshot> {
    if let Some(name) = provider {
        let key = normalize_provider_key(name);
        return vec![build_snapshot(state, &key, date_utc)];
    }
    let mut providers: BTreeSet<String> = BTreeSet::new();
    for key in state.limits.keys() {
        providers.insert(key.clone());
    }
    if let Some(day) = state.daily.get(date_utc) {
        for key in day.keys() {
            providers.insert(key.clone());
        }
    }
    providers
        .into_iter()
        .map(|key| build_snapshot(state, &key, date_utc))
        .collect()
}
