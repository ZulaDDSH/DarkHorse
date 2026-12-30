use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use agent_protocol::{AccessMode, ProviderKind};
use async_trait::async_trait;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

use super::{
    CompletionRequest, LlmProvider, MessageRole, ProviderEventStream, StreamEvent, TokenUsage,
};
use crate::error::CoreError;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CliStreamFormat {
    PlainText,
    OpenCodeJson,
    ClaudeStreamJson,
}

pub type OpenCodeSessionMap = Arc<Mutex<HashMap<String, (String, usize)>>>;
pub type OpenCodeSessionSlot = (OpenCodeSessionMap, String, usize);
pub type ClaudeStepUsage = (u64, u64, u64, u64);

#[derive(Debug)]
pub struct TempFileGuard(Option<PathBuf>);

impl TempFileGuard {
    pub fn path(&self) -> Option<&Path> {
        self.0.as_deref()
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub trait CliProcessGuard: Send + 'static {
    fn disarm(&mut self);
}

impl CliProcessGuard for () {
    fn disarm(&mut self) {}
}

struct CliTreeGuard {
    pid: Option<u32>,
}

impl CliTreeGuard {
    fn new(pid: u32) -> Self {
        Self { pid: Some(pid) }
    }
}

impl CliProcessGuard for CliTreeGuard {
    fn disarm(&mut self) {
        self.pid = None;
    }
}

impl Drop for CliTreeGuard {
    fn drop(&mut self) {
        if let Some(pid) = self.pid.take() {
            kill_process_tree(pid);
        }
    }
}

#[cfg(windows)]
fn kill_process_tree(pid: u32) {
    use std::os::windows::process::CommandExt as _;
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
fn kill_process_tree(pid: u32) {
    let targets = [format!("-{pid}"), pid.to_string()];
    for target in &targets {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", "--", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    for target in &targets {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

const MAX_CLI_IDENTIFIER_LEN: usize = 256;

/// Model and session ids are passed through `cmd /C` on Windows, so only a
/// conservative charset without whitespace or cmd.exe metacharacters is accepted.
pub fn is_safe_cli_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_CLI_IDENTIFIER_LEN
        && !value.starts_with('-')
        && value.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '.' | '_' | ':' | '/' | '@' | '+' | '-' | '[' | ']')
        })
}

pub fn ensure_safe_cli_identifier(kind: &str, value: &str) -> Result<(), CoreError> {
    if is_safe_cli_identifier(value) {
        Ok(())
    } else {
        Err(CoreError::InvalidConfig(format!(
            "{kind} `{}` contains characters that are not allowed for CLI providers",
            value.escape_debug()
        )))
    }
}

fn map_claude_cli_effort(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "fast" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" => Some("xhigh"),
        "max" | "ultracode" | "ultrathink" => Some("max"),
        _ => None,
    }
}

fn map_opencode_cli_variant(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => Some("none"),
        "minimal" => Some("minimal"),
        "fast" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" => Some("xhigh"),
        "max" | "ultracode" | "ultrathink" => Some("max"),
        _ => None,
    }
}

fn map_codex_cli_effort(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => Some("none"),
        "minimal" => Some("minimal"),
        "fast" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" | "max" | "ultracode" | "ultrathink" => Some("xhigh"),
        _ => None,
    }
}

pub fn extract_cli_prompt(request: &CompletionRequest) -> String {
    let user_msgs: Vec<_> = request
        .messages
        .iter()
        .filter(|m| m.role == MessageRole::User && !m.content.trim().is_empty())
        .collect();
    let non_system_count = request
        .messages
        .iter()
        .filter(|m| m.role != MessageRole::System && !m.content.trim().is_empty())
        .count();
    if non_system_count <= 1
        && let Some(only) = user_msgs.last()
    {
        return only.content.trim().to_owned();
    }
    let mut lines = Vec::new();
    for msg in &request.messages {
        let body = msg.content.trim();
        if body.is_empty() {
            continue;
        }
        let role = match msg.role {
            MessageRole::System => "System",
            MessageRole::User => "User",
            MessageRole::Assistant => "Assistant",
            MessageRole::Tool => "Tool",
            _ => "Message",
        };
        lines.push(format!("{role}: {body}"));
    }
    lines.join("\n\n")
}

fn resolve_request_cwd(workspace_dir: &Path, request: &CompletionRequest) -> PathBuf {
    if let Some(sys) = request.system.as_deref() {
        for line in sys.lines() {
            if let Some(rest) = line.trim().strip_prefix("Working directory:") {
                let candidate = PathBuf::from(rest.trim());
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }
    workspace_dir.to_path_buf()
}

fn usd_to_micro_usd(usd: f64) -> Option<u64> {
    if !usd.is_finite() || usd < 0.0 {
        return None;
    }
    let scaled = (usd * 1_000_000.0).round();
    if scaled < 0.0 {
        return Some(0);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(scaled as u64)
}

pub fn parse_opencode_line(
    line: &str,
    captured_session_id: &mut Option<String>,
) -> Vec<StreamEvent> {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    if captured_session_id.is_none()
        && let Some(sid) = value.get("sessionID").and_then(Value::as_str)
        && !sid.trim().is_empty()
    {
        *captured_session_id = Some(sid.trim().to_owned());
    }
    let Some(kind) = value.get("type").and_then(Value::as_str) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match kind {
        "text" => {
            if let Some(text) = value.pointer("/part/text").and_then(Value::as_str)
                && !text.is_empty()
            {
                out.push(StreamEvent::TextDelta(text.to_owned()));
            }
        }
        "step_finish" => {
            if let Some(tokens) = value.pointer("/part/tokens") {
                let uncached_in = tokens.get("input").and_then(Value::as_u64).unwrap_or(0);
                let output = tokens.get("output").and_then(Value::as_u64).unwrap_or(0);
                let cache_read = tokens
                    .pointer("/cache/read")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cache_write = tokens
                    .pointer("/cache/write")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let total_in = tokens
                    .get("total")
                    .and_then(Value::as_u64)
                    .map_or_else(
                        || {
                            uncached_in
                                .saturating_add(cache_read)
                                .saturating_add(cache_write)
                        },
                        |t| t.saturating_sub(output),
                    )
                    .max(uncached_in)
                    .max(cache_read);
                let total = tokens
                    .get("total")
                    .and_then(Value::as_u64)
                    .unwrap_or_else(|| total_in.saturating_add(output));
                let cost_micro_usd = value
                    .pointer("/part/cost")
                    .and_then(Value::as_f64)
                    .and_then(usd_to_micro_usd);
                out.push(StreamEvent::Usage(TokenUsage {
                    input_tokens: total_in,
                    output_tokens: output,
                    total_tokens: total,
                    cache_read_input_tokens: cache_read,
                    cache_creation_input_tokens: cache_write,
                    cost_micro_usd,
                }));
            }
        }
        _ => {}
    }
    out
}

#[allow(clippy::too_many_lines)]
pub fn parse_claude_line(
    line: &str,
    saw_stream_deltas: &mut bool,
    last_step_usage: &mut Option<ClaudeStepUsage>,
) -> Vec<Result<StreamEvent, CoreError>> {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let Some(kind) = value.get("type").and_then(Value::as_str) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match kind {
        "stream_event" => {
            if value.pointer("/event/type").and_then(Value::as_str) == Some("content_block_delta")
                && value.pointer("/event/delta/type").and_then(Value::as_str) == Some("text_delta")
                && let Some(text) = value.pointer("/event/delta/text").and_then(Value::as_str)
                && !text.is_empty()
            {
                *saw_stream_deltas = true;
                out.push(Ok(StreamEvent::TextDelta(text.to_owned())));
            }
        }
        "assistant" => {
            let is_api_error = value
                .get("is_api_error_message")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || value.get("error").is_some_and(|v| !v.is_null());
            if let Some(usage) = value.pointer("/message/usage") {
                let uncached_in = usage
                    .get("input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let output = usage
                    .get("output_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cache_read = usage
                    .get("cache_read_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cache_create = usage
                    .get("cache_creation_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if uncached_in > 0 || cache_read > 0 || cache_create > 0 || output > 0 {
                    *last_step_usage = Some((uncached_in, output, cache_read, cache_create));
                }
            }
            if !is_api_error
                && !*saw_stream_deltas
                && let Some(blocks) = value.pointer("/message/content").and_then(Value::as_array)
            {
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) == Some("text")
                        && let Some(text) = block.get("text").and_then(Value::as_str)
                        && !text.is_empty()
                    {
                        *saw_stream_deltas = true;
                        out.push(Ok(StreamEvent::TextDelta(text.to_owned())));
                    }
                }
            }
        }
        "result" => {
            let is_error = value
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if is_error {
                let status = value
                    .get("api_error_status")
                    .and_then(Value::as_u64)
                    .and_then(|code| u16::try_from(code).ok())
                    .unwrap_or(500);
                let message = value
                    .get("result")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .or_else(|| {
                        let errors: Vec<&str> = value
                            .get("errors")
                            .and_then(Value::as_array)?
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .collect();
                        (!errors.is_empty()).then(|| errors.join("; "))
                    })
                    .unwrap_or_else(|| "Claude CLI returned an error".to_owned());
                out.push(Err(CoreError::ProviderApi {
                    provider: "claude".to_owned(),
                    status,
                    message,
                }));
                return out;
            }
            if !*saw_stream_deltas
                && let Some(result_text) = value.get("result").and_then(Value::as_str)
                && !result_text.is_empty()
            {
                out.push(Ok(StreamEvent::TextDelta(result_text.to_owned())));
            }
            let usage_tuple = (*last_step_usage).or_else(|| {
                value.get("usage").map(|usage| {
                    (
                        usage
                            .get("input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        usage
                            .get("output_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        usage
                            .get("cache_read_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        usage
                            .get("cache_creation_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                    )
                })
            });
            if let Some((uncached_in, output, cache_read, cache_create)) = usage_tuple {
                let total_in = uncached_in
                    .saturating_add(cache_read)
                    .saturating_add(cache_create);
                let cost_micro_usd = value
                    .get("total_cost_usd")
                    .and_then(Value::as_f64)
                    .and_then(usd_to_micro_usd);
                out.push(Ok(StreamEvent::Usage(TokenUsage {
                    input_tokens: total_in,
                    output_tokens: output,
                    total_tokens: total_in.saturating_add(output),
                    cache_read_input_tokens: cache_read,
                    cache_creation_input_tokens: cache_create,
                    cost_micro_usd,
                })));
            }
        }
        _ => {}
    }
    out
}

fn private_temp_dir() -> Result<PathBuf, CoreError> {
    let dir = directories::ProjectDirs::from("dev", "darkhorse", "DarkHorse")
        .map_or_else(std::env::temp_dir, |dirs| dirs.cache_dir().join("tmp"));
    std::fs::create_dir_all(&dir).map_err(|err| {
        CoreError::InvalidConfig(format!(
            "failed to create private temporary directory for Claude system prompt: {err}"
        ))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

pub fn write_temp_system_prompt(system: &str) -> Result<Option<TempFileGuard>, CoreError> {
    use std::io::Write as _;

    let trimmed = system.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let dir = private_temp_dir()?;
    let path = dir.join(format!("darkhorse-claude-sys-{}.txt", uuid::Uuid::new_v4()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path).map_err(|err| {
        CoreError::InvalidConfig(format!(
            "failed to create temporary Claude system prompt file: {err}"
        ))
    })?;
    let guard = TempFileGuard(Some(path));
    file.write_all(trimmed.as_bytes()).map_err(|err| {
        CoreError::InvalidConfig(format!(
            "failed to write temporary Claude system prompt file: {err}"
        ))
    })?;
    Ok(Some(guard))
}

pub fn build_claude_cli_args(
    model: &str,
    request: &CompletionRequest,
    system_prompt_path: Option<&Path>,
) -> Vec<String> {
    let mut claude_args = vec![
        "-p".to_owned(),
        "--output-format".to_owned(),
        "stream-json".to_owned(),
        "--verbose".to_owned(),
        "--include-partial-messages".to_owned(),
        "--no-session-persistence".to_owned(),
        "--model".to_owned(),
        model.to_owned(),
    ];
    let is_read_only =
        request.tools.is_empty() || matches!(request.access_mode, Some(AccessMode::ReadOnly));
    if is_read_only {
        claude_args.push("--tools".to_owned());
        claude_args.push(String::new());
        claude_args.push("--disallowedTools".to_owned());
        claude_args.push("mcp__*".to_owned());
    } else if matches!(
        request.access_mode,
        Some(AccessMode::WorkspaceWrite | AccessMode::FullAccess)
    ) {
        claude_args.push("--permission-mode".to_owned());
        claude_args.push("bypassPermissions".to_owned());
    }
    if let Some(path) = system_prompt_path {
        claude_args.push("--append-system-prompt-file".to_owned());
        claude_args.push(path.display().to_string());
    }
    if let Some(effort) = map_claude_cli_effort(request.reasoning_effort.as_deref()) {
        claude_args.push("--effort".to_owned());
        claude_args.push(effort.to_owned());
    }
    claude_args
}

pub fn build_cli_command(bin: &str, args: &[String], cwd: &Path) -> Command {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(bin).args(args);
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(bin);
        c.args(args);
        c
    };
    cmd.current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cmd
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub fn stream_cli_command<G, F>(
    bin: &str,
    args: &[String],
    prompt_stdin: String,
    cwd: &Path,
    provider_label: &str,
    format: CliStreamFormat,
    opencode_session_slot: Option<OpenCodeSessionSlot>,
    temp_file_guard: Option<TempFileGuard>,
    make_guard: F,
) -> Result<ProviderEventStream, CoreError>
where
    G: CliProcessGuard,
    F: FnOnce(u32) -> G + Send + 'static,
{
    let mut cmd = build_cli_command(bin, args, cwd);
    let mut child = cmd.spawn().map_err(|err| {
        CoreError::InvalidConfig(format!(
            "failed to launch {provider_label} CLI (`{bin}`): {err}"
        ))
    })?;
    let mut proc_guard = make_guard(child.id().unwrap_or(0));
    let stdin_pipe = child.stdin.take();
    let Some(mut stdout) = child.stdout.take() else {
        return Err(CoreError::InvalidConfig(format!(
            "{provider_label} CLI did not expose stdout"
        )));
    };
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::channel::<Result<StreamEvent, CoreError>>(64);
    let provider_name = provider_label.to_owned();

    tokio::spawn(async move {
        let _temp_file_guard = temp_file_guard;
        if let Some(mut stdin) = stdin_pipe {
            tokio::spawn(async move {
                let _ = stdin.write_all(prompt_stdin.as_bytes()).await;
                let _ = stdin.write_all(b"\n").await;
                let _ = stdin.shutdown().await;
            });
        }
        let stderr_task = tokio::spawn(async move {
            let mut err_buf = Vec::new();
            if let Some(err_pipe) = stderr {
                let mut limited = err_pipe.take(
                    u64::try_from(crate::truncation::DEFAULT_RING_BUFFER_BYTES).unwrap_or(65_536),
                );
                let _ = limited.read_to_end(&mut err_buf).await;
            }
            String::from_utf8_lossy(&err_buf).trim().to_owned()
        });

        let mut emitted_any = false;
        let mut emitted_error = false;
        match format {
            CliStreamFormat::PlainText => {
                let mut buf = [0u8; 4096];
                loop {
                    let read_res = tokio::select! {
                        biased;
                        () = tx.closed() => {
                            let _ = child.kill().await;
                            return;
                        }
                        res = stdout.read(&mut buf) => res,
                    };
                    match read_res {
                        Ok(0) => break,
                        Ok(n) => {
                            let chunk = String::from_utf8_lossy(&buf[..n]).into_owned();
                            if !chunk.is_empty() {
                                emitted_any = true;
                                if tx.send(Ok(StreamEvent::TextDelta(chunk))).await.is_err() {
                                    let _ = child.kill().await;
                                    return;
                                }
                            }
                        }
                        Err(err) => {
                            let _ = tx
                                .send(Err(CoreError::InvalidConfig(format!(
                                    "{provider_name} CLI read error: {err}"
                                ))))
                                .await;
                            return;
                        }
                    }
                }
            }
            CliStreamFormat::OpenCodeJson | CliStreamFormat::ClaudeStreamJson => {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                let mut saw_stream_deltas = false;
                let mut last_step_usage: Option<ClaudeStepUsage> = None;
                let mut captured_session_id: Option<String> = None;
                loop {
                    line.clear();
                    let read_res = tokio::select! {
                        biased;
                        () = tx.closed() => {
                            let _ = child.kill().await;
                            return;
                        }
                        res = reader.read_line(&mut line) => res,
                    };
                    match read_res {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            let events: Vec<Result<StreamEvent, CoreError>> = match format {
                                CliStreamFormat::OpenCodeJson => {
                                    parse_opencode_line(trimmed, &mut captured_session_id)
                                        .into_iter()
                                        .map(Ok)
                                        .collect()
                                }
                                CliStreamFormat::ClaudeStreamJson => parse_claude_line(
                                    trimmed,
                                    &mut saw_stream_deltas,
                                    &mut last_step_usage,
                                ),
                                CliStreamFormat::PlainText => Vec::new(),
                            };
                            for ev in events {
                                match &ev {
                                    Ok(StreamEvent::TextDelta(_)) => {
                                        emitted_any = true;
                                    }
                                    Err(_) => {
                                        emitted_error = true;
                                    }
                                    Ok(_) => {}
                                }
                                if tx.send(ev).await.is_err() {
                                    let _ = child.kill().await;
                                    return;
                                }
                            }
                        }
                        Err(err) => {
                            let _ = tx
                                .send(Err(CoreError::InvalidConfig(format!(
                                    "{provider_name} CLI read error: {err}"
                                ))))
                                .await;
                            return;
                        }
                    }
                }
                if let (Some(sid), Some((map, key, msg_count))) =
                    (captured_session_id, opencode_session_slot)
                    && let Ok(mut guard) = map.lock()
                {
                    guard.insert(key, (sid, msg_count));
                }
            }
        }

        let status = child.wait().await;
        proc_guard.disarm();
        let stderr_text = stderr_task.await.unwrap_or_default();
        if emitted_error {
            return;
        }
        match status {
            Ok(exit) if exit.success() => {
                let _ = tx
                    .send(Ok(StreamEvent::Finished {
                        stop_reason: Some("end_turn".to_owned()),
                    }))
                    .await;
            }
            Ok(exit) => {
                let code = u16::try_from(exit.code().unwrap_or(1).clamp(1, 65535)).unwrap_or(1);
                if emitted_any {
                    let _ = tx
                        .send(Ok(StreamEvent::Finished {
                            stop_reason: Some("error".to_owned()),
                        }))
                        .await;
                } else {
                    let msg = if stderr_text.is_empty() {
                        format!("{provider_name} CLI exited with status {exit}")
                    } else {
                        stderr_text
                    };
                    let _ = tx
                        .send(Err(CoreError::ProviderApi {
                            provider: provider_name,
                            status: code,
                            message: msg,
                        }))
                        .await;
                }
            }
            Err(err) => {
                let _ = tx
                    .send(Err(CoreError::InvalidConfig(format!(
                        "{provider_name} CLI wait error: {err}"
                    ))))
                    .await;
            }
        }
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    Ok(Box::pin(stream))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliBackend {
    Claude,
    Codex,
    OpenCode,
}

fn cli_backend_for(kind: &ProviderKind, model: &str) -> Result<CliBackend, CoreError> {
    let lower = model.trim().to_ascii_lowercase();
    if lower.starts_with("opencode/")
        || lower.starts_with("opencode-go/")
        || lower.starts_with("opencode_go/")
    {
        return Ok(CliBackend::OpenCode);
    }
    if lower.starts_with("claude") {
        return Ok(CliBackend::Claude);
    }
    if lower.starts_with("gpt")
        || lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
        || lower.starts_with("codex")
        || lower.starts_with("chatgpt")
    {
        return Ok(CliBackend::Codex);
    }
    match kind {
        ProviderKind::Anthropic => Ok(CliBackend::Claude),
        ProviderKind::OpenAi => Ok(CliBackend::Codex),
        _ => Err(CoreError::InvalidConfig(format!(
            "model `{model}` cannot be routed to a CLI connector; use a Claude, GPT/Codex, or opencode/ model"
        ))),
    }
}

#[derive(Debug)]
pub struct CliProvider {
    provider_kind: ProviderKind,
    binary: String,
    workspace_dir: PathBuf,
    opencode_sessions: OpenCodeSessionMap,
}

impl CliProvider {
    pub fn new(
        provider_kind: ProviderKind,
        binary: impl Into<String>,
        workspace_dir: PathBuf,
    ) -> Result<Self, CoreError> {
        let binary = binary.into();
        let trimmed = binary.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidConfig(
                "CLI connector binary must not be empty".to_owned(),
            ));
        }
        Ok(Self {
            provider_kind,
            binary: trimmed.to_owned(),
            workspace_dir,
            opencode_sessions: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn binary(&self) -> &str {
        &self.binary
    }

    fn opencode_session_key(model: &str, request: &CompletionRequest) -> String {
        if let Some(session_id) = request
            .session_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            return format!("thread:{session_id}");
        }
        let first = request
            .messages
            .first()
            .map(|m| format!("{:?}:{}", m.role, m.content.trim()))
            .unwrap_or_default();
        format!("{}|{}", model.trim().to_ascii_lowercase(), first)
    }
}

#[async_trait]
impl LlmProvider for CliProvider {
    fn provider_kind(&self) -> ProviderKind {
        self.provider_kind.clone()
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let model = request.model.trim().to_owned();
        ensure_safe_cli_identifier("model id", &model)?;
        let backend = cli_backend_for(&self.provider_kind, &model)?;
        let cwd = resolve_request_cwd(&self.workspace_dir, &request);
        match backend {
            CliBackend::OpenCode => {
                let session_key = Self::opencode_session_key(&model, &request);
                let msg_count = request.messages.len();
                let reuse_session = self.opencode_sessions.lock().ok().and_then(|guard| {
                    guard
                        .get(&session_key)
                        .filter(|(_, prev_count)| msg_count == prev_count.saturating_add(2))
                        .map(|(sid, _)| sid.clone())
                        .filter(|sid| is_safe_cli_identifier(sid))
                });
                let (mut args, prompt) =
                    if let (Some(sid), Some(last_user)) =
                        (
                            reuse_session,
                            request.messages.iter().rev().find(|m| {
                                m.role == MessageRole::User && !m.content.trim().is_empty()
                            }),
                        )
                    {
                        (
                            vec![
                                "run".to_owned(),
                                "--pure".to_owned(),
                                "--format".to_owned(),
                                "json".to_owned(),
                                "--session".to_owned(),
                                sid,
                                "-m".to_owned(),
                                model,
                            ],
                            last_user.content.trim().to_owned(),
                        )
                    } else {
                        (
                            vec![
                                "run".to_owned(),
                                "--pure".to_owned(),
                                "--format".to_owned(),
                                "json".to_owned(),
                                "-m".to_owned(),
                                model,
                            ],
                            extract_cli_prompt(&request),
                        )
                    };
                if let Some(variant) = map_opencode_cli_variant(request.reasoning_effort.as_deref())
                {
                    args.push("--variant".to_owned());
                    args.push(variant.to_owned());
                }
                stream_cli_command(
                    &self.binary,
                    &args,
                    prompt,
                    &cwd,
                    "opencode",
                    CliStreamFormat::OpenCodeJson,
                    Some((Arc::clone(&self.opencode_sessions), session_key, msg_count)),
                    None,
                    CliTreeGuard::new,
                )
            }
            CliBackend::Claude => {
                let prompt = extract_cli_prompt(&request);
                let temp_sys_guard = match request.system.as_deref() {
                    Some(sys) => write_temp_system_prompt(sys)?,
                    None => None,
                };
                let args = build_claude_cli_args(
                    &model,
                    &request,
                    temp_sys_guard.as_ref().and_then(TempFileGuard::path),
                );
                stream_cli_command(
                    &self.binary,
                    &args,
                    prompt,
                    &cwd,
                    "claude",
                    CliStreamFormat::ClaudeStreamJson,
                    None,
                    temp_sys_guard,
                    CliTreeGuard::new,
                )
            }
            CliBackend::Codex => {
                let prompt = extract_cli_prompt(&request);
                let mut args = vec!["exec".to_owned(), "--model".to_owned(), model];
                if let Some(effort) = map_codex_cli_effort(request.reasoning_effort.as_deref()) {
                    args.push("-c".to_owned());
                    args.push(format!("model_reasoning_effort=\"{effort}\""));
                }
                stream_cli_command(
                    &self.binary,
                    &args,
                    prompt,
                    &cwd,
                    "codex",
                    CliStreamFormat::PlainText,
                    None,
                    None,
                    CliTreeGuard::new,
                )
            }
        }
    }
}
