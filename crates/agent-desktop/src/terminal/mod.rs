use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::Emitter;

pub const TERMINAL_OUTPUT_EVENT: &str = "terminal://output";
pub const TERMINAL_EXIT_EVENT: &str = "terminal://exit";
pub const DEFAULT_IDLE_EVICT_SECS: u64 = 15 * 60;

const MAX_LIVE_TERMINALS: usize = 6;
const READ_BUF_BYTES: usize = 8_192;
const MAX_REPLAY_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct TerminalOutputEvent {
    pub session_id: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalExitEvent {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalSpawnResult {
    pub created: bool,
    pub replay: String,
}

struct LiveTerminal {
    generation: u64,
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    output_buf: Arc<Mutex<VecDeque<u8>>>,
    last_active: Arc<Mutex<Instant>>,
    pid: Option<u32>,
}

enum TerminalSlot {
    Starting { generation: u64 },
    Running(LiveTerminal),
}

#[derive(Clone, Default)]
pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, TerminalSlot>>>,
    next_generation: Arc<AtomicU64>,
}

impl std::fmt::Debug for TerminalManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.sessions.lock().map_or(0, |g| g.len());
        f.debug_struct("TerminalManager")
            .field("active_sessions", &count)
            .finish_non_exhaustive()
    }
}

fn normalize_terminal_cwd(cwd: Option<&str>) -> PathBuf {
    let raw = cwd.map(str::trim).filter(|s| !s.is_empty()).map_or_else(
        || std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        PathBuf::from,
    );
    let resolved = std::fs::canonicalize(&raw).unwrap_or(raw);
    #[cfg(windows)]
    {
        let s = resolved.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    resolved
}

fn has_cmd_metacharacters(value: &str) -> bool {
    value.chars().any(|ch| {
        matches!(
            ch,
            '&' | '|' | '<' | '>' | '^' | '%' | '!' | '(' | ')' | '"' | '\r' | '\n'
        )
    })
}

fn resolve_freebuff_executable() -> String {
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

fn build_terminal_command(cwd: &Path, command: Option<&str>) -> Result<CommandBuilder, String> {
    let cwd_str = cwd.to_string_lossy().into_owned();
    let requested = command.map(str::trim).filter(|s| !s.is_empty());
    let mut cmd = match requested {
        None | Some("freebuff") => {
            let bin = resolve_freebuff_executable();
            let needs_cmd_wrapper = cfg!(windows)
                && (bin.to_ascii_lowercase().ends_with(".cmd")
                    || bin.to_ascii_lowercase().ends_with(".bat")
                    || bin.eq_ignore_ascii_case("freebuff"));
            if needs_cmd_wrapper {
                if has_cmd_metacharacters(&cwd_str) {
                    return Err(
                        "workspace path contains cmd.exe metacharacters unsupported by .cmd/.bat wrapper"
                            .to_owned(),
                    );
                }
                let mut c = CommandBuilder::new("cmd.exe");
                c.args(["/C", &bin, "--cwd", &cwd_str, "--trust-agents"]);
                c
            } else {
                let mut c = CommandBuilder::new(&bin);
                c.args(["--cwd", &cwd_str, "--trust-agents"]);
                c
            }
        }
        Some(other) => CommandBuilder::new(other),
    };
    cmd.cwd(cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    Ok(cmd)
}

fn decode_utf8_chunk(pending: &mut Vec<u8>, bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let mut combined = Vec::with_capacity(pending.len() + bytes.len());
    combined.extend_from_slice(pending);
    combined.extend_from_slice(bytes);
    pending.clear();

    let mut out = String::new();
    let mut offset = 0usize;
    while offset < combined.len() {
        match std::str::from_utf8(&combined[offset..]) {
            Ok(valid) => {
                out.push_str(valid);
                break;
            }
            Err(err) => {
                let valid_up_to = err.valid_up_to();
                if valid_up_to > 0
                    && let Ok(valid) = std::str::from_utf8(&combined[offset..offset + valid_up_to])
                {
                    out.push_str(valid);
                }
                offset += valid_up_to;
                if let Some(error_len) = err.error_len() {
                    out.push('\u{FFFD}');
                    offset += error_len;
                } else {
                    pending.extend_from_slice(&combined[offset..]);
                    break;
                }
            }
        }
    }
    out
}

fn append_bounded_utf8(buf: &mut VecDeque<u8>, text: &str, max_bytes: usize) {
    if text.is_empty() || max_bytes == 0 {
        return;
    }
    let bytes = text.as_bytes();
    if bytes.len() >= max_bytes {
        buf.clear();
        let mut start = bytes.len() - max_bytes;
        while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
            start += 1;
        }
        buf.extend(&bytes[start..]);
        return;
    }
    let needed = buf.len().saturating_add(bytes.len());
    if needed > max_bytes {
        let mut drop_count = needed - max_bytes;
        while drop_count < buf.len() && (buf[drop_count] & 0xC0) == 0x80 {
            drop_count += 1;
        }
        buf.drain(..drop_count.min(buf.len()));
    }
    buf.extend(bytes);
}

fn snapshot_replay_buffer(buf: &Arc<Mutex<VecDeque<u8>>>) -> String {
    match buf.lock() {
        Ok(guard) => {
            let bytes: Vec<u8> = guard.iter().copied().collect();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        Err(_) => String::new(),
    }
}

fn touch_last_active(last_active: &Arc<Mutex<Instant>>) {
    if let Ok(mut guard) = last_active.lock() {
        *guard = Instant::now();
    }
}

impl TerminalManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn release_starting_slot(&self, session_id: &str, generation: u64) {
        if let Ok(mut guard) = self.sessions.lock()
            && matches!(
                guard.get(session_id),
                Some(TerminalSlot::Starting { generation: g }) if *g == generation
            )
        {
            guard.remove(session_id);
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn spawn(
        &self,
        app: &tauri::AppHandle,
        session_id: &str,
        cwd: Option<&str>,
        cols: u16,
        rows: u16,
        command: Option<&str>,
    ) -> Result<TerminalSpawnResult, String> {
        let trimmed_id = session_id.trim();
        if trimmed_id.is_empty() {
            return Err("terminal session_id must not be empty".to_owned());
        }
        let cols = cols.clamp(40, 400);
        let rows = rows.clamp(10, 200);
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed) + 1;

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "terminal state lock poisoned".to_owned())?;
            if let Some(slot) = guard.get_mut(trimmed_id) {
                match slot {
                    TerminalSlot::Running(existing) => {
                        let _ = existing.master.resize(PtySize {
                            rows,
                            cols,
                            pixel_width: 0,
                            pixel_height: 0,
                        });
                        touch_last_active(&existing.last_active);
                        let replay = snapshot_replay_buffer(&existing.output_buf);
                        return Ok(TerminalSpawnResult {
                            created: false,
                            replay,
                        });
                    }
                    TerminalSlot::Starting { .. } => {
                        return Err("terminal session is already starting".to_owned());
                    }
                }
            }
            if guard.len() >= MAX_LIVE_TERMINALS {
                return Err(format!(
                    "maximum of {MAX_LIVE_TERMINALS} active terminals reached; close another terminal first"
                ));
            }
            guard.insert(trimmed_id.to_owned(), TerminalSlot::Starting { generation });
        }

        let abs_cwd = normalize_terminal_cwd(cwd);
        let cmd = match build_terminal_command(&abs_cwd, command) {
            Ok(cmd) => cmd,
            Err(err) => {
                self.release_starting_slot(trimmed_id, generation);
                return Err(err);
            }
        };

        let pty_system = native_pty_system();
        let pair = match pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        }) {
            Ok(pair) => pair,
            Err(err) => {
                self.release_starting_slot(trimmed_id, generation);
                return Err(format!("failed to open PTY: {err}"));
            }
        };

        let mut child = match pair.slave.spawn_command(cmd) {
            Ok(child) => child,
            Err(err) => {
                self.release_starting_slot(trimmed_id, generation);
                return Err(format!("failed to spawn terminal process: {err}"));
            }
        };
        let pid = child.process_id();
        drop(pair.slave);

        let mut reader = match pair.master.try_clone_reader() {
            Ok(reader) => reader,
            Err(err) => {
                self.release_starting_slot(trimmed_id, generation);
                if let Some(proc_pid) = pid {
                    agent_tools::kill_process_tree(proc_pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("failed to attach PTY reader: {err}"));
            }
        };
        let writer = match pair.master.take_writer() {
            Ok(writer) => writer,
            Err(err) => {
                self.release_starting_slot(trimmed_id, generation);
                if let Some(proc_pid) = pid {
                    agent_tools::kill_process_tree(proc_pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("failed to attach PTY writer: {err}"));
            }
        };
        let master = pair.master;
        let output_buf = Arc::new(Mutex::new(VecDeque::with_capacity(READ_BUF_BYTES)));
        let last_active = Arc::new(Mutex::new(Instant::now()));

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "terminal state lock poisoned".to_owned())?;
            let still_reserved = matches!(
                guard.get(trimmed_id),
                Some(TerminalSlot::Starting { generation: g }) if *g == generation
            );
            if !still_reserved {
                drop(guard);
                if let Some(proc_pid) = pid {
                    agent_tools::kill_process_tree(proc_pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err("terminal session was closed while starting".to_owned());
            }
            guard.insert(
                trimmed_id.to_owned(),
                TerminalSlot::Running(LiveTerminal {
                    generation,
                    master,
                    writer: Arc::new(Mutex::new(writer)),
                    output_buf: Arc::clone(&output_buf),
                    last_active: Arc::clone(&last_active),
                    pid,
                }),
            );
        }

        let app_handle = app.clone();
        let sessions_ref = Arc::clone(&self.sessions);
        let sid = trimmed_id.to_owned();
        std::thread::spawn(move || {
            let mut buf = [0u8; READ_BUF_BYTES];
            let mut pending_utf8 = Vec::<u8>::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let data = decode_utf8_chunk(&mut pending_utf8, &buf[..n]);
                        if !data.is_empty() {
                            if let Ok(mut out) = output_buf.lock() {
                                append_bounded_utf8(&mut out, &data, MAX_REPLAY_BYTES);
                            }
                            touch_last_active(&last_active);
                            let _ = app_handle.emit(
                                TERMINAL_OUTPUT_EVENT,
                                TerminalOutputEvent {
                                    session_id: sid.clone(),
                                    data,
                                },
                            );
                        }
                    }
                }
            }
            let removed_pid = match sessions_ref.lock() {
                Ok(mut guard) => {
                    let owned = matches!(
                        guard.get(&sid),
                        Some(TerminalSlot::Running(term)) if term.generation == generation
                    );
                    if owned {
                        match guard.remove(&sid) {
                            Some(TerminalSlot::Running(term)) => Some(term.pid),
                            _ => None,
                        }
                    } else {
                        None
                    }
                }
                Err(_) => None,
            };
            if let Some(maybe_pid) = removed_pid {
                if let Some(proc_pid) = maybe_pid {
                    agent_tools::kill_process_tree(proc_pid);
                }
                let _ = app_handle.emit(TERMINAL_EXIT_EVENT, TerminalExitEvent { session_id: sid });
            }
            let _ = child.wait();
        });

        Ok(TerminalSpawnResult {
            created: true,
            replay: String::new(),
        })
    }

    pub fn write(&self, session_id: &str, data: &str) -> Result<(), String> {
        let (writer, last_active) = {
            let guard = self
                .sessions
                .lock()
                .map_err(|_| "terminal state lock poisoned".to_owned())?;
            match guard.get(session_id) {
                Some(TerminalSlot::Running(term)) => {
                    (Arc::clone(&term.writer), Arc::clone(&term.last_active))
                }
                _ => return Err("terminal session is not running".to_owned()),
            }
        };
        touch_last_active(&last_active);
        let mut writer_guard = writer
            .lock()
            .map_err(|_| "terminal writer lock poisoned".to_owned())?;
        writer_guard
            .write_all(data.as_bytes())
            .map_err(|err| format!("failed to write to terminal: {err}"))?;
        writer_guard
            .flush()
            .map_err(|err| format!("failed to flush terminal: {err}"))?;
        Ok(())
    }

    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| "terminal state lock poisoned".to_owned())?;
        let Some(TerminalSlot::Running(term)) = guard.get_mut(session_id) else {
            return Ok(());
        };
        touch_last_active(&term.last_active);
        term.master
            .resize(PtySize {
                rows: rows.clamp(10, 200),
                cols: cols.clamp(40, 400),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("failed to resize terminal: {err}"))
    }

    pub fn kill(&self, session_id: &str) -> Result<(), String> {
        let removed = {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "terminal state lock poisoned".to_owned())?;
            guard.remove(session_id)
        };
        if let Some(TerminalSlot::Running(term)) = removed
            && let Some(pid) = term.pid
        {
            agent_tools::kill_process_tree(pid);
        }
        Ok(())
    }

    /// Kills terminals idle for at least `max_idle` and returns their session ids so the
    /// caller can emit [`TERMINAL_EXIT_EVENT`]; the reader thread no longer owns the slot
    /// once it is evicted, so it will not emit one itself.
    pub fn evict_idle(&self, max_idle: Duration) -> Vec<String> {
        let now = Instant::now();
        let evicted: Vec<(String, LiveTerminal)> = match self.sessions.lock() {
            Ok(mut guard) => {
                let stale_ids: Vec<String> = guard
                    .iter()
                    .filter_map(|(id, slot)| match slot {
                        TerminalSlot::Running(term) => {
                            let idle = term
                                .last_active
                                .lock()
                                .map_or(Duration::ZERO, |t| now.saturating_duration_since(*t));
                            (idle >= max_idle).then(|| id.clone())
                        }
                        TerminalSlot::Starting { .. } => None,
                    })
                    .collect();
                stale_ids
                    .into_iter()
                    .filter_map(|id| match guard.remove(&id) {
                        Some(TerminalSlot::Running(term)) => Some((id, term)),
                        _ => None,
                    })
                    .collect()
            }
            Err(_) => Vec::new(),
        };
        let mut ids = Vec::with_capacity(evicted.len());
        for (id, term) in evicted {
            if let Some(pid) = term.pid {
                agent_tools::kill_process_tree(pid);
            }
            ids.push(id);
        }
        ids
    }

    pub fn kill_all(&self) {
        let drained: Vec<TerminalSlot> = match self.sessions.lock() {
            Ok(mut guard) => guard.drain().map(|(_, v)| v).collect(),
            Err(_) => Vec::new(),
        };
        for slot in drained {
            if let TerminalSlot::Running(term) = slot
                && let Some(pid) = term.pid
            {
                agent_tools::kill_process_tree(pid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::{append_bounded_utf8, decode_utf8_chunk, has_cmd_metacharacters};

    #[cfg(unix)]
    #[test]
    fn evict_idle_reports_evicted_session_ids() -> Result<(), Box<dyn std::error::Error>> {
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        use portable_pty::{CommandBuilder, PtySize, native_pty_system};

        use super::{LiveTerminal, TerminalManager, TerminalSlot};

        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new("sleep");
        cmd.arg("30");
        let mut child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        let pid = child.process_id();
        drop(pair.slave);
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;

        let manager = TerminalManager::new();
        manager
            .sessions
            .lock()
            .map_err(|_| "terminal state lock poisoned")?
            .insert(
                "quiet".to_owned(),
                TerminalSlot::Running(LiveTerminal {
                    generation: 1,
                    master: pair.master,
                    writer: Arc::new(Mutex::new(writer)),
                    output_buf: Arc::new(Mutex::new(VecDeque::new())),
                    last_active: Arc::new(Mutex::new(Instant::now())),
                    pid,
                }),
            );

        assert_eq!(
            manager.evict_idle(Duration::from_secs(3600)),
            Vec::<String>::new()
        );
        let evicted = manager.evict_idle(Duration::ZERO);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(evicted, vec!["quiet".to_owned()]);
        assert_eq!(manager.evict_idle(Duration::ZERO), Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn decode_utf8_chunk_handles_split_multibyte_sequences() {
        let mut pending = Vec::new();
        let part1 = decode_utf8_chunk(&mut pending, b"hi \xe2\x94");
        assert_eq!(part1, "hi ");
        assert_eq!(pending, vec![0xe2, 0x94]);

        let part2 = decode_utf8_chunk(&mut pending, b"\x80 ok");
        assert_eq!(part2, "─ ok");
        assert_eq!(pending, [] as [u8; 0]);
    }

    #[test]
    fn append_bounded_utf8_preserves_char_boundaries() -> Result<(), std::str::Utf8Error> {
        let mut buf = VecDeque::new();
        append_bounded_utf8(&mut buf, "ab─cd", 5);
        let bytes: Vec<u8> = buf.iter().copied().collect();
        let s = std::str::from_utf8(&bytes)?;
        assert!(s.ends_with("cd"));
        assert!(s.len() <= 5);
        Ok(())
    }

    #[test]
    fn detects_cmd_metacharacters() {
        assert!(has_cmd_metacharacters(r"C:\Projects\R&D"));
        assert!(has_cmd_metacharacters(r"C:\Projects\%TEMP%"));
        assert!(!has_cmd_metacharacters(r"C:\Projects\DarkHorse App"));
    }
}
