use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

use agent_core::ProfileConfig;
use anyhow::Result;

use crate::cli::SetupArgs;
use crate::config::CliPaths;

#[allow(clippy::too_many_lines)]
pub async fn execute_setup<W: Write>(
    args: &SetupArgs,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    let manager = paths.profile_manager();
    let profile_name = args
        .profile
        .clone()
        .unwrap_or_else(|| manager.active_profile_name());
    let profile = manager.create_profile(&profile_name)?;

    let mut cfg: ProfileConfig = profile.load_config()?;
    let mut secrets: BTreeMap<String, String> = profile.load_env_secrets()?;

    if args.non_interactive {
        if let Some(provider) = &args.provider {
            cfg.default_provider = Some(provider.clone());
        }
        if let Some(model) = &args.default_model {
            cfg.default_model = Some(model.clone());
        }
        if let Some(fast) = &args.fast_model {
            cfg.fast_model = Some(fast.clone());
        }
        if let Some(url) = &args.base_url {
            cfg.custom_base_url = Some(url.clone());
        }
        if let Some(max_tok) = args.daily_max_tokens {
            cfg.daily_max_tokens = Some(max_tok);
        }
        if let Some(max_usd) = args.daily_max_usd {
            cfg.daily_max_usd = Some(max_usd);
        }
        if let Some(key) = &args.api_key {
            let env_var =
                env_var_for_provider(cfg.default_provider.as_deref().unwrap_or("anthropic"));
            secrets.insert(env_var.to_owned(), key.clone());
        }
    } else {
        writeln!(
            out,
            "DarkHorse Setup Wizard (profile: `{}`)",
            profile.name()
        )?;
        let stdin = io::stdin();
        let mut reader = stdin.lock();

        let provider = prompt_line(
            &mut reader,
            out,
            "Provider [anthropic|openai|gemini|openai-compatible]",
            cfg.default_provider.as_deref().unwrap_or("anthropic"),
        )?;
        cfg.default_provider = Some(provider.clone());

        let env_var = env_var_for_provider(&provider);
        let key = prompt_line(
            &mut reader,
            out,
            &format!("BYOK API key for {env_var} (leave blank to keep existing)"),
            "",
        )?;
        if !key.is_empty() {
            secrets.insert(env_var.to_owned(), key);
        }

        if provider == "openai-compatible" {
            let base = prompt_line(
                &mut reader,
                out,
                "Custom OpenAI-compatible base URL",
                cfg.custom_base_url
                    .as_deref()
                    .unwrap_or("https://api.openai.com/v1"),
            )?;
            cfg.custom_base_url = Some(base);
        }

        let (fallback_default, fallback_fast) = default_models_for_provider(&provider);
        let suggested_default = cfg
            .default_model
            .as_deref()
            .filter(|m| model_matches_provider(m, &provider))
            .unwrap_or(fallback_default);
        let default_model = prompt_line(&mut reader, out, "Default model", suggested_default)?;
        cfg.default_model = Some(default_model);

        let suggested_fast = cfg
            .fast_model
            .as_deref()
            .filter(|m| model_matches_provider(m, &provider))
            .unwrap_or(fallback_fast);
        let fast_model = prompt_line(&mut reader, out, "Fast model", suggested_fast)?;
        cfg.fast_model = Some(fast_model);
    }

    profile.save_config(&cfg)?;
    if !secrets.is_empty() {
        profile.write_env_secrets(&secrets)?;
    }

    writeln!(
        out,
        "Saved profile `{}` config to {} and secrets to {}",
        profile.name(),
        profile.config_toml().display(),
        profile.env_file().display()
    )?;

    if !args.skip_smoke_check {
        let provider = cfg.default_provider.as_deref().unwrap_or("anthropic");
        let env_var = env_var_for_provider(provider);
        if secrets.contains_key(env_var) || std::env::var(env_var).is_ok() {
            writeln!(
                out,
                "Smoke check: BYOK credential `{env_var}` is configured."
            )?;
        } else {
            writeln!(
                out,
                "Smoke check warning: no BYOK key found for `{env_var}`; set it in {}",
                profile.env_file().display()
            )?;
        }
    }

    Ok(())
}

fn env_var_for_provider(provider: &str) -> &'static str {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" | "openai-compatible" => "OPENAI_API_KEY",
        "gemini" => "GEMINI_API_KEY",
        _ => "ANTHROPIC_API_KEY",
    }
}

fn default_models_for_provider(provider: &str) -> (&'static str, &'static str) {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" => ("gpt-4.1", "gpt-4.1-mini"),
        "gemini" => ("gemini-3.5-pro", "gemini-3.5-flash-lite"),
        "openai-compatible" => ("local-model", "local-model"),
        _ => ("claude-sonnet-4-20250514", "claude-3-5-haiku-latest"),
    }
}

fn model_matches_provider(model: &str, provider: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    if m.is_empty() {
        return false;
    }
    match provider.trim().to_ascii_lowercase().as_str() {
        "anthropic" => m.starts_with("claude"),
        "openai" => {
            m.starts_with("gpt-")
                || m.starts_with("o1")
                || m.starts_with("o3")
                || m.starts_with("o4")
        }
        "gemini" => m.starts_with("gemini"),
        _ => true,
    }
}

fn prompt_line<R: BufRead, W: Write>(
    reader: &mut R,
    out: &mut W,
    label: &str,
    default: &str,
) -> Result<String> {
    if default.is_empty() {
        write!(out, "{label}: ")?;
    } else {
        write!(out, "{label} [{default}]: ")?;
    }
    out.flush()?;
    let mut line = String::new();
    let _ = reader.read_line(&mut line)?;
    let trimmed = line.trim();
    if trimmed.is_empty() {
        Ok(default.to_owned())
    } else {
        Ok(trimmed.to_owned())
    }
}
