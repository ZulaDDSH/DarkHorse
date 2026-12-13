use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_core::{CoreError, ProviderEventStream, StreamEvent};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::mpsc;

const PTY_COLS: u16 = 120;
const PTY_ROWS: u16 = 40;
const MAX_SCROLLBACK_LINES: usize = 400;
const PTY_READ_BUF_BYTES: usize = 4096;
const STARTUP_MAX_WAIT: Duration = Duration::from_secs(6);
const STARTUP_QUIET_SETTLE: Duration = Duration::from_millis(700);
const RESPONSE_IDLE_SETTLE: Duration = Duration::from_millis(2_500);
const RESPONSE_DONE_SETTLE: Duration = Duration::from_millis(600);
const RESPONSE_STALL_TIMEOUT: Duration = Duration::from_secs(45);
const RESPONSE_BUSY_STALL_TIMEOUT: Duration = Duration::from_secs(90);

pub(super) fn is_freebuff_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    lower.contains("freebuff")
        || lower.contains("flint")
        || lower.contains("codebuff")
        || lower.starts_with("fbc/")
}

fn sanitize_pty_prompt(prompt: &str) -> String {
    prompt
        .replace(['\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone)]
struct VtScreen {
    rows: usize,
    cols: usize,
    cells: Vec<Vec<char>>,
    scrollback: Vec<String>,
    row: usize,
    col: usize,
}

impl VtScreen {
    fn new(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            cells: vec![vec![' '; cols]; rows],
            scrollback: Vec::new(),
            row: 0,
            col: 0,
        }
    }

    fn clear_all(&mut self) {
        for r in &mut self.cells {
            r.fill(' ');
        }
    }

    fn clear_line_from(&mut self, start_col: usize) {
        if let Some(line) = self.cells.get_mut(self.row) {
            for cell in line.iter_mut().skip(start_col) {
                *cell = ' ';
            }
        }
    }

    fn clear_line_to(&mut self, end_col: usize) {
        if let Some(line) = self.cells.get_mut(self.row) {
            for cell in line.iter_mut().take(end_col.saturating_add(1)) {
                *cell = ' ';
            }
        }
    }

    fn scroll_up(&mut self) {
        if !self.cells.is_empty() {
            let evicted = self.cells.remove(0);
            let line: String = evicted.into_iter().collect();
            let trimmed = line.trim_end().to_owned();
            if !trimmed.is_empty() {
                self.scrollback.push(trimmed);
                if self.scrollback.len() > MAX_SCROLLBACK_LINES {
                    let excess = self.scrollback.len() - MAX_SCROLLBACK_LINES;
                    self.scrollback.drain(0..excess);
                }
            }
            self.cells.push(vec![' '; self.cols]);
        }
    }

    fn newline(&mut self) {
        if self.row + 1 < self.rows {
            self.row += 1;
        } else {
            self.scroll_up();
        }
    }

    fn put_char(&mut self, ch: char) {
        if ch == '\r' {
            self.col = 0;
            return;
        }
        if ch == '\n' {
            self.newline();
            return;
        }
        if ch == '\x08' {
            self.col = self.col.saturating_sub(1);
            return;
        }
        if ch == '\t' {
            let next_tab = ((self.col / 8) + 1) * 8;
            self.col = next_tab.min(self.cols.saturating_sub(1));
            return;
        }
        if ch.is_control() {
            return;
        }
        if self.col >= self.cols {
            self.col = 0;
            self.newline();
        }
        if let Some(line) = self.cells.get_mut(self.row)
            && let Some(cell) = line.get_mut(self.col)
        {
            *cell = ch;
        }
        self.col += 1;
    }

    fn apply_csi(&mut self, params: &str, final_byte: char) {
        let clean = params.trim_start_matches(['?', '>', '!']);
        let nums: Vec<usize> = if clean.is_empty() {
            Vec::new()
        } else {
            clean
                .split(';')
                .map(|part| part.parse::<usize>().unwrap_or(0))
                .collect()
        };
        let p0 = nums.first().copied().unwrap_or(0);
        let p1 = nums.get(1).copied().unwrap_or(0);

        match final_byte {
            'H' | 'f' => {
                let target_r = p0.saturating_sub(1).min(self.rows.saturating_sub(1));
                let target_c = p1.saturating_sub(1).min(self.cols.saturating_sub(1));
                self.row = target_r;
                self.col = target_c;
            }
            'A' => {
                self.row = self.row.saturating_sub(p0.max(1));
            }
            'B' => {
                self.row = (self.row + p0.max(1)).min(self.rows.saturating_sub(1));
            }
            'C' => {
                self.col = (self.col + p0.max(1)).min(self.cols.saturating_sub(1));
            }
            'D' => {
                self.col = self.col.saturating_sub(p0.max(1));
            }
            'G' => {
                self.col = p0.saturating_sub(1).min(self.cols.saturating_sub(1));
            }
            'd' => {
                self.row = p0.saturating_sub(1).min(self.rows.saturating_sub(1));
            }
            'J' => match p0 {
                2 | 3 => self.clear_all(),
                0 => {
                    self.clear_line_from(self.col);
                    for r in (self.row + 1)..self.rows {
                        if let Some(line) = self.cells.get_mut(r) {
                            line.fill(' ');
                        }
                    }
                }
                1 => {
                    for r in 0..self.row {
                        if let Some(line) = self.cells.get_mut(r) {
                            line.fill(' ');
                        }
                    }
                    self.clear_line_to(self.col);
                }
                _ => {}
            },
            'K' => match p0 {
                0 => self.clear_line_from(self.col),
                1 => self.clear_line_to(self.col),
                2 => self.clear_line_from(0),
                _ => {}
            },
            'X' => {
                let count = p0.max(1);
                if let Some(line) = self.cells.get_mut(self.row) {
                    for cell in line.iter_mut().skip(self.col).take(count) {
                        *cell = ' ';
                    }
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_lines)]
    fn feed(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let len = chars.len();
        let mut i = 0usize;

        while i < len {
            if chars[i] == '\x1b' {
                i += 1;
                if i >= len {
                    break;
                }
                match chars[i] {
                    '[' => {
                        i += 1;
                        let mut params = String::new();
                        while i < len {
                            let c = chars[i];
                            i += 1;
                            if ('@'..='~').contains(&c) {
                                self.apply_csi(&params, c);
                                break;
                            }
                            params.push(c);
                        }
                    }
                    ']' => {
                        i += 1;
                        while i < len {
                            if chars[i] == '\x07' {
                                i += 1;
                                break;
                            }
                            if chars[i] == '\x1b' && i + 1 < len && chars[i + 1] == '\\' {
                                i += 2;
                                break;
                            }
                            i += 1;
                        }
                    }
                    'P' | 'X' | '^' | '_' => {
                        i += 1;
                        while i < len {
                            if chars[i] == '\x1b' && i + 1 < len && chars[i + 1] == '\\' {
                                i += 2;
                                break;
                            }
                            i += 1;
                        }
                    }
                    '(' | ')' | '*' | '+' => {
                        i = (i + 2).min(len);
                    }
                    _ => {
                        i += 1;
                    }
                }
                continue;
            }
            self.put_char(chars[i]);
            i += 1;
        }
    }

    fn lines(&self) -> Vec<String> {
        self.cells
            .iter()
            .map(|row| {
                let s: String = row.iter().collect();
                s.trim_end().to_owned()
            })
            .collect()
    }

    fn all_lines(&self) -> Vec<String> {
        let mut combined = Vec::with_capacity(self.scrollback.len() + self.cells.len());
        combined.extend(self.scrollback.iter().cloned());
        combined.extend(self.lines());
        combined
    }
}

#[cfg(test)]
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

fn is_box_start_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('╭') || t.starts_with('┌') || t.starts_with('╔')
}

fn is_box_end_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('╰') || t.starts_with('└') || t.starts_with('╚')
}

fn is_tui_chrome_line(trimmed: &str) -> bool {
    if is_border_only_line(trimmed) {
        return true;
    }
    if trimmed.chars().next().is_some_and(is_spinner_char) {
        return true;
    }
    if matches!(trimmed, ">" | "❯" | "›" | "$" | "?" | "•")
        || trimmed.contains("■ Esc")
        || trimmed.contains("✕ End session")
        || (trimmed.contains('⎘') && (trimmed.contains('△') || trimmed.contains('▽')))
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "thinking..." || lower == "working..." || lower == "session active" {
        return true;
    }
    let chrome_markers = [
        "ctrl+c",
        "ctrl+d",
        "esc to cancel",
        "esc: back to draft",
        "shift+tab",
        "type a message",
        "enter a coding task",
        "add to the current task",
        "press enter to send",
        "/? for help",
        "? for help",
        "for history",
        "/help for commands",
        "welcome to freebuff",
        "freebuff cli",
        "powered by codebuff",
        "may use data for ai training",
        "starting your model session",
        "your message is saved",
        "sponsored by",
        "advertisement",
        "upgrade to pro",
        "switch mode",
        "trust-agents",
    ];
    chrome_markers.iter().any(|marker| lower.contains(marker))
}

fn screen_has_idle_composer(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.contains("enter a coding task") || lower.contains("type a message")
    })
}

fn screen_has_response_footer(lines: &[String]) -> bool {
    lines
        .iter()
        .any(|l| l.contains('⎘') && (l.contains('△') || l.contains('▽')))
}

fn screen_is_thinking(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.contains("thinking...") || lower.contains("starting your model session")
    })
}

fn screen_is_busy(lines: &[String]) -> bool {
    screen_is_thinking(lines)
        || lines
            .iter()
            .any(|l| l.to_ascii_lowercase().contains("working...") || l.contains("■ Esc"))
}

fn is_transient_tool_line(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    (lower.starts_with('•') || lower.starts_with('●') || lower.starts_with('○'))
        && (lower.ends_with(" writing")
            || lower.ends_with(" running")
            || lower.ends_with(" reading")
            || lower.ends_with(" searching")
            || lower.ends_with("..."))
}

fn compute_novel_lines(
    emitted_lines: &mut Vec<String>,
    current_text: &str,
    skip_transient: bool,
) -> Option<String> {
    let current_lines: Vec<String> = current_text
        .lines()
        .map(str::to_owned)
        .filter(|line| !skip_transient || !is_transient_tool_line(line))
        .collect();
    if current_lines.is_empty() {
        return None;
    }

    let novel: Vec<String> = if emitted_lines.is_empty() {
        current_lines
    } else if current_lines.len() >= emitted_lines.len()
        && current_lines[..emitted_lines.len()] == emitted_lines[..]
    {
        current_lines[emitted_lines.len()..].to_vec()
    } else {
        let mut anchor_pos: Option<usize> = None;
        for prev_line in emitted_lines.iter().rev() {
            if prev_line.trim().is_empty() {
                continue;
            }
            if let Some(pos) = current_lines.iter().rposition(|cur| cur == prev_line) {
                anchor_pos = Some(pos + 1);
                break;
            }
        }
        let start = anchor_pos.unwrap_or(0);
        let recent_start = emitted_lines.len().saturating_sub(40);
        let recent_slice = &emitted_lines[recent_start..];
        current_lines[start..]
            .iter()
            .filter(|line| {
                let t = line.trim();
                if t.is_empty() {
                    return true;
                }
                !recent_slice.iter().any(|prev| {
                    let pt = prev.trim();
                    pt == t || (is_transient_tool_line(pt) && pt.starts_with(t))
                })
            })
            .cloned()
            .collect()
    };

    let has_non_blank = novel.iter().any(|l| !l.trim().is_empty());
    if !has_non_blank {
        return None;
    }

    let needs_leading_newline = !emitted_lines.is_empty();
    emitted_lines.extend(novel.iter().cloned());
    let joined = novel.join("\n");
    if needs_leading_newline {
        Some(format!("\n{joined}"))
    } else {
        Some(joined)
    }
}

fn detect_blocking_screen_notice(lines: &[String]) -> Option<String> {
    let markers = [
        "login required",
        "please log in",
        "run `freebuff login`",
        "not logged in",
        "no active session",
        "waiting room",
        "in queue",
        "position in queue",
        "rate limit",
        "sign in",
    ];
    for line in lines {
        let cleaned = strip_box_edges(line);
        let lower = cleaned.to_ascii_lowercase();
        if markers.iter().any(|m| lower.contains(m)) {
            return Some(cleaned.to_owned());
        }
    }
    None
}

fn prompt_anchor_index(lines: &[String], prompt_single: &str) -> Option<usize> {
    if prompt_single.is_empty() {
        return Some(0);
    }
    let short_needle: String = prompt_single.chars().take(32).collect();
    if let Some(idx) = lines.iter().rposition(|l| l.contains(&short_needle)) {
        let mut next = idx + 1;
        while next < lines.len() {
            let candidate = strip_box_edges(&lines[next]).trim_end_matches('⎘').trim();
            if candidate.len() >= 6 && prompt_single.contains(candidate) {
                next += 1;
            } else {
                break;
            }
        }
        return Some(next);
    }
    None
}

fn extract_response_from_screen(
    lines: &[String],
    submitted_prompt: &str,
    allow_scrolled_fallback: bool,
) -> String {
    let prompt_single = sanitize_pty_prompt(submitted_prompt);
    let start_idx = match prompt_anchor_index(lines, &prompt_single) {
        Some(idx) => idx,
        None if allow_scrolled_fallback => 0,
        None => return String::new(),
    };

    let mut out_lines: Vec<String> = Vec::new();
    let mut in_box = false;
    let mut last_blank = true;

    for raw_line in lines.iter().skip(start_idx) {
        let trimmed = raw_line.trim();
        if trimmed.contains("✕ End session")
            || trimmed.to_ascii_lowercase().contains("enter a coding task")
            || trimmed
                .to_ascii_lowercase()
                .contains("add to the current task")
            || (trimmed.contains('⎘') && (trimmed.contains('△') || trimmed.contains('▽')))
        {
            break;
        }
        if is_box_start_line(trimmed) {
            in_box = true;
            continue;
        }
        if in_box {
            if is_box_end_line(trimmed) {
                in_box = false;
            }
            continue;
        }
        let cleaned = strip_box_edges(trimmed);
        if cleaned.is_empty() {
            if !last_blank {
                out_lines.push(String::new());
                last_blank = true;
            }
            continue;
        }
        if is_tui_chrome_line(cleaned) {
            continue;
        }
        let without_prompt_prefix = cleaned
            .trim_start_matches(['>', '❯', '›'])
            .trim_end_matches('⎘')
            .trim();
        if !prompt_single.is_empty()
            && (without_prompt_prefix == prompt_single || cleaned == prompt_single)
        {
            continue;
        }
        out_lines.push(cleaned.to_owned());
        last_blank = false;
    }

    while out_lines.last().is_some_and(String::is_empty) {
        out_lines.pop();
    }
    out_lines.join("\n")
}

#[cfg(test)]
pub(super) fn strip_ansi_and_tui_chrome(raw: &str, submitted_prompt: &str) -> String {
    let stripped = strip_ansi_sequences(raw);
    let lines: Vec<String> = stripped.lines().map(str::to_owned).collect();
    let mut out_lines: Vec<String> = Vec::new();
    let mut last_blank = true;
    let prompt_single = sanitize_pty_prompt(submitted_prompt);

    for raw_line in &lines {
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
        if !prompt_single.is_empty()
            && (without_prompt_prefix == prompt_single || trimmed == prompt_single)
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

fn resolve_freebuff_bin() -> String {
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let npm_cmd = PathBuf::from(&appdata).join("npm").join("freebuff.cmd");
            if npm_cmd.is_file() {
                return npm_cmd.to_string_lossy().into_owned();
            }
        }
        if let Ok(path_env) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_env) {
                for name in ["freebuff.cmd", "freebuff.exe", "freebuff.bat"] {
                    let cand = dir.join(name);
                    if cand.is_file() {
                        return cand.to_string_lossy().into_owned();
                    }
                }
            }
        }
    }
    "freebuff".to_owned()
}

fn build_freebuff_command(cwd: &Path) -> CommandBuilder {
    let cwd_str = cwd.to_string_lossy().into_owned();
    let bin = resolve_freebuff_bin();
    let mut cmd = if cfg!(windows) {
        let mut c = CommandBuilder::new("cmd.exe");
        c.args(["/C", &bin, "--cwd", &cwd_str, "--trust-agents"]);
        c
    } else {
        let mut c = CommandBuilder::new(&bin);
        c.args(["--cwd", &cwd_str, "--trust-agents"]);
        c
    };
    cmd.cwd(cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("NO_COLOR", "1");
    cmd
}

#[allow(clippy::too_many_lines, clippy::needless_pass_by_value)]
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
    let writer = pair.master.take_writer().map_err(|err| {
        let _ = child.kill();
        CoreError::InvalidConfig(format!("failed to attach Freebuff PTY writer: {err}"))
    })?;
    let master = pair.master;

    let (write_tx, mut write_rx) = mpsc::channel::<Vec<u8>>(32);
    std::thread::spawn(move || {
        let mut w = writer;
        while let Some(bytes) = write_rx.blocking_recv() {
            if w.write_all(&bytes).is_err() || w.flush().is_err() {
                break;
            }
        }
    });

    let (raw_tx, mut raw_rx) = mpsc::channel::<Vec<u8>>(128);
    let dsr_write_tx = write_tx.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; PTY_READ_BUF_BYTES];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let slice = &buf[..n];
                    if slice.windows(4).any(|w| w == b"\x1b[6n") {
                        let _ = dsr_write_tx.blocking_send(b"\x1b[1;1R".to_vec());
                    }
                    if raw_tx.blocking_send(slice.to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let (tx, rx) = mpsc::channel::<Result<StreamEvent, CoreError>>(64);
    let single_line_prompt = sanitize_pty_prompt(&prompt);

    tokio::spawn(async move {
        let _keep_master = master;
        let mut screen = VtScreen::new(usize::from(PTY_ROWS), usize::from(PTY_COLS));
        let startup_deadline = tokio::time::Instant::now() + STARTUP_MAX_WAIT;
        let mut saw_startup_ui = false;

        loop {
            let now = tokio::time::Instant::now();
            if now >= startup_deadline {
                break;
            }
            let wait_dur = if saw_startup_ui {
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
                            let text = String::from_utf8_lossy(&bytes);
                            screen.feed(&text);
                            let lines = screen.lines();
                            if screen_has_idle_composer(&lines) {
                                saw_startup_ui = true;
                            }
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

        let startup_lines = screen.lines();
        if let Some(notice) = detect_blocking_screen_notice(&startup_lines)
            && !screen_has_idle_composer(&startup_lines)
        {
            let _ = child.kill();
            let _ = tx
                .send(Err(CoreError::InvalidConfig(format!(
                    "Freebuff CLI: {notice}"
                ))))
                .await;
            return;
        }

        let payload = format!("{single_line_prompt}\r");
        if write_tx.send(payload.into_bytes()).await.is_err() {
            let _ = child.kill();
            let _ = tx
                .send(Err(CoreError::InvalidConfig(
                    "failed to write prompt to Freebuff PTY".to_owned(),
                )))
                .await;
            return;
        }

        let mut emitted_lines: Vec<String> = Vec::new();
        let mut last_extracted_snapshot = String::new();
        let mut emitted_any = false;
        let mut saw_prompt_anchor = false;
        let mut saw_done_footer = false;
        let mut busy = true;
        let mut last_meaningful_change = tokio::time::Instant::now();

        loop {
            let stall_dur = if saw_done_footer {
                RESPONSE_DONE_SETTLE
            } else if emitted_any && !busy {
                RESPONSE_IDLE_SETTLE
            } else if busy {
                RESPONSE_BUSY_STALL_TIMEOUT
            } else {
                RESPONSE_STALL_TIMEOUT
            };
            let deadline = last_meaningful_change + stall_dur;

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
                            screen.feed(&text);
                            let visible_lines = screen.lines();
                            let full_lines = screen.all_lines();
                            if prompt_anchor_index(&full_lines, &single_line_prompt).is_some() {
                                saw_prompt_anchor = true;
                            }
                            let thinking = screen_is_thinking(&visible_lines);
                            busy = screen_is_busy(&visible_lines);
                            let done_footer = screen_has_response_footer(&visible_lines) && !busy;
                            if done_footer && !saw_done_footer {
                                saw_done_footer = true;
                                last_meaningful_change = tokio::time::Instant::now();
                            }
                            let extracted = extract_response_from_screen(
                                &full_lines,
                                &single_line_prompt,
                                saw_prompt_anchor || saw_done_footer,
                            );
                            if extracted != last_extracted_snapshot {
                                last_extracted_snapshot.clone_from(&extracted);
                                last_meaningful_change = tokio::time::Instant::now();
                            }
                            if (!thinking || saw_done_footer)
                                && !extracted.is_empty()
                                && let Some(delta) = compute_novel_lines(
                                    &mut emitted_lines,
                                    &extracted,
                                    !saw_done_footer,
                                )
                            {
                                emitted_any = true;
                                if tx.send(Ok(StreamEvent::TextDelta(delta))).await.is_err() {
                                    let _ = child.kill();
                                    return;
                                }
                            }
                        }
                        None => break,
                    }
                }
                () = tokio::time::sleep_until(deadline) => {
                    break;
                }
            }
        }

        let final_visible = screen.lines();
        let final_full = screen.all_lines();
        let final_extracted = extract_response_from_screen(
            &final_full,
            &single_line_prompt,
            saw_prompt_anchor || saw_done_footer,
        );
        if !final_extracted.is_empty()
            && let Some(delta) = compute_novel_lines(&mut emitted_lines, &final_extracted, false)
        {
            emitted_any = true;
            let _ = tx.send(Ok(StreamEvent::TextDelta(delta))).await;
        }

        let _ = child.kill();
        if emitted_any {
            let _ = tx
                .send(Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }))
                .await;
        } else if let Some(notice) = detect_blocking_screen_notice(&final_visible) {
            let _ = tx
                .send(Err(CoreError::InvalidConfig(format!(
                    "Freebuff CLI: {notice}"
                ))))
                .await;
        } else {
            let status_hint = final_visible
                .into_iter()
                .map(|l| strip_box_edges(&l).to_owned())
                .filter(|l| !l.is_empty() && !is_border_only_line(l))
                .take(4)
                .collect::<Vec<_>>()
                .join(" | ");
            let msg = if status_hint.is_empty() {
                "Freebuff CLI did not produce assistant output in PTY session".to_owned()
            } else {
                format!("Freebuff CLI did not produce assistant output ({status_hint})")
            };
            let _ = tx.send(Err(CoreError::InvalidConfig(msg))).await;
        }
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    Ok(Box::pin(stream))
}

#[cfg(test)]
mod tests {
    use super::{
        VtScreen, compute_novel_lines, detect_blocking_screen_notice, extract_response_from_screen,
        is_freebuff_model, sanitize_pty_prompt, strip_ansi_and_tui_chrome, strip_ansi_sequences,
    };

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
    fn sanitizes_multiline_prompt_for_single_enter_submission() {
        assert_eq!(
            sanitize_pty_prompt("Line one\r\nLine two\n\tLine three  "),
            "Line one Line two Line three"
        );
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

    #[test]
    fn vt_screen_extracts_clean_freebuff_reply_without_ads_or_spinners() {
        let mut screen = VtScreen::new(12, 80);
        screen.feed("\x1b[1;1H[03:16 AM] Reply with just: OK ⎘");
        screen.feed("\x1b[2;1H╭────────────────────────────╮");
        screen.feed("\x1b[3;1H│ Sponsored Ad Banner        │");
        screen.feed("\x1b[4;1H╰────────────────────────────╯");
        screen.feed("\x1b[5;1Hthinking...");
        screen.feed("\x1b[5;1H\x1b[2KOK");
        screen.feed("\x1b[6;1H⎘ • 2s • △ ▽");
        screen.feed("\x1b[7;1H14.2K (1%) ✕ End session");
        screen.feed("\x1b[8;1HEnter a coding task or / for commands");

        let extracted = extract_response_from_screen(&screen.lines(), "Reply with just: OK", false);
        assert_eq!(extracted, "OK");
    }

    #[test]
    fn extracts_wrapped_and_scrolled_off_prompt_responses() {
        let long_prompt = "First sentence explaining a long task that wraps across lines.\nSecond sentence asking for a concise summary.";
        let mut wrapped = VtScreen::new(10, 80);
        wrapped.feed(
            "\x1b[1;1H[03:30 AM] First sentence explaining a long task that wraps across lines.",
        );
        wrapped.feed("\x1b[2;1HSecond sentence asking for a concise summary. ⎘");
        wrapped.feed("\x1b[3;1HHere is the concise summary.");
        wrapped.feed("\x1b[4;1H⎘ • 3s • △ ▽");
        assert_eq!(
            extract_response_from_screen(&wrapped.lines(), long_prompt, false),
            "Here is the concise summary."
        );

        let mut scrolled = VtScreen::new(8, 80);
        scrolled.feed("\x1b[1;1HParagraph two of a long answer.");
        scrolled.feed("\x1b[2;1HParagraph three of a long answer.");
        scrolled.feed("\x1b[3;1H⎘ • 5s • △ ▽");
        assert_eq!(
            extract_response_from_screen(&scrolled.lines(), long_prompt, true),
            "Paragraph two of a long answer.\nParagraph three of a long answer."
        );
    }

    #[test]
    fn detects_blocking_session_notices() {
        let lines = vec![
            "Freebuff".to_owned(),
            "│ You are in queue (waiting room) │".to_owned(),
        ];
        let notice = detect_blocking_screen_notice(&lines);
        assert_eq!(notice.as_deref(), Some("You are in queue (waiting room)"));
    }

    #[test]
    fn streams_final_answer_after_in_place_tool_mutation_and_scrollback() {
        let mut emitted: Vec<String> = Vec::new();
        let step1 = "Reading the repository...\n• List Directories writing\npath: .";
        let d1 = compute_novel_lines(&mut emitted, step1, true);
        assert_eq!(d1.as_deref(), Some("Reading the repository...\npath: ."));

        let step2 = "Reading the repository...\n• List Directories\npath: .\nFound 8 crates in workspace.\nAll checks are clean.";
        let d2 = compute_novel_lines(&mut emitted, step2, true);
        assert_eq!(
            d2.as_deref(),
            Some("\nFound 8 crates in workspace.\nAll checks are clean.")
        );

        let mut screen = VtScreen::new(4, 40);
        for i in 1..=7 {
            screen.feed(&format!("line-{i}\r\n"));
        }
        let all = screen.all_lines();
        assert!(all.iter().any(|l| l == "line-1"));
        assert!(all.iter().any(|l| l == "line-7"));
    }

    #[tokio::test]
    #[ignore = "live local freebuff PTY smoke test"]
    async fn live_freebuff_pty_returns_clean_reply() -> Result<(), Box<dyn std::error::Error>> {
        use futures_util::StreamExt as _;
        use std::path::Path;

        let prompt = "Line one: ignore this filler.\nLine two: reply with just the word READY.";
        let mut stream = super::stream_freebuff_pty(prompt.to_owned(), Path::new("."))?;
        let mut collected = String::new();
        while let Some(ev) = stream.next().await {
            match ev? {
                agent_core::StreamEvent::TextDelta(t) => collected.push_str(&t),
                agent_core::StreamEvent::Finished { .. } => break,
                _ => {}
            }
        }
        println!("LIVE FREEBUFF OUTPUT: {collected:?}");
        assert!(
            collected.contains("READY"),
            "expected READY in {collected:?}"
        );
        Ok(())
    }
}
