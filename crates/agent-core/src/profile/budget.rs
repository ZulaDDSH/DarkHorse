use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use rusqlite::{Connection, params};

use crate::error::CoreError;

#[derive(Debug, Clone)]
pub struct ProfileBudgetStore {
    db_path: PathBuf,
    daily_max_tokens: Option<u64>,
    daily_max_usd: Option<f64>,
}

impl ProfileBudgetStore {
    pub fn new(
        db_path: PathBuf,
        daily_max_tokens: Option<u64>,
        daily_max_usd: Option<f64>,
    ) -> Self {
        Self {
            db_path,
            daily_max_tokens,
            daily_max_usd,
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn has_limits(&self) -> bool {
        self.daily_max_tokens.is_some() || self.daily_max_usd.is_some()
    }

    fn open(&self) -> Result<Connection, CoreError> {
        if let Some(parent) = self.db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&self.db_path).map_err(|err| {
            CoreError::InvalidConfig(format!(
                "failed to open budget database `{}`: {err}",
                self.db_path.display()
            ))
        })?;
        conn.busy_timeout(Duration::from_secs(5)).map_err(|err| {
            CoreError::InvalidConfig(format!("failed to set budget db timeout: {err}"))
        })?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS daily_usage (
                day TEXT PRIMARY KEY,
                tokens INTEGER NOT NULL,
                cost_micro_usd INTEGER NOT NULL
            );",
        )
        .map_err(|err| {
            CoreError::InvalidConfig(format!("failed to initialize budget table: {err}"))
        })?;
        Ok(conn)
    }

    fn today_key() -> String {
        Utc::now().format("%Y-%m-%d").to_string()
    }

    pub fn today_usage(&self) -> Result<(u64, u64), CoreError> {
        if !self.db_path.is_file() {
            return Ok((0, 0));
        }
        let conn = self.open()?;
        let day = Self::today_key();
        let mut stmt = conn
            .prepare("SELECT tokens, cost_micro_usd FROM daily_usage WHERE day = ?1")
            .map_err(|err| CoreError::InvalidConfig(format!("budget query failed: {err}")))?;
        let row = stmt.query_row(params![day], |r| {
            let tokens: i64 = r.get(0)?;
            let cost: i64 = r.get(1)?;
            Ok((
                u64::try_from(tokens).unwrap_or(0),
                u64::try_from(cost).unwrap_or(0),
            ))
        });
        match row {
            Ok(pair) => Ok(pair),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok((0, 0)),
            Err(err) => Err(CoreError::InvalidConfig(format!(
                "budget read failed: {err}"
            ))),
        }
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    pub fn check_budget(&self) -> Result<(), CoreError> {
        if !self.has_limits() {
            return Ok(());
        }
        let (tokens_used, cost_micro_usd) = self.today_usage()?;
        if let Some(max_tokens) = self.daily_max_tokens
            && tokens_used >= max_tokens
        {
            return Err(CoreError::QuotaExceeded(format!(
                "daily token quota reached ({tokens_used} / {max_tokens} tokens)"
            )));
        }
        if let Some(max_usd) = self.daily_max_usd {
            let limit_micro = if max_usd <= 0.0 {
                0
            } else {
                (max_usd * 1_000_000.0).round() as u64
            };
            if cost_micro_usd >= limit_micro {
                return Err(CoreError::QuotaExceeded(format!(
                    "daily USD quota reached (${:.6} / ${max_usd:.6})",
                    cost_micro_usd as f64 / 1_000_000.0
                )));
            }
        }
        Ok(())
    }

    pub fn record_usage(&self, tokens: u64, cost_micro_usd: u64) -> Result<(), CoreError> {
        if tokens == 0 && cost_micro_usd == 0 {
            return Ok(());
        }
        let conn = self.open()?;
        let day = Self::today_key();
        let tokens_i64 = i64::try_from(tokens).unwrap_or(i64::MAX);
        let cost_i64 = i64::try_from(cost_micro_usd).unwrap_or(i64::MAX);
        conn.execute(
            "INSERT INTO daily_usage (day, tokens, cost_micro_usd)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(day) DO UPDATE SET
               tokens = tokens + excluded.tokens,
               cost_micro_usd = cost_micro_usd + excluded.cost_micro_usd",
            params![day, tokens_i64, cost_i64],
        )
        .map_err(|err| CoreError::InvalidConfig(format!("budget write failed: {err}")))?;
        Ok(())
    }
}
