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

    pub(crate) fn begin_provider_quota_call(
        &self,
        model: &str,
    ) -> Result<agent_core::BudgetCallReservation, HarnessError> {
        let fallback = provider_budget_key(&self.provider.provider_kind());
        let key = agent_core::infer_provider_budget_key(model, &fallback);
        let reservation = self.budgets.begin_call(&key, 1)?;
        Ok(reservation)
    }

    pub(crate) fn release_provider_quota_call(
        &self,
        reservation: agent_core::BudgetCallReservation,
    ) {
        self.budgets.release_reservation(reservation);
    }

    pub(crate) fn record_provider_usage(
        &self,
        model: &str,
        reservation: Option<agent_core::BudgetCallReservation>,
        input_tokens: u64,
        output_tokens: u64,
        cost_micro_usd: Option<u64>,
    ) {
        let fallback = provider_budget_key(&self.provider.provider_kind());
        let key = agent_core::infer_provider_budget_key(model, &fallback);
        let total_tokens = input_tokens.saturating_add(output_tokens);
        let resolved_micro_usd = cost_micro_usd
            .or_else(|| {
                agent_core::estimate_model_cost_micro_usd(model, input_tokens, output_tokens)
            })
            .unwrap_or(0);
        let outcome = if let Some(res) = reservation {
            self.budgets
                .commit_reservation(res, total_tokens, resolved_micro_usd)
        } else {
            self.budgets
                .record_usage(&key, total_tokens, resolved_micro_usd)
        };
        if let Ok(outcome) = outcome {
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
