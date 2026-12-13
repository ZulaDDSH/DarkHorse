use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use agent_core::{CoreError, ProviderEventStream, StreamEvent};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::mpsc;

const PTY_COLS: u16 = 120;
const PTY_ROWS: u16 = 40;
const PTY_READ_BUF_BYTES: usize = 4096;
const MAX_ACCUMULATED_BYTES: usize = 512 * 1024;
const STARTUP_MAX_WAIT: Duration = Duration::from_millis(2_000);
const STARTUP_QUIET_SETTLE: Duration = Duration::from_millis(400);
const RESPONSE_IDLE_SETTLE: Duration = Duration::from_millis(2_500);
const RESPONSE_PROMPT_SETTLE: Duration = Duration::from_millis(800);
const RESPONSE_NO_OUTPUT_TIMEOUT: Duration = Duration::from_secs(90);

pub(super) fn is_freebuff_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    lower.contains("freebuff")
        || lower.contains("flint")
        || lower.contains("codebuff")
        || lower.starts_with("fbc/")
}

#[allow(clippy::too_many_lines)]
pub(super) fn strip_ansi_sequences(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        if bytes[i] == 0x1B {
            i += 1;
            if i >= len {
                break;
            }
            match bytes[i] {
                b'[' => {
                    i += 1;
                    while i < len {
                        let b = bytes[i];
                        i += 1;
                        if (0x40..=0x7E).contains(&b) {
                            break;
                        }
                    }
                }
                b']' => {
                    i += 1;
                    while i < len {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1B && i + 1 < len && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                b'P' | b'X' | b'^' | b'_' => {
                    i += 1;
                    while i < len {
                        if bytes[i] == 0x1B && i + 1 < len && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                b'(' | b')' | b'*' | b'+' => {
                    i = (i + 2).min(len);
                }
                _ => {
                    i += 1;
                }
            }
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }

    let decoded = String::from_utf8_lossy(&out);
    let normalized = decoded.replace("\r\n", "\n");
    let mut clean_lines = Vec::new();
    for raw_line in normalized.split('\n') {
        let segment = raw_line.rsplit('\r').next().unwrap_or(raw_line);
        let filtered: String = segment
            .chars()
            .filter(|&c| c == '\t' || !c.is_control())
            .collect();
        clean_lines.push(filtered);
    }
    clean_lines.join("\n")
}

fn is_box_drawing_char(c: char) -> bool {
    ('\u{2500}'..='\u{259F}').contains(&c)
}

fn is_spinner_char(c: char) -> bool {
    matches!(
        c,
        '⠋' | '⠙'
            | '⠹'
            | '⠸'
            | '⠼'
            | '⠴'
            | '⠦'
            | '⠧'
            | '⠇'
            | '⠏'
            | '⣾'
            | '⣽'
            | '⣻'
            | '⢿'
            | '⡿'
            | '⣟'
            | '⣯'
            | '⣷'
            | '◐'
            | '◓'
            | '◑'
            | '◒'
    )
}

fn strip_box_edges(line: &str) -> &str {
    line.trim()
        .trim_start_matches(|c: char| is_box_drawing_char(c) || c.is_whitespace())
        .trim_end_matches(|c: char| is_box_drawing_char(c) || c.is_whitespace())
}

fn is_border_only_line(trimmed: &str) -> bool {
    !trimmed.is_empty()
        && trimmed.chars().all(|c| {
            is_box_drawing_char(c)
                || c.is_whitespace()
                || matches!(c, '─' | '-' | '=' | '_' | '~' | '·' | '•' | '*')
        })
}

fn is_spinner_line(trimmed: &str) -> bool {
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !is_spinner_char(first) {
        return false;
    }
    let rest = chars.as_str().trim().to_ascii_lowercase();
    rest.is_empty()
        || rest.len() <= 48
            && (rest.contains("thinking")
                || rest.contains("working")
                || rest.contains("loading")
                || rest.contains("connecting")
                || rest.contains("waiting")
                || rest.contains("generating")
                || rest.contains("streaming")
                || rest.contains("reading")
                || rest.ends_with("...")
                || rest.ends_with('…'))
}

fn is_tui_chrome_line(trimmed: &str) -> bool {
    if is_border_only_line(trimmed) || is_spinner_line(trimmed) {
        return true;
    }
    if matches!(trimmed, ">" | "❯" | "›" | "$" | "?" | "•") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let chrome_markers = [
        "ctrl+c",
        "ctrl+d",
        "esc to cancel",
        "shift+tab",
        "type a message",
        "press enter to send",
        "/? for help",
        "/help for commands",
        "welcome to freebuff",
        "freebuff cli",
        "powered by codebuff",
        "sponsored by",
        "advertisement",
        "upgrade to pro",
        "switch mode",
        "trust-agents",
    ];
    chrome_markers.iter().any(|marker| lower.contains(marker))
}

fn looks_like_idle_prompt(raw: &str) -> bool {
    let stripped = strip_ansi_sequences(raw);
    for line in stripped.lines().rev().take(4) {
        let trimmed = strip_box_edges(line);
        if trimmed.is_empty() {
            continue;
        }
        if matches!(trimmed, ">" | "❯" | "›")
            || trimmed.to_ascii_lowercase().contains("type a message")
        {
            return true;
        }
        break;
    }
    false
}

pub(super) fn strip_ansi_and_tui_chrome(raw: &str, submitted_prompt: &str) -> String {
    let stripped = strip_ansi_sequences(raw);
    let prompt_lines: HashSet<String> = submitted_prompt
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let prompt_single = submitted_prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let mut out_lines: Vec<String> = Vec::new();
    let mut last_blank = true;

    for raw_line in stripped.lines() {
        let trimmed = strip_box_edges(raw_line);
        if trimmed.is_empty() {
            if !last_blank {
                out_lines.push(String::new());
                last_blank = true;
            }
            continue;
        }
        if is_tui_chrome_line(trimmed) {
            continue;
        }
        let without_prompt_prefix = trimmed.trim_start_matches(['>', '❯', '›']).trim();
        if (!prompt_single.is_empty()
            && (without_prompt_prefix == prompt_single || trimmed == prompt_single))
            || prompt_lines.contains(without_prompt_prefix)
            || prompt_lines.contains(trimmed)
        {
            continue;
        }
        out_lines.push(trimmed.to_owned());
        last_blank = false;
    }

    while out_lines.last().is_some_and(String::is_empty) {
        out_lines.pop();
    }
    out_lines.join("\n")
}

fn build_freebuff_command(cwd: &Path) -> CommandBuilder {
    let cwd_str = cwd.to_string_lossy().into_owned();
    let mut cmd = if cfg!(windows) {
        let mut c = CommandBuilder::new("cmd.exe");
        c.args(["/C", "freebuff", "--cwd", &cwd_str, "--trust-agents"]);
        c
    } else {
        let mut c = CommandBuilder::new("freebuff");
        c.args(["--cwd", &cwd_str, "--trust-agents"]);
        c
    };
    cmd.cwd(cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("NO_COLOR", "1");
    cmd
}

#[allow(clippy::too_many_lines)]
pub(super) fn stream_freebuff_pty(
    prompt: String,
    cwd: &Path,
) -> Result<ProviderEventStream, CoreError> {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: PTY_ROWS,
            cols: PTY_COLS,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|err| CoreError::InvalidConfig(format!("failed to open Freebuff PTY: {err}")))?;

    let cmd = build_freebuff_command(cwd);
    let mut child = pair.slave.spawn_command(cmd).map_err(|err| {
        CoreError::InvalidConfig(format!("failed to launch Freebuff CLI in PTY: {err}"))
    })?;
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().map_err(|err| {
        let _ = child.kill();
        CoreError::InvalidConfig(format!("failed to attach Freebuff PTY reader: {err}"))
    })?;
    let mut writer = pair.master.take_writer().map_err(|err| {
        let _ = child.kill();
        CoreError::InvalidConfig(format!("failed to attach Freebuff PTY writer: {err}"))
    })?;
    let master = pair.master;

    let (raw_tx, mut raw_rx) = mpsc::channel::<Vec<u8>>(128);
    std::thread::spawn(move || {
        let mut buf = [0u8; PTY_READ_BUF_BYTES];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if raw_tx.blocking_send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let (tx, rx) = mpsc::channel::<Result<StreamEvent, CoreError>>(64);
    let single_line_prompt = prompt
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    tokio::spawn(async move {
        let _keep_master = master;
        let startup_deadline = tokio::time::Instant::now() + STARTUP_MAX_WAIT;
        let mut saw_startup = false;
        loop {
            let now = tokio::time::Instant::now();
            if now >= startup_deadline {
                break;
            }
            let wait_dur = if saw_startup {
                STARTUP_QUIET_SETTLE.min(startup_deadline.saturating_duration_since(now))
            } else {
                startup_deadline.saturating_duration_since(now)
            };
            tokio::select! {
                biased;
                () = tx.closed() => {
                    let _ = child.kill();
                    return;
                }
                chunk = raw_rx.recv() => {
                    match chunk {
                        Some(bytes) if !bytes.is_empty() => {
                            saw_startup = true;
                        }
                        Some(_) => {}
                        None => break,
                    }
                }
                () = tokio::time::sleep(wait_dur) => {
                    break;
                }
            }
        }

        let payload = format!("{single_line_prompt}\r");
        let write_result =
            tokio::task::spawn_blocking(move || -> Result<Box<dyn Write + Send>, String> {
                writer
                    .write_all(payload.as_bytes())
                    .map_err(|err| format!("failed to write prompt to Freebuff PTY: {err}"))?;
                writer
                    .flush()
                    .map_err(|err| format!("failed to flush Freebuff PTY: {err}"))?;
                Ok(writer)
            })
            .await;

        let _writer_guard = match write_result {
            Ok(Ok(w)) => w,
            Ok(Err(msg)) => {
                let _ = child.kill();
                let _ = tx.send(Err(CoreError::InvalidConfig(msg))).await;
                return;
            }
            Err(err) => {
                let _ = child.kill();
                let _ = tx
                    .send(Err(CoreError::InvalidConfig(format!(
                        "Freebuff PTY writer task failed: {err}"
                    ))))
                    .await;
                return;
            }
        };

        let mut accumulated = String::new();
        let mut emitted_len = 0usize;
        let mut emitted_any = false;
        let mut last_raw_chunk = String::new();

        loop {
            let idle_dur = if emitted_any {
                if looks_like_idle_prompt(&last_raw_chunk) {
                    RESPONSE_PROMPT_SETTLE
                } else {
                    RESPONSE_IDLE_SETTLE
                }
            } else {
                RESPONSE_NO_OUTPUT_TIMEOUT
            };

            tokio::select! {
                biased;
                () = tx.closed() => {
                    let _ = child.kill();
                    return;
                }
                chunk = raw_rx.recv() => {
                    match chunk {
                        Some(bytes) => {
                            let text = String::from_utf8_lossy(&bytes);
                            last_raw_chunk = text.to_string();
                            if accumulated.len().saturating_add(text.len()) <= MAX_ACCUMULATED_BYTES {
                                accumulated.push_str(&text);
                            }
                            let cleaned = strip_ansi_and_tui_chrome(&accumulated, &prompt);
                            if cleaned.len() > emitted_len && cleaned.is_char_boundary(emitted_len) {
                                let delta = cleaned[emitted_len..].to_owned();
                                if !delta.is_empty() {
                                    emitted_len = cleaned.len();
                                    emitted_any = true;
                                    if tx.send(Ok(StreamEvent::TextDelta(delta))).await.is_err() {
                                        let _ = child.kill();
                                        return;
                                    }
                                }
                            }
                        }
                        None => break,
                    }
                }
                () = tokio::time::sleep(idle_dur) => {
                    break;
                }
            }
        }

        let _ = child.kill();
        if emitted_any {
            let _ = tx
                .send(Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }))
                .await;
        } else {
            let _ = tx
                .send(Err(CoreError::InvalidConfig(
                    "Freebuff CLI did not produce assistant output in PTY session".to_owned(),
                )))
                .await;
        }
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    Ok(Box::pin(stream))
}

#[cfg(test)]
mod tests {
    use super::{is_freebuff_model, strip_ansi_and_tui_chrome, strip_ansi_sequences};

    #[test]
    fn detects_freebuff_model_identifiers() {
        assert!(is_freebuff_model("freebuff/default"));
        assert!(is_freebuff_model("Freebuff-Chat"));
        assert!(is_freebuff_model("opencode/flint-v1.1-free"));
        assert!(is_freebuff_model("codebuff/assistant"));
        assert!(is_freebuff_model("fbc/sonnet"));
        assert!(!is_freebuff_model("claude-sonnet-4-5"));
        assert!(!is_freebuff_model("gpt-4.1"));
        assert!(!is_freebuff_model("deepseek-chat"));
    }

    #[test]
    fn strips_csi_osc_and_control_sequences() {
        let raw = "\x1b]0;Freebuff Title\x07\x1b[32mHello\x1b[0m \x1b[1;34mworld\x1b[0m!\r\nSecond\rOverwrite\n";
        let stripped = strip_ansi_sequences(raw);
        assert_eq!(stripped, "Hello world!\nOverwrite\n");
    }

    #[test]
    fn strips_tui_chrome_borders_spinners_and_echoed_prompt() {
        let prompt = "Explain ownership in Rust";
        let raw = concat!(
            "\x1b[36m╭────────────────────────────────────────╮\x1b[0m\r\n",
            "│ Welcome to Freebuff CLI                │\r\n",
            "╰────────────────────────────────────────╯\r\n",
            "❯ Explain ownership in Rust\r\n",
            "⠋ Thinking...\r\n",
            "⠙ Working...\r\n",
            "│ Ownership guarantees memory safety without a GC. │\r\n",
            "│ Each value has a single owner at any time.       │\r\n",
            "────────────────────────────────────────\r\n",
            "Press Enter to send · Ctrl+C to exit · Esc to cancel\r\n",
            "❯\r\n"
        );
        let cleaned = strip_ansi_and_tui_chrome(raw, prompt);
        assert_eq!(
            cleaned,
            "Ownership guarantees memory safety without a GC.\nEach value has a single owner at any time."
        );
    }
}
