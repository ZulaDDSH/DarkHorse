mod gate;

pub use gate::{HookCall, HookGate, HookJournal, ProjectHookApprovals};

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use agent_core::matches_hook;
use agent_protocol::{
    HookDefinition, HookEvent, HookExecutionRecord, HookFailurePolicy, HookVerdictKind,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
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

#[derive(Debug, Default)]
pub struct HookRunOutcome {
    pub records: Vec<HookExecutionRecord>,
    pub denied_reason: Option<String>,
    pub messages: Vec<String>,
    pub terminal_error: Option<HarnessError>,
}

struct SingleHookOutcome {
    record: HookExecutionRecord,
    fatal_error: Option<HarnessError>,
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
        let single = execute_single_hook(hook, event, tool_name, workspace, &stdin_bytes).await;
        let is_denied = single.record.verdict == HookVerdictKind::Deny;
        let msg = single.record.message.clone();
        outcome.records.push(single.record);
        if let Some(err) = single.fatal_error {
            outcome.terminal_error = Some(err);
            break;
        }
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

async fn read_bounded_stream<R: AsyncRead + Unpin>(
    mut reader: Option<R>,
    limit: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
    let Some(mut r) = reader.take() else {
        return Ok((Vec::new(), false));
    };
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut buf = [0u8; 4096];
    loop {
        let n = r.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        if kept.len() < limit {
            let take = (limit - kept.len()).min(n);
            kept.extend_from_slice(&buf[..take]);
            if take < n {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    Ok((kept, truncated))
}

#[cfg(windows)]
fn kill_hook_process_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let pid_str = pid.to_string();
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(windows))]
fn kill_hook_process_tree(pid: u32) {
    let group_target = format!("-{pid}");
    let pid_str = pid.to_string();
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &group_target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    std::thread::sleep(Duration::from_millis(100));
    let _ = std::process::Command::new("kill")
        .args(["-KILL", &group_target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = std::process::Command::new("kill")
        .args(["-KILL", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

struct HookProcessGuard {
    pid: Option<u32>,
}

impl HookProcessGuard {
    fn new(pid: Option<u32>) -> Self {
        Self { pid }
    }

    fn disarm(&mut self) {
        self.pid = None;
    }

    fn kill_now(&mut self) {
        if let Some(pid) = self.pid.take() {
            kill_hook_process_tree(pid);
        }
    }
}

impl Drop for HookProcessGuard {
    fn drop(&mut self) {
        self.kill_now();
    }
}

#[allow(clippy::too_many_lines)]
async fn execute_single_hook(
    hook: &HookDefinition,
    event: HookEvent,
    tool_name: &str,
    workspace: &Path,
    stdin_bytes: &[u8],
) -> SingleHookOutcome {
    let started = Instant::now();
    let timeout_ms = hook.timeout_ms.max(100);

    let mut cmd = Command::new(&hook.command);
    cmd.args(&hook.args)
        .current_dir(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);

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

    let mut proc_guard = HookProcessGuard::new(child.id());

    let mut stdin_pipe = child.stdin.take();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let waited = {
        let child_ref = &mut child;
        let run_io = async move {
            let write_fut = async move {
                if let Some(mut stdin) = stdin_pipe.take() {
                    stdin.write_all(stdin_bytes).await?;
                    stdin.shutdown().await?;
                }
                Ok::<(), std::io::Error>(())
            };
            let stdout_fut = read_bounded_stream(stdout_pipe, MAX_HOOK_OUTPUT_BYTES);
            let stderr_fut = read_bounded_stream(stderr_pipe, MAX_HOOK_OUTPUT_BYTES);
            let (write_res, stdout_res, stderr_res) =
                tokio::join!(write_fut, stdout_fut, stderr_fut);
            let status = child_ref.wait().await?;
            Ok::<_, std::io::Error>((write_res, stdout_res?, stderr_res?, status))
        };
        timeout(Duration::from_millis(timeout_ms), run_io).await
    };
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let (write_res, (stdout_bytes, stdout_truncated), (stderr_bytes, _stderr_truncated), status) =
        match waited {
            Ok(Ok(tuple)) => {
                proc_guard.disarm();
                tuple
            }
            Ok(Err(err)) => {
                proc_guard.kill_now();
                let _ = timeout(Duration::from_secs(2), child.wait()).await;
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
                proc_guard.kill_now();
                let _ = timeout(Duration::from_secs(2), child.wait()).await;
                let msg = format!("hook `{}` timed out after {timeout_ms}ms", hook.name);
                return match hook.on_failure {
                    HookFailurePolicy::Fail => SingleHookOutcome {
                        record: HookExecutionRecord {
                            hook_name: hook.name.clone(),
                            event,
                            tool_name: tool_name.to_owned(),
                            verdict: HookVerdictKind::Deny,
                            message: Some(msg),
                            duration_ms,
                            exit_code: None,
                            timed_out: true,
                        },
                        fatal_error: Some(HarnessError::HookTimeout {
                            hook: hook.name.clone(),
                            timeout_ms,
                        }),
                    },
                    HookFailurePolicy::Deny => SingleHookOutcome {
                        record: HookExecutionRecord {
                            hook_name: hook.name.clone(),
                            event,
                            tool_name: tool_name.to_owned(),
                            verdict: HookVerdictKind::Deny,
                            message: Some(msg),
                            duration_ms,
                            exit_code: None,
                            timed_out: true,
                        },
                        fatal_error: None,
                    },
                    HookFailurePolicy::Warn | _ => SingleHookOutcome {
                        record: HookExecutionRecord {
                            hook_name: hook.name.clone(),
                            event,
                            tool_name: tool_name.to_owned(),
                            verdict: HookVerdictKind::Message,
                            message: Some(msg),
                            duration_ms,
                            exit_code: None,
                            timed_out: true,
                        },
                        fatal_error: None,
                    },
                };
            }
        };

    let stdout_str = bounded_utf8(&stdout_bytes);
    let stderr_str = bounded_utf8(&stderr_bytes);
    let exit_code = status.code();

    if let Err(err) = write_res
        && err.kind() != std::io::ErrorKind::BrokenPipe
    {
        return handle_hook_failure(
            hook,
            event,
            tool_name,
            started,
            exit_code,
            false,
            format!("hook stdin write failed: {err}"),
        );
    }

    if stdout_truncated {
        return handle_hook_failure(
            hook,
            event,
            tool_name,
            started,
            exit_code,
            false,
            format!("hook stdout exceeded {MAX_HOOK_OUTPUT_BYTES} bytes and was truncated"),
        );
    }

    if let Ok(parsed) = serde_json::from_str::<HookVerdictPayload>(stdout_str.trim()) {
        if let Some(verdict_str) = parsed.verdict.as_deref() {
            let verdict = match verdict_str.trim().to_ascii_lowercase().as_str() {
                "allow" => HookVerdictKind::Allow,
                "deny" | "block" => HookVerdictKind::Deny,
                "message" | "warn" => HookVerdictKind::Message,
                other => {
                    return handle_hook_failure(
                        hook,
                        event,
                        tool_name,
                        started,
                        exit_code,
                        false,
                        format!("hook returned unknown verdict `{other}`"),
                    );
                }
            };
            return SingleHookOutcome {
                record: HookExecutionRecord {
                    hook_name: hook.name.clone(),
                    event,
                    tool_name: tool_name.to_owned(),
                    verdict,
                    message: parsed.message,
                    duration_ms,
                    exit_code,
                    timed_out: false,
                },
                fatal_error: None,
            };
        }
    }

    if status.success() {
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
        return SingleHookOutcome {
            record: HookExecutionRecord {
                hook_name: hook.name.clone(),
                event,
                tool_name: tool_name.to_owned(),
                verdict,
                message: msg,
                duration_ms,
                exit_code,
                timed_out: false,
            },
            fatal_error: None,
        };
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
) -> SingleHookOutcome {
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match hook.on_failure {
        HookFailurePolicy::Fail => SingleHookOutcome {
            record: HookExecutionRecord {
                hook_name: hook.name.clone(),
                event,
                tool_name: tool_name.to_owned(),
                verdict: HookVerdictKind::Deny,
                message: Some(reason.clone()),
                duration_ms,
                exit_code,
                timed_out,
            },
            fatal_error: Some(HarnessError::HookFailed {
                hook: hook.name.clone(),
                reason,
            }),
        },
        HookFailurePolicy::Deny => SingleHookOutcome {
            record: HookExecutionRecord {
                hook_name: hook.name.clone(),
                event,
                tool_name: tool_name.to_owned(),
                verdict: HookVerdictKind::Deny,
                message: Some(reason),
                duration_ms,
                exit_code,
                timed_out,
            },
            fatal_error: None,
        },
        HookFailurePolicy::Warn | _ => SingleHookOutcome {
            record: HookExecutionRecord {
                hook_name: hook.name.clone(),
                event,
                tool_name: tool_name.to_owned(),
                verdict: HookVerdictKind::Message,
                message: Some(reason),
                duration_ms,
                exit_code,
                timed_out,
            },
            fatal_error: None,
        },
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
