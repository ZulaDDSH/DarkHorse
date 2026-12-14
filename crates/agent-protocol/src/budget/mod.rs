use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;

pub const DEFAULT_BUDGET_WARN_PCT: u8 = 80;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BudgetEnforcementMode {
    #[default]
    Notify,
    Pause,
    Stop,
}

impl BudgetEnforcementMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Notify => "notify",
            Self::Pause => "pause",
            Self::Stop => "stop",
        }
    }
}

impl fmt::Display for BudgetEnforcementMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BudgetEnforcementMode {
    type Err = ProtocolError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "notify" => Ok(Self::Notify),
            "pause" => Ok(Self::Pause),
            "stop" => Ok(Self::Stop),
            other => Err(ProtocolError::InvalidValue(format!(
                "unknown budget enforcement mode `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderBudgetLimit {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_usd: Option<f64>,
    #[serde(default = "default_warn_pct")]
    pub warn_pct: u8,
    #[serde(default)]
    pub mode: BudgetEnforcementMode,
}

const fn default_warn_pct() -> u8 {
    DEFAULT_BUDGET_WARN_PCT
}

impl ProviderBudgetLimit {
    pub fn new(provider: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            max_tokens: None,
            max_usd: None,
            warn_pct: DEFAULT_BUDGET_WARN_PCT,
            mode: BudgetEnforcementMode::Notify,
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn max_micro_usd(&self) -> Option<u64> {
        self.max_usd.and_then(|usd| {
            if !usd.is_finite() || usd < 0.0 {
                None
            } else {
                Some((usd * 1_000_000.0).round() as u64)
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderQuotaSnapshot {
    pub provider: String,
    pub date_utc: String,
    pub used_tokens: u64,
    pub used_micro_usd: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_usd: Option<f64>,
    pub warn_pct: u8,
    pub mode: BudgetEnforcementMode,
    pub pct_used: u8,
    pub warning_emitted: bool,
    pub paused: bool,
    pub paused_acknowledged: bool,
}
