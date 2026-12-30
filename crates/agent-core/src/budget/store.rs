use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use agent_protocol::{
    BudgetEnforcementMode, DEFAULT_BUDGET_WARN_PCT, ProviderBudgetLimit, ProviderQuotaSnapshot,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::plugins::default_darkhorse_dir;

static NEXT_BUDGET_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
const BUDGET_IO_ATTEMPTS: u64 = 8;

fn retry_permission_denied<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut attempt = 0;
    loop {
        match op() {
            Ok(value) => return Ok(value),
            Err(err)
                if err.kind() == std::io::ErrorKind::PermissionDenied
                    && attempt < BUDGET_IO_ATTEMPTS =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(2 * attempt));
            }
            Err(err) => return Err(err),
        }
    }
}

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
    load_error: Option<String>,
    state: Mutex<PersistedBudgetState>,
    reservations: Mutex<BTreeMap<String, (u64, u64)>>,
}

#[derive(Debug)]
pub struct BudgetCallReservation {
    provider: String,
    reserved_tokens: u64,
    reserved_micro_usd: u64,
    active: bool,
}

impl BudgetCallReservation {
    pub fn provider(&self) -> &str {
        &self.provider
    }
}

impl ProviderBudgetStore {
    pub fn open(path: PathBuf) -> Result<Self, CoreError> {
        let state = if path.is_file() {
            let raw = retry_permission_denied(|| fs::read_to_string(&path))?;
            serde_json::from_str::<PersistedBudgetState>(&raw)?
        } else {
            PersistedBudgetState::default()
        };
        Ok(Self {
            path,
            load_error: None,
            state: Mutex::new(state),
            reservations: Mutex::new(BTreeMap::new()),
        })
    }

    pub fn default_home() -> Self {
        let path = default_darkhorse_dir().join("budget.json");
        match Self::open(path.clone()) {
            Ok(store) => store,
            Err(err) => Self {
                path,
                load_error: Some(err.to_string()),
                state: Mutex::new(PersistedBudgetState::default()),
                reservations: Mutex::new(BTreeMap::new()),
            },
        }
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
        let date = today_utc();
        let mut guard = self.lock_state()?;
        let limit_changed = guard.limits.get(&key) != Some(&limit);
        if let Some(usage) = guard.daily.get_mut(&date).and_then(|day| day.get_mut(&key)) {
            let pct = compute_pct_used(usage.used_tokens, usage.used_micro_usd, &limit);
            if limit.mode != BudgetEnforcementMode::Pause || pct < 100 {
                usage.paused = false;
                usage.paused_acknowledged = false;
            } else if limit_changed {
                usage.paused_acknowledged = false;
            }
            if pct < limit.warn_pct {
                usage.warning_emitted = false;
            }
        }
        guard.limits.insert(key.clone(), limit);
        self.persist_locked(&guard)?;
        Ok(build_snapshot(&guard, &key, &date))
    }

    pub fn check_call_allowed(&self, provider: &str) -> Result<(), CoreError> {
        let reservation = self.begin_call(provider, 1)?;
        self.release_reservation(reservation);
        Ok(())
    }

    pub fn begin_call(
        &self,
        provider: &str,
        estimated_tokens: u64,
    ) -> Result<BudgetCallReservation, CoreError> {
        let key = normalize_provider_key(provider);
        let guard = self.lock_state()?;
        let Some(limit) = guard.limits.get(&key) else {
            return Ok(BudgetCallReservation {
                provider: key,
                reserved_tokens: 0,
                reserved_micro_usd: 0,
                active: false,
            });
        };
        if limit.mode != BudgetEnforcementMode::Stop {
            return Ok(BudgetCallReservation {
                provider: key,
                reserved_tokens: 0,
                reserved_micro_usd: 0,
                active: false,
            });
        }
        let date = today_utc();
        let usage = guard
            .daily
            .get(&date)
            .and_then(|day| day.get(&key))
            .cloned()
            .unwrap_or_default();

        let mut res_guard = self
            .reservations
            .lock()
            .map_err(|_| CoreError::InvalidConfig("budget reservation lock poisoned".to_owned()))?;
        let (in_flight_tokens, in_flight_micro) = res_guard.get(&key).copied().unwrap_or((0, 0));

        if let Some(max_tokens) = limit.max_tokens {
            let effective = usage.used_tokens.saturating_add(in_flight_tokens);
            if max_tokens > 0 && effective >= max_tokens {
                return Err(CoreError::ProviderQuotaExceeded {
                    provider: key,
                    reason: format!(
                        "daily token limit exceeded ({effective} / {max_tokens} tokens)"
                    ),
                });
            }
        }
        if let Some(max_micro) = limit.max_micro_usd() {
            let effective = usage.used_micro_usd.saturating_add(in_flight_micro);
            if max_micro > 0 && effective >= max_micro {
                return Err(CoreError::ProviderQuotaExceeded {
                    provider: key,
                    reason: format!(
                        "daily spend limit exceeded (${:.4} / ${:.4})",
                        micro_to_usd(effective),
                        micro_to_usd(max_micro)
                    ),
                });
            }
        }

        let reserve_tokens = limit
            .max_tokens
            .filter(|&m| m > 0)
            .map_or(0, |m| estimated_tokens.max(1).min(m));
        let reserve_micro = limit.max_micro_usd().filter(|&m| m > 0).map_or(0, |_| 1);
        let entry = res_guard.entry(key.clone()).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(reserve_tokens);
        entry.1 = entry.1.saturating_add(reserve_micro);

        Ok(BudgetCallReservation {
            provider: key,
            reserved_tokens: reserve_tokens,
            reserved_micro_usd: reserve_micro,
            active: true,
        })
    }

    pub fn release_reservation(&self, mut reservation: BudgetCallReservation) {
        if !reservation.active {
            return;
        }
        reservation.active = false;
        if let Ok(mut res_guard) = self.reservations.lock()
            && let Some(entry) = res_guard.get_mut(&reservation.provider)
        {
            entry.0 = entry.0.saturating_sub(reservation.reserved_tokens);
            entry.1 = entry.1.saturating_sub(reservation.reserved_micro_usd);
            if entry.0 == 0 && entry.1 == 0 {
                res_guard.remove(&reservation.provider);
            }
        }
    }

    pub fn commit_reservation(
        &self,
        reservation: BudgetCallReservation,
        tokens: u64,
        micro_usd: u64,
    ) -> Result<BudgetRecordOutcome, CoreError> {
        let provider = reservation.provider.clone();
        self.release_reservation(reservation);
        self.record_usage(&provider, tokens, micro_usd)
    }

    pub fn is_dispatch_paused(&self, provider: Option<&str>) -> bool {
        if self.load_error.is_some() {
            return true;
        }
        let Ok(guard) = self.state.lock() else {
            return true;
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
            if pct >= 100
                && limit.mode == BudgetEnforcementMode::Pause
                && !usage.paused
                && !usage.paused_acknowledged
            {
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
        if let Some(err) = self.load_error.as_deref() {
            return Err(CoreError::InvalidConfig(format!(
                "budget store failed to load `{}`: {err}",
                self.path.display()
            )));
        }
        self.state
            .lock()
            .map_err(|_| CoreError::InvalidConfig("budget store lock poisoned".to_owned()))
    }

    fn persist_locked(&self, state: &PersistedBudgetState) -> Result<(), CoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let seq = NEXT_BUDGET_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = self
            .path
            .with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
        let bytes = serde_json::to_vec_pretty(state)?;
        fs::write(&tmp, bytes)?;
        if let Err(err) = retry_permission_denied(|| fs::rename(&tmp, &self.path)) {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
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

pub fn infer_provider_budget_key(model: &str, fallback_provider: &str) -> String {
    let lowered = model.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        return normalize_provider_key(fallback_provider);
    }
    if lowered.starts_with("freebuff/") || lowered == "freebuff" || lowered.contains("fbc/") {
        return "freebuff".to_owned();
    }
    if lowered.starts_with("opencode/")
        || lowered.starts_with("opencode-go/")
        || lowered.starts_with("opencode_go/")
        || lowered.starts_with("zen/")
    {
        return "opencode".to_owned();
    }
    if lowered.starts_with("openrouter/") {
        return "openrouter".to_owned();
    }
    if lowered.starts_with("claude") || lowered.starts_with("anthropic/") {
        return "anthropic".to_owned();
    }
    if lowered.starts_with("gpt-")
        || lowered.starts_with("o1")
        || lowered.starts_with("o3")
        || lowered.starts_with("o4")
        || lowered.starts_with("chatgpt-")
        || lowered.starts_with("codex")
        || lowered.starts_with("openai/")
    {
        return "openai".to_owned();
    }
    if lowered.starts_with("gemini") || lowered.starts_with("google/") {
        return "gemini".to_owned();
    }
    normalize_provider_key(fallback_provider)
}

pub fn estimate_model_cost_micro_usd(
    model: &str,
    input_tokens: u64,
    output_tokens: u64,
) -> Option<u64> {
    let lowered = model.trim().to_ascii_lowercase();
    let normalized = lowered.rsplit('/').next().unwrap_or(&lowered);
    let (in_per_m, out_per_m): (u64, u64) = if normalized.contains("opus") {
        (15_000_000, 75_000_000)
    } else if normalized.contains("sonnet") || normalized.contains("fable") {
        (3_000_000, 15_000_000)
    } else if normalized.contains("haiku") {
        (800_000, 4_000_000)
    } else if normalized.starts_with("gpt-6") {
        if normalized.contains("mini") || normalized.contains("luna") {
            (1_500_000, 6_000_000)
        } else {
            (3_000_000, 12_000_000)
        }
    } else if normalized.starts_with("gpt-5") || normalized.contains("codex") {
        (2_500_000, 10_000_000)
    } else if normalized.starts_with("gpt-4o-mini") || normalized.starts_with("o4-mini") {
        (150_000, 600_000)
    } else if normalized.starts_with("gpt-4")
        || normalized.starts_with("o3")
        || normalized.starts_with("o1")
    {
        (2_500_000, 10_000_000)
    } else if normalized.contains("deepseek") {
        (270_000, 1_100_000)
    } else if normalized.contains("gemini") {
        (1_250_000, 5_000_000)
    } else {
        return None;
    };
    let in_cost = u128::from(input_tokens).saturating_mul(u128::from(in_per_m)) / 1_000_000;
    let out_cost = u128::from(output_tokens).saturating_mul(u128::from(out_per_m)) / 1_000_000;
    let total = in_cost.saturating_add(out_cost);
    u64::try_from(total).ok()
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

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn acknowledged_pause_stays_resumed_until_limit_changes() {
        let dir = tempdir().expect("tempdir");
        let store = ProviderBudgetStore::open(dir.path().join("budget.json")).expect("open");
        let mut limit = ProviderBudgetLimit::new("mock");
        limit.max_tokens = Some(100);
        limit.mode = BudgetEnforcementMode::Pause;
        store.set_limit(limit.clone()).expect("set limit");

        store.record_usage("mock", 150, 0).expect("record");
        assert!(store.is_dispatch_paused(Some("mock")));

        store.acknowledge_pause("mock").expect("ack");
        assert!(!store.is_dispatch_paused(Some("mock")));
        store.record_usage("mock", 10, 0).expect("record after ack");
        assert!(!store.is_dispatch_paused(Some("mock")));

        store.set_limit(limit.clone()).expect("same limit");
        store
            .record_usage("mock", 10, 0)
            .expect("record same limit");
        assert!(!store.is_dispatch_paused(Some("mock")));

        limit.max_tokens = Some(120);
        store.set_limit(limit).expect("changed limit");
        store
            .record_usage("mock", 10, 0)
            .expect("record changed limit");
        assert!(store.is_dispatch_paused(Some("mock")));

        store.reset_today(Some("mock")).expect("reset");
        assert!(!store.is_dispatch_paused(Some("mock")));
    }

    #[test]
    fn concurrent_writers_do_not_corrupt_budget_file() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("budget.json");
        let seed = ProviderBudgetStore::open(path.clone()).expect("open seed");
        seed.set_limit(ProviderBudgetLimit::new("seed"))
            .expect("seed limit");

        let mut handles = Vec::new();
        for worker in 0..8 {
            let path = path.clone();
            handles.push(std::thread::spawn(move || {
                for step in 0..25 {
                    let store = ProviderBudgetStore::open(path.clone()).expect("open");
                    let provider = format!("p{worker}-{step}");
                    store
                        .set_limit(ProviderBudgetLimit::new(&provider))
                        .expect("set limit");
                }
            }));
        }
        for handle in handles {
            handle.join().expect("join");
        }

        let reopened = ProviderBudgetStore::open(path).expect("valid budget file");
        assert!(
            reopened
                .set_limit(ProviderBudgetLimit::new("final"))
                .is_ok()
        );
    }
}
