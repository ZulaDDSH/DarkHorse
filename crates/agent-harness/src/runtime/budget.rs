use agent_protocol::{
    BudgetAcknowledgeParams, BudgetResetParams, BudgetSetLimitParams, BudgetStatusParams,
    HarnessEvent, ProviderKind, ProviderQuotaSnapshot,
};
use chrono::Utc;

use super::HarnessRuntime;
use crate::error::HarnessError;

fn provider_budget_key(kind: &ProviderKind) -> String {
    match kind {
        ProviderKind::Anthropic => "anthropic".to_owned(),
        ProviderKind::OpenAi => "openai".to_owned(),
        ProviderKind::OpenAiCompatible => "openai_compatible".to_owned(),
        ProviderKind::Custom(name) => name.trim().to_ascii_lowercase(),
        _ => "default".to_owned(),
    }
}

impl HarnessRuntime {
    pub fn budget_status(&self, params: &BudgetStatusParams) -> Vec<ProviderQuotaSnapshot> {
        self.budgets.status(params.provider.as_deref())
    }

    pub fn budget_set_limit(
        &self,
        params: BudgetSetLimitParams,
    ) -> Result<ProviderQuotaSnapshot, HarnessError> {
        Ok(self.budgets.set_limit(params.limit)?)
    }

    pub fn budget_acknowledge(
        &self,
        params: &BudgetAcknowledgeParams,
    ) -> Result<ProviderQuotaSnapshot, HarnessError> {
        Ok(self.budgets.acknowledge_pause(&params.provider)?)
    }

    pub fn budget_reset(
        &self,
        params: &BudgetResetParams,
    ) -> Result<Vec<ProviderQuotaSnapshot>, HarnessError> {
        Ok(self.budgets.reset_today(params.provider.as_deref())?)
    }

    pub(crate) fn check_provider_quota(&self) -> Result<(), HarnessError> {
        let key = provider_budget_key(&self.provider.provider_kind());
        self.budgets.check_call_allowed(&key)?;
        Ok(())
    }

    pub(crate) fn record_provider_usage(
        &self,
        input_tokens: u64,
        output_tokens: u64,
        cost_micro_usd: Option<u64>,
    ) {
        let key = provider_budget_key(&self.provider.provider_kind());
        let total_tokens = input_tokens.saturating_add(output_tokens);
        let micro_usd = cost_micro_usd.unwrap_or(0);
        if let Ok(outcome) = self.budgets.record_usage(&key, total_tokens, micro_usd) {
            if outcome.emit_warning {
                let snap = outcome.snapshot;
                let max_micro_usd = snap.max_usd.and_then(|usd| {
                    if !usd.is_finite() || usd < 0.0 {
                        None
                    } else {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        Some((usd * 1_000_000.0).round() as u64)
                    }
                });
                let _ = self.event_tx.send(HarnessEvent::BudgetWarning {
                    provider: snap.provider,
                    date_utc: snap.date_utc,
                    used_tokens: snap.used_tokens,
                    max_tokens: snap.max_tokens,
                    used_micro_usd: snap.used_micro_usd,
                    max_micro_usd,
                    pct_used: snap.pct_used,
                    mode: snap.mode,
                    paused: snap.paused,
                    timestamp: Utc::now(),
                });
            }
        }
    }
}
