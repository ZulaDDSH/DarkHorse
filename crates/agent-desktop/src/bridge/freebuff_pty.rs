use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_core::{CoreError, ProviderEventStream, StreamEvent};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::mpsc;

const PTY_COLS: u16 = 200;
const PTY_ROWS: u16 = 40;
const MAX_SCROLLBACK_LINES: usize = 1_200;
const MAX_EMITTED_LINES: usize = 4_000;
const MAX_FREEBUFF_TURN_BYTES: usize = 512 * 1024;
const PTY_READ_BUF_BYTES: usize = 4096;
const PTY_EXTRACT_INTERVAL: Duration = Duration::from_millis(75);
const STARTUP_MAX_WAIT: Duration = Duration::from_secs(20);
const STARTUP_QUIET_SETTLE: Duration = Duration::from_millis(500);
const RESPONSE_IDLE_SETTLE: Duration = Duration::from_secs(12);
const RESPONSE_DONE_SETTLE: Duration = Duration::from_millis(2_200);
const RESPONSE_FOLLOWUPS_SETTLE: Duration = Duration::from_millis(350);
const RESPONSE_STALL_TIMEOUT: Duration = Duration::from_secs(60);
const RESPONSE_BUSY_STALL_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_PTY_PROMPT_CHARS: usize = 6_000;

pub(super) fn is_freebuff_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    lower.contains("freebuff")
        || lower.contains("flint")
        || lower.contains("codebuff")
        || lower.starts_with("fbc/")
        || lower.contains("deepseek-v4")
        || lower.contains("deepseek v4")
}

fn sanitize_pty_prompt(prompt: &str) -> String {
    let collapsed = prompt
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.chars().count() <= MAX_PTY_PROMPT_CHARS {
        collapsed
    } else {
        collapsed.chars().take(MAX_PTY_PROMPT_CHARS).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AnsiParseState {
    Ground,
    Esc,
    Csi(String),
    Osc,
    OscEsc,
    Str,
    StrEsc,
    Charset,
}

#[derive(Debug, Clone)]
struct VtScreen {
    rows: usize,
    cols: usize,
    cells: Vec<Vec<char>>,
    scrollback: Vec<String>,
    row: usize,
    col: usize,
    saved_row: usize,
    saved_col: usize,
    parse_state: AnsiParseState,
    utf8_pending: Vec<u8>,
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
            saved_row: 0,
            saved_col: 0,
            parse_state: AnsiParseState::Ground,
            utf8_pending: Vec::new(),
        }
    }

    fn feed_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut combined = Vec::with_capacity(self.utf8_pending.len() + bytes.len());
        combined.extend_from_slice(&self.utf8_pending);
        combined.extend_from_slice(bytes);
        self.utf8_pending.clear();

        let mut offset = 0usize;
        while offset < combined.len() {
            match std::str::from_utf8(&combined[offset..]) {
                Ok(valid) => {
                    self.feed(valid);
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0
                        && let Ok(valid) =
                            std::str::from_utf8(&combined[offset..offset + valid_up_to])
                    {
                        self.feed(valid);
                    }
                    offset += valid_up_to;
                    if let Some(error_len) = err.error_len() {
                        offset += error_len;
                    } else {
                        self.utf8_pending.extend_from_slice(&combined[offset..]);
                        break;
                    }
                }
            }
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

    #[allow(clippy::too_many_lines)]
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
            'E' => {
                self.row = (self.row + p0.max(1)).min(self.rows.saturating_sub(1));
                self.col = 0;
            }
            'F' => {
                self.row = self.row.saturating_sub(p0.max(1));
                self.col = 0;
            }
            'G' => {
                self.col = p0.saturating_sub(1).min(self.cols.saturating_sub(1));
            }
            'd' => {
                self.row = p0.saturating_sub(1).min(self.rows.saturating_sub(1));
            }
            'S' => {
                let count = p0.max(1).min(self.rows);
                for _ in 0..count {
                    self.scroll_up();
                }
            }
            'T' => {
                let count = p0.max(1).min(self.rows);
                for _ in 0..count {
                    if !self.cells.is_empty() {
                        self.cells.pop();
                        self.cells.insert(0, vec![' '; self.cols]);
                    }
                }
            }
            'L' => {
                let count = p0.max(1).min(self.rows.saturating_sub(self.row));
                for _ in 0..count {
                    if self.row < self.cells.len() {
                        self.cells.pop();
                        self.cells.insert(self.row, vec![' '; self.cols]);
                    }
                }
            }
            'M' => {
                let count = p0.max(1).min(self.rows.saturating_sub(self.row));
                for _ in 0..count {
                    if self.row < self.cells.len() {
                        self.cells.remove(self.row);
                        self.cells.push(vec![' '; self.cols]);
                    }
                }
            }
            '@' => {
                let count = p0.max(1).min(self.cols.saturating_sub(self.col));
                if let Some(line) = self.cells.get_mut(self.row) {
                    for _ in 0..count {
                        if self.col < line.len() {
                            line.pop();
                            line.insert(self.col, ' ');
                        }
                    }
                }
            }
            'P' => {
                let count = p0.max(1).min(self.cols.saturating_sub(self.col));
                if let Some(line) = self.cells.get_mut(self.row) {
                    for _ in 0..count {
                        if self.col < line.len() {
                            line.remove(self.col);
                            line.push(' ');
                        }
                    }
                }
            }
            's' => {
                self.saved_row = self.row;
                self.saved_col = self.col;
            }
            'u' => {
                self.row = self.saved_row.min(self.rows.saturating_sub(1));
                self.col = self.saved_col.min(self.cols.saturating_sub(1));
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
        for ch in text.chars() {
            let state = std::mem::replace(&mut self.parse_state, AnsiParseState::Ground);
            match state {
                AnsiParseState::Ground => {
                    if ch == '\x1b' {
                        self.parse_state = AnsiParseState::Esc;
                    } else {
                        self.put_char(ch);
                    }
                }
                AnsiParseState::Esc => match ch {
                    '[' => {
                        self.parse_state = AnsiParseState::Csi(String::new());
                    }
                    ']' => {
                        self.parse_state = AnsiParseState::Osc;
                    }
                    'P' | 'X' | '^' | '_' => {
                        self.parse_state = AnsiParseState::Str;
                    }
                    '(' | ')' | '*' | '+' => {
                        self.parse_state = AnsiParseState::Charset;
                    }
                    '7' => {
                        self.saved_row = self.row;
                        self.saved_col = self.col;
                    }
                    '8' => {
                        self.row = self.saved_row.min(self.rows.saturating_sub(1));
                        self.col = self.saved_col.min(self.cols.saturating_sub(1));
                    }
                    'M' => {
                        if self.row > 0 {
                            self.row -= 1;
                        } else if !self.cells.is_empty() {
                            self.cells.pop();
                            self.cells.insert(0, vec![' '; self.cols]);
                        }
                    }
                    _ => {}
                },
                AnsiParseState::Csi(mut params) => {
                    if ('@'..='~').contains(&ch) {
                        self.apply_csi(&params, ch);
                    } else if params.len() < 64 {
                        params.push(ch);
                        self.parse_state = AnsiParseState::Csi(params);
                    }
                }
                AnsiParseState::Osc => {
                    if ch == '\x07' {
                        self.parse_state = AnsiParseState::Ground;
                    } else if ch == '\x1b' {
                        self.parse_state = AnsiParseState::OscEsc;
                    } else {
                        self.parse_state = AnsiParseState::Osc;
                    }
                }
                AnsiParseState::OscEsc => {
                    if ch == '\\' {
                        self.parse_state = AnsiParseState::Ground;
                    } else {
                        self.parse_state = AnsiParseState::Osc;
                    }
                }
                AnsiParseState::Str => {
                    if ch == '\x1b' {
                        self.parse_state = AnsiParseState::StrEsc;
                    } else {
                        self.parse_state = AnsiParseState::Str;
                    }
                }
                AnsiParseState::StrEsc => {
                    if ch == '\\' {
                        self.parse_state = AnsiParseState::Ground;
                    } else {
                        self.parse_state = AnsiParseState::Str;
                    }
                }
                AnsiParseState::Charset => {}
            }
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
    let mut current_lines: Vec<String> = current_text
        .lines()
        .map(str::to_owned)
        .filter(|line| !skip_transient || !is_transient_tool_line(line))
        .collect();
    if skip_transient {
        let hold_back = current_lines.len().min(2);
        let keep = current_lines.len().saturating_sub(hold_back);
        if keep == 0 {
            return None;
        }
        current_lines.truncate(keep);
    }
    if current_lines.is_empty() {
        return None;
    }

    if emitted_lines.is_empty() {
        let has_non_blank = current_lines.iter().any(|l| !l.trim().is_empty());
        if !has_non_blank {
            return None;
        }
        emitted_lines.extend(current_lines.iter().cloned());
        return Some(current_lines.join("\n"));
    }

    if current_lines.len() >= emitted_lines.len()
        && current_lines[..emitted_lines.len()] == emitted_lines[..]
    {
        let novel = &current_lines[emitted_lines.len()..];
        if !novel.iter().any(|l| !l.trim().is_empty()) {
            return None;
        }
        emitted_lines.extend(novel.iter().cloned());
        return Some(format!("\n{}", novel.join("\n")));
    }

    if let Some(prev_last) = emitted_lines.last().cloned()
        && !prev_last.trim().is_empty()
        && let Some(pos) = current_lines
            .iter()
            .rposition(|cur| cur.len() > prev_last.len() && cur.starts_with(&prev_last))
    {
        let suffix = current_lines[pos][prev_last.len()..].to_owned();
        if let Some(last_slot) = emitted_lines.last_mut() {
            last_slot.clone_from(&current_lines[pos]);
        }
        let trailing = &current_lines[pos + 1..];
        let mut out = suffix;
        if trailing.iter().any(|l| !l.trim().is_empty()) {
            emitted_lines.extend(trailing.iter().cloned());
            out.push('\n');
            out.push_str(&trailing.join("\n"));
        }
        if !out.is_empty() {
            return Some(out);
        }
    }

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
    let recent_start = emitted_lines.len().saturating_sub(400);
    let recent_slice = &emitted_lines[recent_start..];
    let novel: Vec<String> = current_lines[start..]
        .iter()
        .filter(|line| {
            let t = line.trim();
            if t.is_empty() {
                return true;
            }
            !recent_slice.iter().any(|prev| {
                let pt = prev.trim();
                pt == t
                    || (is_transient_tool_line(pt) && pt.starts_with(t))
                    || (pt.len() > t.len() && pt.starts_with(t))
            })
        })
        .cloned()
        .collect();

    let has_non_blank = novel.iter().any(|l| !l.trim().is_empty());
    if !has_non_blank {
        return None;
    }

    emitted_lines.extend(novel.iter().cloned());
    if emitted_lines.len() > MAX_EMITTED_LINES {
        let excess = emitted_lines.len() - MAX_EMITTED_LINES;
        emitted_lines.drain(0..excess);
    }
    Some(format!("\n{}", novel.join("\n")))
}

fn detect_blocking_screen_notice(lines: &[String]) -> Option<String> {
    let markers = [
        "login required",
        "please log in",
        "run `freebuff login`",
        "not logged in",
        "no active session",
        "session expired",
        "waiting room",
        "in queue",
        "position in queue",
        "rate limit",
        "sign in",
        "network error",
        "failed to fetch",
        "connection lost",
        "econnreset",
        "etimedout",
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

fn detect_blocking_status_ui_notice(
    lines: &[String],
    submitted_prompt: &str,
    extracted_response: &str,
) -> Option<String> {
    let prompt_single = sanitize_pty_prompt(submitted_prompt);
    let response_lines: Vec<&str> = extracted_response
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let status_lines: Vec<String> = lines
        .iter()
        .filter(|raw| {
            let cleaned = strip_box_edges(raw);
            if cleaned.is_empty() {
                return false;
            }
            let without_prompt_prefix = cleaned
                .trim_start_matches(['>', '❯', '›'])
                .trim_end_matches('⎘')
                .trim();
            if !prompt_single.is_empty()
                && (without_prompt_prefix == prompt_single
                    || cleaned == prompt_single
                    || (without_prompt_prefix.len() >= 6
                        && prompt_single.contains(without_prompt_prefix)))
            {
                return false;
            }
            if response_lines
                .iter()
                .any(|resp| *resp == cleaned || (cleaned.len() >= 6 && resp.contains(cleaned)))
            {
                return false;
            }
            true
        })
        .cloned()
        .collect();
    detect_blocking_screen_notice(&status_lines)
}

fn truncate_utf8_to_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn has_cmd_metacharacters(value: &str) -> bool {
    value.chars().any(|ch| {
        matches!(
            ch,
            '&' | '|' | '<' | '>' | '^' | '%' | '!' | '(' | ')' | '"' | '\r' | '\n'
        )
    })
}

fn prompt_anchor_index(lines: &[String], prompt_single: &str) -> Option<usize> {
    if prompt_single.is_empty() {
        return Some(0);
    }
    let short_needle: String = prompt_single.chars().take(32).collect();
    if let Some(idx) = lines.iter().rposition(|l| l.contains(&short_needle)) {
        let scan_end = (idx + 10).min(lines.len());
        if let Some(rel) = lines[idx..scan_end]
            .iter()
            .position(|l| l.contains('⎘') && !l.contains('△') && !l.contains('▽'))
        {
            return Some(idx + rel + 1);
        }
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

fn is_chrome_or_ad_box(box_lines: &[String], before_any_prose: bool) -> bool {
    if before_any_prose {
        return true;
    }
    let has_ad_tag_or_arrow = box_lines.iter().any(|l| {
        let inner = strip_box_edges(l);
        inner.contains('↗')
            || inner == "Ad"
            || inner.ends_with(" Ad")
            || inner.ends_with(" AD")
            || inner.starts_with("Ad ")
    });
    if has_ad_tag_or_arrow {
        return true;
    }
    let joined = box_lines
        .iter()
        .map(|l| strip_box_edges(l))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let ad_markers = [
        "sponsored",
        "advertisement",
        "upgrade to pro",
        "welcome to freebuff",
        "freebuff cli",
        "powered by codebuff",
        "enter a coding task",
        "press enter to send",
        "ctrl+c",
        "end session",
        "may use data for ai training",
        "your message is saved",
        "starting your model session",
        "http://",
        "https://",
        "learn more",
        "try now",
        "get started",
    ];
    ad_markers.iter().any(|m| joined.contains(m))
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
    let mut box_buf: Option<Vec<String>> = None;
    let mut last_blank = true;

    for raw_line in lines.iter().skip(start_idx) {
        let trimmed = raw_line.trim();
        if trimmed.contains("✕ End session")
            || trimmed.to_ascii_lowercase().contains("enter a coding task")
            || trimmed
                .to_ascii_lowercase()
                .contains("add to the current task")
        {
            break;
        }
        if trimmed.contains('⎘') && (trimmed.contains('△') || trimmed.contains('▽')) {
            continue;
        }
        if is_box_start_line(trimmed) {
            box_buf = Some(vec![trimmed.to_owned()]);
            continue;
        }
        if let Some(buf) = box_buf.as_mut() {
            buf.push(trimmed.to_owned());
            if is_box_end_line(trimmed) {
                let finished = box_buf.take().unwrap_or_default();
                if !is_chrome_or_ad_box(&finished, out_lines.is_empty()) {
                    for b in finished {
                        out_lines.push(b);
                    }
                    last_blank = false;
                }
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
        if let Some(base) = directories::BaseDirs::new() {
            let native_exe = base
                .home_dir()
                .join(".config")
                .join("manicode")
                .join("freebuff.exe");
            if native_exe.is_file() {
                return native_exe.to_string_lossy().into_owned();
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            let npm_cmd = PathBuf::from(&appdata).join("npm").join("freebuff.cmd");
            if npm_cmd.is_file() {
                return npm_cmd.to_string_lossy().into_owned();
            }
        }
        if let Ok(path_env) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_env) {
                for name in ["freebuff.exe", "freebuff.cmd", "freebuff.bat"] {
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

fn normalize_cwd(cwd: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    #[cfg(windows)]
    {
        let s = resolved.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    resolved
}

fn build_freebuff_command(cwd: &Path) -> Result<CommandBuilder, CoreError> {
    let abs_cwd = normalize_cwd(cwd);
    let cwd_str = abs_cwd.to_string_lossy().into_owned();
    let bin = resolve_freebuff_bin();
    let needs_cmd_wrapper = cfg!(windows)
        && (bin.to_ascii_lowercase().ends_with(".cmd")
            || bin.to_ascii_lowercase().ends_with(".bat")
            || bin.eq_ignore_ascii_case("freebuff"));
    let mut cmd = if needs_cmd_wrapper {
        if has_cmd_metacharacters(&cwd_str) {
            return Err(CoreError::InvalidConfig(
                "workspace path contains cmd.exe metacharacters unsupported by .cmd/.bat wrapper"
                    .to_owned(),
            ));
        }
        let mut c = CommandBuilder::new("cmd.exe");
        c.args(["/C", &bin, "--cwd", &cwd_str, "--trust-agents"]);
        c
    } else {
        let mut c = CommandBuilder::new(&bin);
        c.args(["--cwd", &cwd_str, "--trust-agents"]);
        c
    };
    cmd.cwd(&abs_cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("NO_COLOR", "1");
    Ok(cmd)
}

struct PtyProcessGuard {
    pid: Option<u32>,
}

impl PtyProcessGuard {
    const fn new(pid: Option<u32>) -> Self {
        Self { pid }
    }

    fn kill_now(&mut self) {
        if let Some(pid) = self.pid.take() {
            agent_tools::kill_process_tree(pid);
        }
    }
}

impl Drop for PtyProcessGuard {
    fn drop(&mut self) {
        self.kill_now();
    }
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

    let cmd = build_freebuff_command(cwd)?;
    let mut child = pair.slave.spawn_command(cmd).map_err(|err| {
        CoreError::InvalidConfig(format!("failed to launch Freebuff CLI in PTY: {err}"))
    })?;
    let mut proc_guard = PtyProcessGuard::new(child.process_id());
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().map_err(|err| {
        proc_guard.kill_now();
        let _ = child.kill();
        CoreError::InvalidConfig(format!("failed to attach Freebuff PTY reader: {err}"))
    })?;
    let writer = pair.master.take_writer().map_err(|err| {
        proc_guard.kill_now();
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
        let mut dsr_tail = Vec::<u8>::with_capacity(3);
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let slice = &buf[..n];
                    let mut scan = Vec::with_capacity(dsr_tail.len() + slice.len());
                    scan.extend_from_slice(&dsr_tail);
                    scan.extend_from_slice(slice);
                    if scan.windows(4).any(|w| w == b"\x1b[6n") {
                        let _ = dsr_write_tx.blocking_send(b"\x1b[1;1R".to_vec());
                    }
                    dsr_tail.clear();
                    let keep = slice.len().min(3);
                    dsr_tail.extend_from_slice(&slice[slice.len() - keep..]);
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
        let mut proc_guard = proc_guard;
        let _keep_master = master;
        let mut screen = VtScreen::new(usize::from(PTY_ROWS), usize::from(PTY_COLS));
        let startup_deadline = tokio::time::Instant::now() + STARTUP_MAX_WAIT;
        let mut saw_startup_ui = false;
        let mut saw_startup_notice = false;

        loop {
            let now = tokio::time::Instant::now();
            if now >= startup_deadline {
                break;
            }
            let wait_dur = if saw_startup_ui || saw_startup_notice {
                STARTUP_QUIET_SETTLE.min(startup_deadline.saturating_duration_since(now))
            } else {
                startup_deadline.saturating_duration_since(now)
            };
            tokio::select! {
                biased;
                () = tx.closed() => {
                    proc_guard.kill_now();
                    let _ = child.kill();
                    return;
                }
                chunk = raw_rx.recv() => {
                    match chunk {
                        Some(bytes) if !bytes.is_empty() => {
                            screen.feed_bytes(&bytes);
                            while let Ok(more) = raw_rx.try_recv() {
                                if !more.is_empty() {
                                    screen.feed_bytes(&more);
                                }
                            }
                            let lines = screen.lines();
                            if screen_has_idle_composer(&lines) {
                                saw_startup_ui = true;
                                saw_startup_notice = false;
                            } else if detect_blocking_screen_notice(&lines).is_some() {
                                saw_startup_notice = true;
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
            proc_guard.kill_now();
            let _ = child.kill();
            let _ = tx
                .send(Err(CoreError::InvalidConfig(format!(
                    "Freebuff CLI: {notice}"
                ))))
                .await;
            return;
        }

        let prompt_bytes = single_line_prompt.as_bytes();
        for chunk in prompt_bytes.chunks(256) {
            if write_tx.send(chunk.to_vec()).await.is_err() {
                proc_guard.kill_now();
                let _ = child.kill();
                let _ = tx
                    .send(Err(CoreError::InvalidConfig(
                        "failed to write prompt to Freebuff PTY".to_owned(),
                    )))
                    .await;
                return;
            }
            if prompt_bytes.len() > 256 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        if prompt_bytes.len() > 256 {
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        if write_tx.send(b"\r".to_vec()).await.is_err() {
            proc_guard.kill_now();
            let _ = child.kill();
            let _ = tx
                .send(Err(CoreError::InvalidConfig(
                    "failed to submit prompt to Freebuff PTY".to_owned(),
                )))
                .await;
            return;
        }

        let mut emitted_lines: Vec<String> = Vec::new();
        let mut emitted_bytes: usize = 0;
        let mut last_extracted_snapshot = String::new();
        let mut emitted_any = false;
        let mut saw_prompt_anchor = false;
        let mut saw_done_footer = false;
        let mut saw_followups = false;
        let mut busy = true;
        let mut last_meaningful_change = tokio::time::Instant::now();
        let mut screen_dirty = false;
        let mut extract_tick = tokio::time::interval(PTY_EXTRACT_INTERVAL);
        extract_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            let stall_dur = if saw_done_footer && saw_followups {
                RESPONSE_FOLLOWUPS_SETTLE
            } else if saw_done_footer {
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
                    proc_guard.kill_now();
                    let _ = child.kill();
                    return;
                }
                chunk = raw_rx.recv() => {
                    match chunk {
                        Some(bytes) => {
                            if !bytes.is_empty() {
                                screen.feed_bytes(&bytes);
                                screen_dirty = true;
                            }
                            while let Ok(more) = raw_rx.try_recv() {
                                if !more.is_empty() {
                                    screen.feed_bytes(&more);
                                    screen_dirty = true;
                                }
                            }
                        }
                        None => break,
                    }
                }
                _ = extract_tick.tick(), if screen_dirty => {
                    screen_dirty = false;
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
                    if visible_lines
                        .iter()
                        .any(|l| l.to_ascii_lowercase().contains("suggested followup"))
                    {
                        saw_followups = true;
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
                    let remaining = MAX_FREEBUFF_TURN_BYTES.saturating_sub(emitted_bytes);
                    if (!thinking || saw_done_footer)
                        && !extracted.is_empty()
                        && remaining > 0
                        && let Some(delta) = compute_novel_lines(
                            &mut emitted_lines,
                            &extracted,
                            !saw_done_footer,
                        )
                    {
                        let bounded = truncate_utf8_to_bytes(&delta, remaining);
                        if !bounded.is_empty() {
                            emitted_bytes = emitted_bytes.saturating_add(bounded.len());
                            emitted_any = true;
                            if tx
                                .send(Ok(StreamEvent::TextDelta(bounded.to_owned())))
                                .await
                                .is_err()
                            {
                                proc_guard.kill_now();
                                let _ = child.kill();
                                return;
                            }
                        }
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
        let remaining = MAX_FREEBUFF_TURN_BYTES.saturating_sub(emitted_bytes);
        if !final_extracted.is_empty()
            && remaining > 0
            && let Some(delta) = compute_novel_lines(&mut emitted_lines, &final_extracted, false)
        {
            let bounded = truncate_utf8_to_bytes(&delta, remaining);
            if !bounded.is_empty() {
                emitted_any = true;
                let _ = tx
                    .send(Ok(StreamEvent::TextDelta(bounded.to_owned())))
                    .await;
            }
        }

        proc_guard.kill_now();
        let _ = child.kill();
        if let Some(notice) =
            detect_blocking_status_ui_notice(&final_visible, &single_line_prompt, &final_extracted)
            && !saw_done_footer
        {
            let _ = tx
                .send(Err(CoreError::InvalidConfig(format!(
                    "Freebuff CLI: {notice}"
                ))))
                .await;
        } else if emitted_any {
            let _ = tx
                .send(Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }))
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
        VtScreen, compute_novel_lines, detect_blocking_screen_notice,
        detect_blocking_status_ui_notice, extract_response_from_screen, has_cmd_metacharacters,
        is_freebuff_model, sanitize_pty_prompt, strip_ansi_and_tui_chrome, strip_ansi_sequences,
        truncate_utf8_to_bytes,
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
    fn sanitize_pty_prompt_strips_c0_and_c1_control_characters() {
        assert_eq!(
            sanitize_pty_prompt("a\x1b[2Jb\x03c\x7fd\u{9b}31me\u{85}f\x00g"),
            "a [2Jb c d 31me f g"
        );
    }

    #[test]
    fn csi_scroll_up_count_is_capped_at_screen_rows() {
        let mut screen = VtScreen::new(4, 20);
        screen.feed("\x1b[1;1Hkeep-me");
        screen.feed("\x1b[4000000000S");
        assert!(screen.lines().iter().all(|l| l.trim().is_empty()));
        assert!(screen.all_lines().iter().any(|l| l == "keep-me"));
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
        let step1 = "Reading the repository...\n• List Directories writing\npath: .\nstill typing";
        let d1 = compute_novel_lines(&mut emitted, step1, true);
        assert_eq!(d1.as_deref(), Some("Reading the repository..."));

        let step2 = "Reading the repository...\n• List Directories\npath: .\nFound 8 crates in workspace.\nAll checks are clean.";
        let d2 = compute_novel_lines(&mut emitted, step2, false);
        assert_eq!(
            d2.as_deref(),
            Some(
                "\n• List Directories\npath: .\nFound 8 crates in workspace.\nAll checks are clean."
            )
        );

        let mut screen = VtScreen::new(4, 40);
        for i in 1..=7 {
            screen.feed(&format!("line-{i}\r\n"));
        }
        let all = screen.all_lines();
        assert!(all.iter().any(|l| l == "line-1"));
        assert!(all.iter().any(|l| l == "line-7"));
    }

    #[test]
    fn streams_incremental_word_suffix_without_duplicating_lines() {
        let mut emitted: Vec<String> = Vec::new();
        let d0 = compute_novel_lines(&mut emitted, "Scanning the `repo", true);
        assert_eq!(d0, None);
        let d1 = compute_novel_lines(
            &mut emitted,
            "Scanning the  repo  structure now.\nFound 3 issues.\nTail line",
            true,
        );
        assert_eq!(d1.as_deref(), Some("Scanning the  repo  structure now."));
        let d2 = compute_novel_lines(
            &mut emitted,
            "Scanning the  repo  structure now.\nFound 3 issues.",
            false,
        );
        assert_eq!(d2.as_deref(), Some("\nFound 3 issues."));
        assert_eq!(
            emitted,
            vec![
                "Scanning the  repo  structure now.".to_owned(),
                "Found 3 issues.".to_owned()
            ]
        );
    }

    #[test]
    fn vt_screen_handles_split_utf8_and_split_ansi_across_chunks() {
        let mut screen = VtScreen::new(6, 60);
        let full = "\x1b[1;1H• Hello \x1b[2;1H⎘ • 2s • △ ▽";
        let bytes = full.as_bytes();
        for b in bytes {
            screen.feed_bytes(&[*b]);
        }
        let lines = screen.lines();
        assert_eq!(lines[0], "• Hello");
        assert_eq!(lines[1], "⎘ • 2s • △ ▽");
    }

    #[test]
    fn preserves_assistant_ascii_box_while_stripping_ad_box() {
        let mut screen = VtScreen::new(16, 80);
        screen.feed("\x1b[1;1H[03:40 AM] Show architecture ⎘");
        screen.feed("\x1b[2;1H╭──────────────────────╮");
        screen.feed("\x1b[3;1H│ Sponsored Ad Banner  │");
        screen.feed("\x1b[4;1H╰──────────────────────╯");
        screen.feed("\x1b[5;1HHere is the layout:");
        screen.feed("\x1b[6;1H┌──────────────┐");
        screen.feed("\x1b[7;1H│ Desktop App  │");
        screen.feed("\x1b[8;1H└──────────────┘");
        screen.feed("\x1b[9;1H╭────────────────────────────────────────╮");
        screen.feed("\x1b[10;1H│ VoiceOS – AI Voice Assistant       Ad │");
        screen.feed("\x1b[11;1H│ Turn voice into action.   voiceos.com ↗ │");
        screen.feed("\x1b[12;1H╰────────────────────────────────────────╯");
        screen.feed("\x1b[13;1H⎘ • 2s • △ ▽");
        screen.feed("\x1b[14;1HSuggested followups:");
        screen.feed("\x1b[15;1H→ Token test");
        let extracted = extract_response_from_screen(&screen.lines(), "Show architecture", false);
        assert!(!extracted.contains("Sponsored Ad Banner"));
        assert!(!extracted.contains("VoiceOS"));
        assert!(!extracted.contains("voiceos.com"));
        assert!(extracted.contains("Here is the layout:"));
        assert!(extracted.contains("Desktop App"));
        assert!(extracted.contains("Suggested followups:"));
        assert!(extracted.contains("→ Token test"));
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

    #[tokio::test]
    #[ignore = "live local freebuff PTY multi-step tool test"]
    async fn live_freebuff_pty_handles_tool_call_and_multi_line_reply()
    -> Result<(), Box<dyn std::error::Error>> {
        use futures_util::StreamExt as _;
        use std::path::Path;

        let prompt = "Read Cargo.toml in this repo and reply with 2 short bullet points: the edition and how many workspace members there are.";
        let mut stream = super::stream_freebuff_pty(prompt.to_owned(), Path::new("../.."))?;
        let mut collected = String::new();
        while let Some(ev) = stream.next().await {
            match ev? {
                agent_core::StreamEvent::TextDelta(t) => collected.push_str(&t),
                agent_core::StreamEvent::Finished { .. } => break,
                _ => {}
            }
        }
        println!("LIVE MULTI-STEP FREEBUFF OUTPUT:\n{collected}\n---END---");
        assert!(
            collected.contains("2024") || collected.contains('8'),
            "expected Cargo.toml facts in {collected:?}"
        );
        assert!(
            !collected.contains('↗'),
            "expected ad banners to be stripped from {collected:?}"
        );
        Ok(())
    }

    #[test]
    fn truncate_utf8_to_bytes_respects_multibyte_boundaries() {
        assert_eq!(truncate_utf8_to_bytes("hello", 10), "hello");
        assert_eq!(truncate_utf8_to_bytes("a─b", 2), "a");
        assert_eq!(truncate_utf8_to_bytes("a─b", 4), "a─");
    }

    #[test]
    fn blocking_status_ui_notice_ignores_prompt_and_answer_text() {
        let visible = vec![
            "> Explain network error".to_owned(),
            "A network error happens when the remote peer closes the socket.".to_owned(),
        ];
        let extracted = "A network error happens when the remote peer closes the socket.";
        assert_eq!(
            detect_blocking_status_ui_notice(&visible, "Explain network error", extracted),
            None
        );

        let with_notice = vec![
            "> Explain network error".to_owned(),
            "│ Session expired. Please log in. │".to_owned(),
        ];
        assert!(
            detect_blocking_status_ui_notice(&with_notice, "Explain network error", "").is_some()
        );
    }

    #[test]
    fn detects_freebuff_cmd_metacharacters() {
        assert!(has_cmd_metacharacters(r"C:\Projects\R&D"));
        assert!(!has_cmd_metacharacters(r"C:\Projects\DarkHorse"));
    }
}
