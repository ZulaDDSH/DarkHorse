use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use agent_core::matches_hook;
use agent_protocol::{
    HookDefinition, HookEvent, HookExecutionRecord, HookFailurePolicy, HookVerdictKind,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

use crate::error::HarnessError;

const MAX_HOOK_OUTPUT_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct HookInputContext<'a> {
    pub event: HookEvent,
    pub tool: &'a str,
    pub args: &'a Value,
    pub workspace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_summary: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct HookRunOutcome {
    pub records: Vec<HookExecutionRecord>,
    pub denied_reason: Option<String>,
    pub messages: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct HookVerdictPayload {
    verdict: Option<String>,
    message: Option<String>,
}

pub async fn run_lifecycle_hooks(
    hooks: &[HookDefinition],
    event: HookEvent,
    tool_name: &str,
    args: &Value,
    workspace: &Path,
    result_summary: Option<String>,
) -> Result<HookRunOutcome, HarnessError> {
    let target_path = args.get("path").and_then(Value::as_str);
    let mut outcome = HookRunOutcome::default();

    let payload = HookInputContext {
        event,
        tool: tool_name,
        args,
        workspace: workspace.to_string_lossy().into_owned(),
        result_summary,
    };
    let stdin_bytes = serde_json::to_vec(&payload)?;

    for hook in hooks {
        if !matches_hook(hook, event, tool_name, target_path) {
            continue;
        }
        let record = execute_single_hook(hook, event, tool_name, workspace, &stdin_bytes).await?;
        let is_denied = record.verdict == HookVerdictKind::Deny;
        let msg = record.message.clone();
        outcome.records.push(record);
        if let Some(m) = msg {
            if !m.trim().is_empty() {
                outcome.messages.push(m.clone());
                if is_denied && outcome.denied_reason.is_none() {
                    outcome.denied_reason = Some(m);
                }
            }
        }
        if is_denied {
            if outcome.denied_reason.is_none() {
                outcome.denied_reason = Some(format!("denied by hook `{}`", hook.name));
            }
            if event == HookEvent::PreToolUse {
                break;
            }
        }
    }

    Ok(outcome)
}

#[allow(clippy::too_many_lines)]
async fn execute_single_hook(
    hook: &HookDefinition,
    event: HookEvent,
    tool_name: &str,
    workspace: &Path,
    stdin_bytes: &[u8],
) -> Result<HookExecutionRecord, HarnessError> {
    let started = Instant::now();
    let timeout_ms = hook.timeout_ms.max(100);

    let mut cmd = Command::new(&hook.command);
    cmd.args(&hook.args)
        .current_dir(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            return handle_hook_failure(
                hook,
                event,
                tool_name,
                started,
                None,
                false,
                format!("failed to spawn hook command `{}`: {err}", hook.command),
            );
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_bytes).await;
        let _ = stdin.shutdown().await;
    }

    let waited = timeout(Duration::from_millis(timeout_ms), child.wait_with_output()).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let output = match waited {
        Ok(Ok(out)) => out,
        Ok(Err(err)) => {
            return handle_hook_failure(
                hook,
                event,
                tool_name,
                started,
                None,
                false,
                format!("hook execution error: {err}"),
            );
        }
        Err(_) => {
            return match hook.on_failure {
                HookFailurePolicy::Fail => Err(HarnessError::HookTimeout {
                    hook: hook.name.clone(),
                    timeout_ms,
                }),
                HookFailurePolicy::Deny => Ok(HookExecutionRecord {
                    hook_name: hook.name.clone(),
                    event,
                    tool_name: tool_name.to_owned(),
                    verdict: HookVerdictKind::Deny,
                    message: Some(format!(
                        "hook `{}` timed out after {timeout_ms}ms",
                        hook.name
                    )),
                    duration_ms,
                    exit_code: None,
                    timed_out: true,
                }),
                HookFailurePolicy::Warn | _ => Ok(HookExecutionRecord {
                    hook_name: hook.name.clone(),
                    event,
                    tool_name: tool_name.to_owned(),
                    verdict: HookVerdictKind::Message,
                    message: Some(format!(
                        "hook `{}` timed out after {timeout_ms}ms",
                        hook.name
                    )),
                    duration_ms,
                    exit_code: None,
                    timed_out: true,
                }),
            };
        }
    };

    let stdout_str = bounded_utf8(&output.stdout);
    let stderr_str = bounded_utf8(&output.stderr);
    let exit_code = output.status.code();

    if let Ok(parsed) = serde_json::from_str::<HookVerdictPayload>(stdout_str.trim()) {
        if let Some(verdict_str) = parsed.verdict.as_deref() {
            let verdict = match verdict_str.trim().to_ascii_lowercase().as_str() {
                "deny" | "block" => HookVerdictKind::Deny,
                "message" | "warn" => HookVerdictKind::Message,
                _ => HookVerdictKind::Allow,
            };
            return Ok(HookExecutionRecord {
                hook_name: hook.name.clone(),
                event,
                tool_name: tool_name.to_owned(),
                verdict,
                message: parsed.message,
                duration_ms,
                exit_code,
                timed_out: false,
            });
        }
    }

    if output.status.success() {
        let msg = if stdout_str.trim().is_empty() {
            None
        } else {
            Some(stdout_str.trim().to_owned())
        };
        let verdict = if msg.is_some() {
            HookVerdictKind::Message
        } else {
            HookVerdictKind::Allow
        };
        return Ok(HookExecutionRecord {
            hook_name: hook.name.clone(),
            event,
            tool_name: tool_name.to_owned(),
            verdict,
            message: msg,
            duration_ms,
            exit_code,
            timed_out: false,
        });
    }

    let detail = if !stderr_str.trim().is_empty() {
        stderr_str.trim().to_owned()
    } else if !stdout_str.trim().is_empty() {
        stdout_str.trim().to_owned()
    } else {
        format!("hook `{}` exited with status {exit_code:?}", hook.name)
    };
    handle_hook_failure(hook, event, tool_name, started, exit_code, false, detail)
}

fn handle_hook_failure(
    hook: &HookDefinition,
    event: HookEvent,
    tool_name: &str,
    started: Instant,
    exit_code: Option<i32>,
    timed_out: bool,
    reason: String,
) -> Result<HookExecutionRecord, HarnessError> {
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match hook.on_failure {
        HookFailurePolicy::Fail => Err(HarnessError::HookFailed {
            hook: hook.name.clone(),
            reason,
        }),
        HookFailurePolicy::Deny => Ok(HookExecutionRecord {
            hook_name: hook.name.clone(),
            event,
            tool_name: tool_name.to_owned(),
            verdict: HookVerdictKind::Deny,
            message: Some(reason),
            duration_ms,
            exit_code,
            timed_out,
        }),
        HookFailurePolicy::Warn | _ => Ok(HookExecutionRecord {
            hook_name: hook.name.clone(),
            event,
            tool_name: tool_name.to_owned(),
            verdict: HookVerdictKind::Message,
            message: Some(reason),
            duration_ms,
            exit_code,
            timed_out,
        }),
    }
}

fn bounded_utf8(bytes: &[u8]) -> String {
    let slice = if bytes.len() > MAX_HOOK_OUTPUT_BYTES {
        &bytes[..MAX_HOOK_OUTPUT_BYTES]
    } else {
        bytes
    };
    String::from_utf8_lossy(slice).into_owned()
}
