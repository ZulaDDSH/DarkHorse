use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_DISCOVERED_PER_SOURCE: usize = 50;
const MAX_SCAN_BYTES: u64 = 4 * 1024 * 1024;
const MAX_IMPORT_MESSAGES: usize = 400;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalChatSummary {
    pub id: String,
    pub source: String,
    pub title: String,
    pub workspace_dir: Option<String>,
    pub message_count: usize,
    pub updated_at: String,
    pub file_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalChatMessage {
    pub role: String,
    pub content: String,
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn file_mtime_iso(path: &Path) -> String {
    let secs = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let secs_i64 = i64::try_from(secs).unwrap_or(0);
    DateTime::<Utc>::from_timestamp(secs_i64, 0)
        .unwrap_or_else(Utc::now)
        .to_rfc3339()
}

fn truncate_title(raw: &str) -> String {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Imported Chat");
    let clean: String = line.chars().take(72).collect();
    if line.chars().count() > 72 {
        format!("{clean}…")
    } else {
        clean
    }
}

fn extract_text_from_value(val: &Value) -> String {
    if let Some(s) = val.as_str() {
        return s.trim().to_owned();
    }
    if let Some(arr) = val.as_array() {
        let mut parts = Vec::new();
        for item in arr {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() {
                    parts.push(s.trim().to_owned());
                }
            } else if let Some(obj) = item.as_object() {
                let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
                if matches!(kind, "text" | "input_text" | "output_text" | "")
                    && let Some(text) = obj
                        .get("text")
                        .or_else(|| obj.get("content"))
                        .and_then(Value::as_str)
                    && !text.trim().is_empty()
                {
                    parts.push(text.trim().to_owned());
                }
            }
        }
        return parts.join("\n");
    }
    String::new()
}

fn collect_files_recursive(dir: &Path, ext: &str, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 || out.len() >= 250 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, ext, max_depth.saturating_sub(1), out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            out.push(path);
            if out.len() >= 250 {
                return;
            }
        }
    }
}

fn sort_newest_first(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| {
        let ma = std::fs::metadata(a).and_then(|m| m.modified()).ok();
        let mb = std::fs::metadata(b).and_then(|m| m.modified()).ok();
        mb.cmp(&ma)
    });
}

fn run_cli_capture(bin: &str, args: &[&str]) -> Option<String> {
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
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_claude_file(path: &Path) -> (Option<String>, Option<String>, Vec<ExternalChatMessage>) {
    let Ok(file) = File::open(path) else {
        return (None, None, Vec::new());
    };
    let reader = BufReader::new(file.take(MAX_SCAN_BYTES));
    let mut cwd: Option<String> = None;
    let mut first_user: Option<String> = None;
    let mut messages = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if cwd.is_none()
            && let Some(c) = val.get("cwd").and_then(Value::as_str)
            && !c.trim().is_empty()
        {
            cwd = Some(c.trim().to_owned());
        }
        let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "user" || kind == "assistant" {
            let content_val = val
                .pointer("/message/content")
                .or_else(|| val.get("content"));
            if let Some(cv) = content_val {
                let text = extract_text_from_value(cv);
                if !text.is_empty() {
                    if kind == "user" && first_user.is_none() {
                        first_user = Some(truncate_title(&text));
                    }
                    if messages.len() < MAX_IMPORT_MESSAGES {
                        messages.push(ExternalChatMessage {
                            role: kind.to_owned(),
                            content: text,
                        });
                    }
                }
            }
        }
    }
    (first_user, cwd, messages)
}

fn parse_codex_file(path: &Path) -> (Option<String>, Option<String>, Vec<ExternalChatMessage>) {
    let Ok(file) = File::open(path) else {
        return (None, None, Vec::new());
    };
    let reader = BufReader::new(file.take(MAX_SCAN_BYTES));
    let mut cwd: Option<String> = None;
    let mut first_user: Option<String> = None;
    let mut messages = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "session_meta"
            && cwd.is_none()
            && let Some(c) = val
                .pointer("/payload/cwd")
                .or_else(|| val.get("cwd"))
                .and_then(Value::as_str)
            && !c.trim().is_empty()
        {
            cwd = Some(c.trim().to_owned());
        } else if kind == "event_msg" {
            let ev_type = val
                .pointer("/payload/type")
                .and_then(Value::as_str)
                .unwrap_or("");
            let role = match ev_type {
                "user_message" => Some("user"),
                "agent_message" => Some("assistant"),
                _ => None,
            };
            if let Some(r) = role
                && let Some(text) = val
                    .pointer("/payload/message")
                    .or_else(|| val.pointer("/payload/text"))
                    .and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                let trimmed = text.trim().to_owned();
                if r == "user" && first_user.is_none() {
                    first_user = Some(truncate_title(&trimmed));
                }
                if messages.len() < MAX_IMPORT_MESSAGES {
                    messages.push(ExternalChatMessage {
                        role: r.to_owned(),
                        content: trimmed,
                    });
                }
            }
        } else if kind == "response_item" {
            let role = val
                .pointer("/payload/role")
                .and_then(Value::as_str)
                .unwrap_or("");
            if (role == "user" || role == "assistant")
                && let Some(cv) = val.pointer("/payload/content")
            {
                let text = extract_text_from_value(cv);
                if !text.is_empty() {
                    if role == "user" && first_user.is_none() {
                        first_user = Some(truncate_title(&text));
                    }
                    if messages.len() < MAX_IMPORT_MESSAGES {
                        messages.push(ExternalChatMessage {
                            role: role.to_owned(),
                            content: text,
                        });
                    }
                }
            }
        }
    }
    (first_user, cwd, messages)
}

fn extract_user_request_tag(raw: &str) -> String {
    if let Some(start) = raw.find("<USER_REQUEST>") {
        let after = &raw[start + "<USER_REQUEST>".len()..];
        let body = after
            .find("</USER_REQUEST>")
            .map_or(after, |end| &after[..end]);
        return body.trim().to_owned();
    }
    raw.trim().to_owned()
}

fn parse_antigravity_file(
    path: &Path,
) -> (Option<String>, Option<String>, Vec<ExternalChatMessage>) {
    let Ok(file) = File::open(path) else {
        return (None, None, Vec::new());
    };
    let reader = BufReader::new(file.take(MAX_SCAN_BYTES));
    let mut cwd: Option<String> = None;
    let mut first_user: Option<String> = None;
    let mut messages = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let kind = val
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_uppercase();
        if cwd.is_none() {
            if let Some(w) = val
                .get("workspace")
                .or_else(|| val.get("cwd"))
                .and_then(Value::as_str)
                && !w.trim().is_empty()
            {
                cwd = Some(w.trim().to_owned());
            } else if kind == "SYSTEM_MESSAGE"
                && let Some(content) = val.get("content").and_then(Value::as_str)
            {
                for l in content.lines() {
                    if let Some(idx) = l.find("Workspace:") {
                        let w = l[idx + "Workspace:".len()..].trim();
                        if !w.is_empty() {
                            cwd = Some(w.to_owned());
                            break;
                        }
                    }
                }
            }
        }
        let role = if kind == "USER_INPUT" {
            Some("user")
        } else if kind == "PLANNER_RESPONSE" {
            Some("assistant")
        } else {
            let role_raw = val
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if role_raw == "user" || role_raw == "human" {
                Some("user")
            } else if role_raw == "assistant" || role_raw == "model" {
                Some("assistant")
            } else {
                None
            }
        };
        if let Some(r) = role {
            let raw_text = val
                .get("content")
                .or_else(|| val.get("text"))
                .or_else(|| val.get("parts"))
                .map(extract_text_from_value)
                .unwrap_or_default();
            let text = if r == "user" {
                extract_user_request_tag(&raw_text)
            } else {
                raw_text
            };
            if !text.is_empty() {
                if r == "user" && first_user.is_none() {
                    first_user = Some(truncate_title(&text));
                }
                if messages.len() < MAX_IMPORT_MESSAGES {
                    messages.push(ExternalChatMessage {
                        role: r.to_owned(),
                        content: text,
                    });
                }
            }
        }
    }
    (first_user, cwd, messages)
}

fn parse_generic_chat_file(
    path: &Path,
) -> (Option<String>, Option<String>, Vec<ExternalChatMessage>) {
    let Ok(file) = File::open(path) else {
        return (None, None, Vec::new());
    };
    let mut raw = String::new();
    let _ = file.take(MAX_SCAN_BYTES).read_to_string(&mut raw);
    if raw.trim().is_empty() {
        return (None, None, Vec::new());
    }
    let mut cwd = None;
    let mut first_user = None;
    let mut messages = Vec::new();

    if let Ok(val) = serde_json::from_str::<Value>(&raw) {
        if let Some(c) = val
            .get("directory")
            .or_else(|| val.get("cwd"))
            .or_else(|| val.get("workspace_dir"))
            .and_then(Value::as_str)
        {
            cwd = Some(c.trim().to_owned());
        }
        let arr = val
            .get("messages")
            .and_then(Value::as_array)
            .or_else(|| val.as_array());
        if let Some(items) = arr {
            for item in items {
                let role = item
                    .get("role")
                    .or_else(|| item.pointer("/info/role"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let mapped = if role == "user" {
                    Some("user")
                } else if role == "assistant" || role == "model" {
                    Some("assistant")
                } else {
                    None
                };
                if let Some(r) = mapped {
                    let text = item
                        .get("content")
                        .or_else(|| item.get("parts"))
                        .or_else(|| item.get("text"))
                        .map(extract_text_from_value)
                        .unwrap_or_default();
                    if !text.is_empty() {
                        if r == "user" && first_user.is_none() {
                            first_user = Some(truncate_title(&text));
                        }
                        if messages.len() < MAX_IMPORT_MESSAGES {
                            messages.push(ExternalChatMessage {
                                role: r.to_owned(),
                                content: text,
                            });
                        }
                    }
                }
            }
        }
        return (first_user, cwd, messages);
    }

    for line in raw.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let role = val
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if (role == "user" || role == "assistant" || role == "model")
            && let Some(cv) = val.get("content").or_else(|| val.get("text"))
        {
            let text = extract_text_from_value(cv);
            if !text.is_empty() {
                let r = if role == "user" { "user" } else { "assistant" };
                if r == "user" && first_user.is_none() {
                    first_user = Some(truncate_title(&text));
                }
                if messages.len() < MAX_IMPORT_MESSAGES {
                    messages.push(ExternalChatMessage {
                        role: r.to_owned(),
                        content: text,
                    });
                }
            }
        }
    }
    (first_user, cwd, messages)
}

fn discover_opencode_chats() -> Vec<ExternalChatSummary> {
    let Some(stdout) = run_cli_capture("opencode", &["session", "list", "--format", "json"]) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&stdout) else {
        return Vec::new();
    };
    items
        .into_iter()
        .take(MAX_DISCOVERED_PER_SOURCE)
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.trim().to_owned();
            if id.is_empty() {
                return None;
            }
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map_or_else(|| format!("OpenCode {id}"), truncate_title);
            let workspace_dir = item
                .get("directory")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let updated_ms = item
                .get("updated")
                .or_else(|| item.get("created"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let updated_at = DateTime::<Utc>::from_timestamp_millis(updated_ms)
                .unwrap_or_else(Utc::now)
                .to_rfc3339();
            Some(ExternalChatSummary {
                id: id.clone(),
                source: "opencode".to_owned(),
                title,
                workspace_dir,
                message_count: 0,
                updated_at,
                file_path: id,
            })
        })
        .collect()
}

#[allow(clippy::too_many_lines)]
pub fn discover_external_chats() -> Vec<ExternalChatSummary> {
    let mut results = Vec::new();
    let Some(home) = home_dir() else {
        return results;
    };

    let claude_root = home.join(".claude").join("projects");
    if claude_root.is_dir() {
        let mut files = Vec::new();
        collect_files_recursive(&claude_root, "jsonl", 3, &mut files);
        sort_newest_first(&mut files);
        for path in files.into_iter().take(MAX_DISCOVERED_PER_SOURCE) {
            let (title, cwd, msgs) = parse_claude_file(&path);
            if msgs.is_empty() {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("claude-chat")
                .to_owned();
            results.push(ExternalChatSummary {
                id,
                source: "claude".to_owned(),
                title: title.unwrap_or_else(|| "Claude Code Session".to_owned()),
                workspace_dir: cwd,
                message_count: msgs.len(),
                updated_at: file_mtime_iso(&path),
                file_path: path.to_string_lossy().into_owned(),
            });
        }
    }

    let codex_root = home.join(".codex").join("sessions");
    if codex_root.is_dir() {
        let mut files = Vec::new();
        collect_files_recursive(&codex_root, "jsonl", 5, &mut files);
        sort_newest_first(&mut files);
        for path in files.into_iter().take(MAX_DISCOVERED_PER_SOURCE) {
            let (title, cwd, msgs) = parse_codex_file(&path);
            if msgs.is_empty() {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("codex-chat")
                .to_owned();
            results.push(ExternalChatSummary {
                id,
                source: "codex".to_owned(),
                title: title.unwrap_or_else(|| "Codex Session".to_owned()),
                workspace_dir: cwd,
                message_count: msgs.len(),
                updated_at: file_mtime_iso(&path),
                file_path: path.to_string_lossy().into_owned(),
            });
        }
    }

    let agy_root = home.join(".gemini").join("antigravity").join("brain");
    if agy_root.is_dir() {
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&agy_root) {
            for entry in entries.flatten() {
                let transcript = entry
                    .path()
                    .join(".system_generated")
                    .join("logs")
                    .join("transcript.jsonl");
                if transcript.is_file() {
                    files.push(transcript);
                }
            }
        }
        sort_newest_first(&mut files);
        for path in files.into_iter().take(MAX_DISCOVERED_PER_SOURCE) {
            let (title, cwd, msgs) = parse_antigravity_file(&path);
            if msgs.is_empty() {
                continue;
            }
            let id = path
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .and_then(|s| s.to_str())
                .unwrap_or("antigravity-chat")
                .to_owned();
            results.push(ExternalChatSummary {
                id,
                source: "antigravity".to_owned(),
                title: title.unwrap_or_else(|| "Antigravity Session".to_owned()),
                workspace_dir: cwd,
                message_count: msgs.len(),
                updated_at: file_mtime_iso(&path),
                file_path: path.to_string_lossy().into_owned(),
            });
        }
    }

    for freebuff_root in [
        home.join(".freebuff"),
        home.join(".codebuff"),
        home.join("AppData").join("Roaming").join("freebuff"),
    ] {
        if !freebuff_root.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        collect_files_recursive(&freebuff_root, "jsonl", 3, &mut files);
        sort_newest_first(&mut files);
        for path in files.into_iter().take(MAX_DISCOVERED_PER_SOURCE) {
            let (title, cwd, msgs) = parse_generic_chat_file(&path);
            if msgs.is_empty() {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("freebuff-chat")
                .to_owned();
            results.push(ExternalChatSummary {
                id,
                source: "freebuff".to_owned(),
                title: title.unwrap_or_else(|| "Freebuff Session".to_owned()),
                workspace_dir: cwd,
                message_count: msgs.len(),
                updated_at: file_mtime_iso(&path),
                file_path: path.to_string_lossy().into_owned(),
            });
        }
    }

    results.extend(discover_opencode_chats());
    results.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    results
}

pub fn read_external_chat_messages(
    source: &str,
    id_or_path: &str,
) -> Result<Vec<ExternalChatMessage>, String> {
    let trimmed = id_or_path.trim();
    if trimmed.is_empty() {
        return Err("chat path or session id is required".to_owned());
    }
    match source.trim().to_ascii_lowercase().as_str() {
        "opencode" => {
            if !crate::bridge::provider::is_safe_cli_identifier(trimmed) {
                return Err(format!(
                    "invalid OpenCode session id `{}`",
                    trimmed.escape_debug()
                ));
            }
            let stdout = run_cli_capture("opencode", &["export", trimmed])
                .ok_or_else(|| format!("failed to export OpenCode session `{trimmed}`"))?;
            let val: Value = serde_json::from_str(&stdout)
                .map_err(|err| format!("invalid OpenCode export JSON: {err}"))?;
            let mut out = Vec::new();
            if let Some(arr) = val.get("messages").and_then(Value::as_array) {
                for item in arr {
                    let role = item
                        .pointer("/info/role")
                        .or_else(|| item.get("role"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if role != "user" && role != "assistant" {
                        continue;
                    }
                    let text = item
                        .get("parts")
                        .or_else(|| item.get("content"))
                        .map(extract_text_from_value)
                        .unwrap_or_default();
                    if !text.is_empty() && out.len() < MAX_IMPORT_MESSAGES {
                        out.push(ExternalChatMessage {
                            role,
                            content: text,
                        });
                    }
                }
            }
            Ok(out)
        }
        "claude" => Ok(parse_claude_file(Path::new(trimmed)).2),
        "codex" => Ok(parse_codex_file(Path::new(trimmed)).2),
        "antigravity" => Ok(parse_antigravity_file(Path::new(trimmed)).2),
        _ => Ok(parse_generic_chat_file(Path::new(trimmed)).2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_import_rejects_session_ids_with_cmd_metacharacters() {
        let err = read_external_chat_messages("opencode", "ses_123&calc");
        assert!(matches!(err, Err(ref msg) if msg.contains("invalid OpenCode session id")));
    }

    #[test]
    fn parses_antigravity_transcript_format() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("dh-agy-import-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("transcript.jsonl");
        let sample = concat!(
            "{\"type\":\"USER_INPUT\",\"content\":\"<USER_REQUEST>\\nBuild archive feature\\n</USER_REQUEST>\\n<ADDITIONAL_METADATA>meta</ADDITIONAL_METADATA>\"}\n",
            "{\"type\":\"SYSTEM_MESSAGE\",\"content\":\"[agy-fast] Workspace: e:\\\\AI APP\\nGit: main\"}\n",
            "{\"type\":\"PLANNER_RESPONSE\",\"content\":\"Starting implementation now.\"}\n"
        );
        std::fs::write(&path, sample)?;
        let (title, cwd, msgs) = parse_antigravity_file(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(title.as_deref(), Some("Build archive feature"));
        assert_eq!(cwd.as_deref(), Some("e:\\AI APP"));
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[0].content, "Build archive feature");
        assert_eq!(msgs[1].role, "assistant");
        assert_eq!(msgs[1].content, "Starting implementation now.");
        Ok(())
    }
}
