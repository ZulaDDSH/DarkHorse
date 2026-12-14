use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::Emitter;

pub const TERMINAL_OUTPUT_EVENT: &str = "terminal://output";
pub const TERMINAL_EXIT_EVENT: &str = "terminal://exit";

const MAX_LIVE_TERMINALS: usize = 6;
const READ_BUF_BYTES: usize = 8_192;

#[derive(Debug, Clone, Serialize)]
pub struct TerminalOutputEvent {
    pub session_id: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalExitEvent {
    pub session_id: String,
}

struct LiveTerminal {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    pid: Option<u32>,
}

#[derive(Clone, Default)]
pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, LiveTerminal>>>,
}

impl std::fmt::Debug for TerminalManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.sessions.lock().map_or(0, |g| g.len());
        f.debug_struct("TerminalManager")
            .field("active_sessions", &count)
            .finish()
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

fn build_terminal_command(cwd: &Path, command: Option<&str>) -> CommandBuilder {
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
    cmd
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

impl TerminalManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn spawn(
        &self,
        app: &tauri::AppHandle,
        session_id: &str,
        cwd: Option<&str>,
        cols: u16,
        rows: u16,
        command: Option<&str>,
    ) -> Result<bool, String> {
        let trimmed_id = session_id.trim();
        if trimmed_id.is_empty() {
            return Err("terminal session_id must not be empty".to_owned());
        }
        let cols = cols.clamp(40, 400);
        let rows = rows.clamp(10, 200);

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "terminal state lock poisoned".to_owned())?;
            if let Some(existing) = guard.get_mut(trimmed_id) {
                let _ = existing.master.resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                });
                return Ok(false);
            }
            if guard.len() >= MAX_LIVE_TERMINALS {
                return Err(format!(
                    "maximum of {MAX_LIVE_TERMINALS} active terminals reached; close another terminal first"
                ));
            }
        }

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("failed to open PTY: {err}"))?;

        let abs_cwd = normalize_terminal_cwd(cwd);
        let cmd = build_terminal_command(&abs_cwd, command);
        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|err| format!("failed to spawn terminal process: {err}"))?;
        let pid = child.process_id();
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| format!("failed to attach PTY reader: {err}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|err| format!("failed to attach PTY writer: {err}"))?;
        let master = pair.master;

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "terminal state lock poisoned".to_owned())?;
            guard.insert(
                trimmed_id.to_owned(),
                LiveTerminal {
                    master,
                    writer,
                    pid,
                },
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
            if let Ok(mut guard) = sessions_ref.lock()
                && let Some(removed) = guard.remove(&sid)
                && let Some(proc_pid) = removed.pid
            {
                agent_tools::kill_process_tree(proc_pid);
            }
            let _ = app_handle.emit(TERMINAL_EXIT_EVENT, TerminalExitEvent { session_id: sid });
        });

        Ok(true)
    }

    pub fn write(&self, session_id: &str, data: &str) -> Result<(), String> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| "terminal state lock poisoned".to_owned())?;
        let Some(term) = guard.get_mut(session_id) else {
            return Err("terminal session is not running".to_owned());
        };
        term.writer
            .write_all(data.as_bytes())
            .map_err(|err| format!("failed to write to terminal: {err}"))?;
        term.writer
            .flush()
            .map_err(|err| format!("failed to flush terminal: {err}"))?;
        Ok(())
    }

    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| "terminal state lock poisoned".to_owned())?;
        let Some(term) = guard.get_mut(session_id) else {
            return Ok(());
        };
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
        if let Some(term) = removed
            && let Some(pid) = term.pid
        {
            agent_tools::kill_process_tree(pid);
        }
        Ok(())
    }

    pub fn kill_all(&self) {
        let drained: Vec<LiveTerminal> = match self.sessions.lock() {
            Ok(mut guard) => guard.drain().map(|(_, v)| v).collect(),
            Err(_) => Vec::new(),
        };
        for term in drained {
            if let Some(pid) = term.pid {
                agent_tools::kill_process_tree(pid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::decode_utf8_chunk;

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
}
