use std::collections::BTreeSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_harness::HarnessError;
use agent_protocol::{AccessMode, ApprovalDecision, HarnessEvent, ThreadCreateParams, TurnId};
use anyhow::Result;
use serde::Serialize;

use crate::cli::{ApprovalModeArg, OutputFormatArg, ProviderArg, ProviderFlags};
use crate::commands::runtime::{OverflowWarning, RuntimeProfileOptions, build_runtime_for_profile};
use crate::config::{CliPaths, env_var_for_provider_arg, parse_provider_arg};

pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_RUNTIME_ERROR: i32 = 1;
pub const EXIT_APPROVAL_REQUIRED: i32 = 2;
pub const EXIT_QUOTA_EXCEEDED: i32 = 3;

#[derive(Debug, Clone, Default, Serialize)]
pub struct HeadlessUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cost_micro_usd: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HeadlessJsonResult {
    pub thread_id: String,
    pub status: String,
    pub response: String,
    pub usage: HeadlessUsage,
    pub cache_hit_rate: f64,
    pub files_touched: Vec<String>,
    pub warnings: Vec<String>,
    pub exit_reason: String,
}

#[derive(Debug, Clone)]
pub struct HeadlessOptions {
    pub prompt: String,
    pub project: PathBuf,
    pub profile: Option<String>,
    pub provider: Option<ProviderArg>,
    pub model: Option<String>,
    pub output_format: OutputFormatArg,
    pub max_turns: Option<usize>,
    pub approval_mode: ApprovalModeArg,
}

#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
pub async fn execute_headless<W: Write + Send + 'static>(
    opts: &HeadlessOptions,
    paths: &CliPaths,
    out: Arc<Mutex<W>>,
) -> Result<i32> {
    let profile_mgr = paths.profile_manager();
    let profile_paths = profile_mgr.resolve_profile(opts.profile.as_deref())?;
    let profile_cfg = profile_paths.load_config()?;
    let profile_secrets = profile_paths.load_env_secrets()?;

    let resolved_provider = opts
        .provider
        .or_else(|| {
            profile_cfg
                .default_provider
                .as_deref()
                .and_then(parse_provider_arg)
        })
        .unwrap_or(ProviderArg::Anthropic);
    let profile_api_key = profile_secrets
        .get(env_var_for_provider_arg(resolved_provider))
        .cloned();

    let flags = ProviderFlags {
        workspace: opts.project.clone(),
        provider: resolved_provider,
        model: opts.model.clone().or(profile_cfg.default_model),
        auth_mode: None,
        api_key: profile_api_key,
        base_url: profile_cfg.custom_base_url,
        allow_network: false,
        context_window: None,
    };

    let runtime = build_runtime_for_profile(
        &flags,
        paths,
        1,
        RuntimeProfileOptions {
            profile: opts.profile.as_deref(),
            max_tool_steps: opts.max_turns,
        },
    )
    .await?;
    if opts.approval_mode == ApprovalModeArg::AutoReadOnly {
        runtime.set_access_mode(AccessMode::ReadOnly);
    }

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("headless".to_owned()),
        workspace_dir: Some(opts.project.to_string_lossy().into_owned()),
        model: flags.model.clone(),
        session_id: None,
    })?;

    let mut rx = runtime.subscribe();
    let approvals = Arc::clone(runtime.approvals());
    let stream_out = Arc::clone(&out);
    let stream_ndjson = opts.output_format == OutputFormatArg::StreamJson;

    let usage_acc = Arc::new(Mutex::new(HeadlessUsage::default()));
    let usage_clone = Arc::clone(&usage_acc);
    let files_acc = Arc::new(Mutex::new(BTreeSet::<String>::new()));
    let files_clone = Arc::clone(&files_acc);
    let approval_blocked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let approval_blocked_clone = Arc::clone(&approval_blocked);

    let listener = tokio::spawn(async move {
        let mut overflow = OverflowWarning::default();
        let mut warnings = Vec::new();
        loop {
            match rx.recv().await {
                Ok(event) => {
                    if let Some(warning) = overflow.observe(&event) {
                        warnings.push(warning);
                    }
                    if stream_ndjson {
                        if let Ok(line) = serde_json::to_string(&event) {
                            if let Ok(mut guard) = stream_out.lock() {
                                let _ = writeln!(guard, "{line}");
                                let _ = guard.flush();
                            }
                        }
                    }
                    match &event {
                        HarnessEvent::ApprovalRequested { request, .. } => {
                            approval_blocked_clone.store(true, std::sync::atomic::Ordering::SeqCst);
                            let _ = approvals.resolve(
                                &request.id,
                                ApprovalDecision::Deny {
                                    reason: Some(
                                        "approval required in headless fail mode".to_owned(),
                                    ),
                                },
                            );
                        }
                        HarnessEvent::UsageUpdated {
                            input_tokens,
                            output_tokens,
                            cache_read_input_tokens,
                            cost_micro_usd,
                            ..
                        } => {
                            if let Ok(mut u) = usage_clone.lock() {
                                u.input_tokens = u.input_tokens.saturating_add(*input_tokens);
                                u.output_tokens = u.output_tokens.saturating_add(*output_tokens);
                                u.cache_read_input_tokens = u
                                    .cache_read_input_tokens
                                    .saturating_add(*cache_read_input_tokens);
                                u.cost_micro_usd =
                                    u.cost_micro_usd.saturating_add(cost_micro_usd.unwrap_or(0));
                            }
                        }
                        HarnessEvent::ToolCallStarted {
                            tool_name,
                            arguments,
                            ..
                        } if matches!(tool_name.as_str(), "write_file" | "edit_file") => {
                            if let Some(path) = arguments.get("path").and_then(|v| v.as_str()) {
                                if let Ok(mut f) = files_clone.lock() {
                                    f.insert(path.to_owned());
                                }
                            }
                        }
                        HarnessEvent::TurnCompleted { .. } | HarnessEvent::TurnFailed { .. } => {
                            break;
                        }
                        _ => {}
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
        warnings
    });

    let access_override = if opts.approval_mode == ApprovalModeArg::AutoReadOnly {
        Some(AccessMode::ReadOnly)
    } else {
        None
    };

    let turn_res = runtime
        .run_turn_with_access_mode(
            &thread.thread_id,
            &TurnId::new_v4(),
            opts.prompt.clone(),
            flags.model.clone(),
            None,
            access_override,
        )
        .await;

    let warnings = listener.await.unwrap_or_default();

    let was_approval_blocked = approval_blocked.load(std::sync::atomic::Ordering::SeqCst);
    let usage = usage_acc.lock().map(|g| g.clone()).unwrap_or_default();
    let files_touched: Vec<String> = files_acc
        .lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default();
    let cache_hit_rate = if usage.input_tokens > 0 {
        usage.cache_read_input_tokens as f64 / usage.input_tokens as f64
    } else {
        0.0
    };

    let (exit_code, status, response, exit_reason) = match turn_res {
        Ok(_) if was_approval_blocked => (
            EXIT_APPROVAL_REQUIRED,
            "approval_required".to_owned(),
            String::new(),
            "approval required in headless fail mode".to_owned(),
        ),
        Ok(text) => (
            EXIT_SUCCESS,
            "completed".to_owned(),
            text,
            "completed".to_owned(),
        ),
        Err(HarnessError::ApprovalDenied { .. }) => (
            EXIT_APPROVAL_REQUIRED,
            "approval_required".to_owned(),
            String::new(),
            "approval required in headless fail mode".to_owned(),
        ),
        Err(err) if err.to_string().to_ascii_lowercase().contains("quota") => (
            EXIT_QUOTA_EXCEEDED,
            "quota_exceeded".to_owned(),
            String::new(),
            err.to_string(),
        ),
        Err(err) => (
            EXIT_RUNTIME_ERROR,
            "failed".to_owned(),
            String::new(),
            err.to_string(),
        ),
    };

    match opts.output_format {
        OutputFormatArg::Text => {
            for warning in &warnings {
                let _ = writeln!(std::io::stderr(), "{warning}");
            }
            if let Ok(mut guard) = out.lock() {
                if !response.is_empty() {
                    writeln!(guard, "{response}")?;
                }
            }
        }
        OutputFormatArg::Json => {
            let payload = HeadlessJsonResult {
                thread_id: thread.thread_id.to_string(),
                status,
                response,
                usage,
                cache_hit_rate,
                files_touched,
                warnings,
                exit_reason,
            };
            if let Ok(mut guard) = out.lock() {
                writeln!(guard, "{}", serde_json::to_string_pretty(&payload)?)?;
            }
        }
        OutputFormatArg::StreamJson => {}
    }

    Ok(exit_code)
}
