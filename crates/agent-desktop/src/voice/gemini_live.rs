use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::Arc;

use agent_core::CredentialStore;
use agent_protocol::ProviderKind;
use futures_util::{SinkExt as _, StreamExt as _};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};
use tokio::sync::{RwLock, mpsc};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

pub const SPARKY_LIVE_AUDIO_EVENT: &str = "sparky-live-audio";
pub const SPARKY_LIVE_TRANSCRIPT_EVENT: &str = "sparky-live-transcript";
pub const SPARKY_LIVE_STATE_EVENT: &str = "sparky-live-state";
pub const SPARKY_LIVE_TOOL_EVENT: &str = "sparky-live-tool";

pub const DEFAULT_LIVE_VOICE_NAME: &str = "Fenrir";
pub const PRIMARY_GEMINI_LIVE_MODEL: &str = "models/gemini-4-live";
pub const FALLBACK_GEMINI_LIVE_MODEL: &str = "models/gemini-2.5-flash-native-audio-preview-12-2025";

const GEMINI_LIVE_WS_BASE: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
const MAX_OUTBOUND_QUEUE: usize = 64;
const MAX_PCM_CHUNK_BASE64_BYTES: usize = 256 * 1024;
const MAX_SYSTEM_INSTRUCTION_CHARS: usize = 12_000;
const MAX_INSPECT_ENTRIES: usize = 40;
const MAX_QUERY_MATCHES: usize = 20;
const MAX_FILES_WALKED: usize = 200;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveProjectRef {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveAudioPayload {
    pub pcm24_base64: String,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveTranscriptPayload {
    pub role: String,
    pub text: String,
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveStatePayload {
    pub state: String,
    pub model: String,
    pub voice_name: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLiveToolPayload {
    pub id: String,
    pub name: String,
    pub args: Value,
    pub status: String,
    pub summary: String,
    pub needs_frontend: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GeminiLiveIncomingEvent {
    SetupComplete,
    AudioChunk {
        pcm24_base64: String,
    },
    InputTranscript {
        text: String,
        finished: bool,
    },
    OutputTranscript {
        text: String,
        finished: bool,
    },
    ToolCall {
        id: String,
        name: String,
        args: Value,
    },
    Interrupted,
    TurnComplete,
}

enum OutboundFrame {
    Audio(String),
    Text(String),
    ToolResponse {
        id: String,
        name: String,
        response: Value,
    },
    Close,
}

type LiveSessionSlot = Arc<RwLock<Option<(u64, mpsc::Sender<OutboundFrame>)>>>;

#[derive(Debug, Clone, Default)]
pub struct GeminiLiveSessionManager {
    state: LiveSessionSlot,
    next_session_id: Arc<std::sync::atomic::AtomicU64>,
}

pub fn resolve_gemini_api_key() -> Option<String> {
    if let Ok(store) = CredentialStore::default_store()
        && let Ok(Some(token)) = store.get(&ProviderKind::Custom("gemini".to_owned()))
    {
        let access = token.access_token.trim();
        if !access.is_empty() && !access.starts_with("http://") && !access.starts_with("https://") {
            return Some(access.to_owned());
        }
        if let Some(scope) = token.scope.as_deref().map(str::trim)
            && !scope.is_empty()
        {
            return Some(scope.to_owned());
        }
    }
    if let Ok(key) = std::env::var("GEMINI_API_KEY") {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    None
}

pub fn sanitize_live_voice_name(raw: Option<&str>) -> String {
    let candidate = raw.map_or("", str::trim);
    match candidate {
        "Fenrir" | "Puck" | "Charon" | "Orus" | "Aoede" | "Kore" | "Leda" | "Zephyr" => {
            candidate.to_owned()
        }
        _ => DEFAULT_LIVE_VOICE_NAME.to_owned(),
    }
}

#[allow(clippy::too_many_lines)]
pub fn build_live_setup_payload(model: &str, voice_name: &str, system_instruction: &str) -> Value {
    let clipped: String = system_instruction
        .chars()
        .take(MAX_SYSTEM_INSTRUCTION_CHARS)
        .collect();
    json!({
        "setup": {
            "model": model,
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": {
                    "voiceConfig": {
                        "prebuiltVoiceConfig": {
                            "voiceName": voice_name
                        }
                    }
                }
            },
            "inputAudioTranscription": {},
            "outputAudioTranscription": {},
            "systemInstruction": {
                "parts": [
                    { "text": clipped }
                ]
            },
            "tools": [
                {
                    "functionDeclarations": [
                        {
                            "name": "inspect_project_folder",
                            "description": "Inspect a real project folder on disk (lists files, checks git branch/status/recent commits, reads README/AGENTS summary, and optionally searches filenames or code for a query). Always call this before answering questions about a project folder.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "project": {
                                        "type": "STRING",
                                        "description": "Project name (e.g. MyApp) or full folder path on disk."
                                    },
                                    "query": {
                                        "type": "STRING",
                                        "description": "Optional filename or keyword to search for inside the project."
                                    }
                                },
                                "required": ["project"]
                            }
                        },
                        {
                            "name": "start_coding_task",
                            "description": "Create and launch a real DarkHorse coding chat/agent in a specific project folder on a chosen model, and track its progress.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "title": {
                                        "type": "STRING",
                                        "description": "Short task title."
                                    },
                                    "instructions": {
                                        "type": "STRING",
                                        "description": "Clear coding instructions for the agent to execute."
                                    },
                                    "project_folder": {
                                        "type": "STRING",
                                        "description": "Project name or folder path where the agent should work."
                                    },
                                    "model": {
                                        "type": "STRING",
                                        "description": "Optional AI model name requested by the user (e.g. claude-sonnet-4-6, gpt-5, gemini-3.5-flash)."
                                    },
                                    "team_mode": {
                                        "type": "BOOLEAN",
                                        "description": "Set to true to enable Team Mode on the new chat so the lead agent can spawn subagents in parallel."
                                    }
                                },
                                "required": ["title", "instructions", "project_folder"]
                            }
                        },
                        {
                            "name": "set_team_mode",
                            "description": "Enable or disable Team Mode (multi-agent subagent delegation) on the currently open chat or a specified thread.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "enabled": {
                                        "type": "BOOLEAN",
                                        "description": "True to turn Team Mode ON, false to turn it OFF."
                                    },
                                    "thread_id": {
                                        "type": "STRING",
                                        "description": "Optional thread ID; omit to toggle the currently open chat."
                                    }
                                },
                                "required": ["enabled"]
                            }
                        },
                        {
                            "name": "list_active_chats",
                            "description": "Get live status of all DarkHorse chats including Team Mode status, active/completed/failed subagent workers, pending approvals, errors, and recently finished summaries.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {}
                            }
                        },
                        {
                            "name": "create_kanban_card",
                            "description": "Add a new task card to the DarkHorse Kanban board.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "title": {
                                        "type": "STRING",
                                        "description": "Short card title."
                                    },
                                    "description": {
                                        "type": "STRING",
                                        "description": "Task details."
                                    },
                                    "column": {
                                        "type": "STRING",
                                        "description": "Lane: pending or auto."
                                    }
                                },
                                "required": ["title"]
                            }
                        },
                        {
                            "name": "send_to_current_chat",
                            "description": "Write and submit the user's dictated prompt or follow-up directly into the currently open DarkHorse chat session. Reserve this strictly for requests targeting the open chat; if the user asks to start a new chat or task in another project, call start_coding_task instead.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "prompt": {
                                        "type": "STRING",
                                        "description": "The exact, clean prompt or instruction to submit into the active chat session."
                                    }
                                },
                                "required": ["prompt"]
                            }
                        },
                        {
                            "name": "create_project_folder",
                            "description": "Create or register a top-level Project folder under Projects in DarkHorse's left sidebar (above Conversations), creating the directory on disk if needed and adding it to Sparky Project Locations. Always call this when the user asks to create, open, or add a project (never call start_coding_task instead of create_project_folder).",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "name": {
                                        "type": "STRING",
                                        "description": "Human-friendly project name (e.g. MyGame)."
                                    },
                                    "path": {
                                        "type": "STRING",
                                        "description": "Full folder path on disk (e.g. E:\\Projects\\MyGame). Optional if the project name already matches a configured Sparky Project Location."
                                    }
                                },
                                "required": ["name"]
                            }
                        },
                        {
                            "name": "search_second_brain",
                            "description": "Search DarkHorse's unified Second Brain memory store for notes, user preferences, past decisions, reflections, or project knowledge.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "query": {
                                        "type": "STRING",
                                        "description": "Keywords or topic to search in the Second Brain."
                                    },
                                    "limit": {
                                        "type": "INTEGER",
                                        "description": "Maximum number of notes to return (default 8)."
                                    }
                                },
                                "required": ["query"]
                            }
                        },
                        {
                            "name": "save_to_second_brain",
                            "description": "Create or update a durable note in DarkHorse's unified Second Brain memory store. Pass an existing id to modify a note, or omit id to create a new one.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "id": {
                                        "type": "STRING",
                                        "description": "Optional existing Second Brain note ID to modify."
                                    },
                                    "title": {
                                        "type": "STRING",
                                        "description": "Clear short title for the memory note."
                                    },
                                    "content": {
                                        "type": "STRING",
                                        "description": "Markdown content to store in the Second Brain."
                                    },
                                    "tags": {
                                        "type": "ARRAY",
                                        "items": { "type": "STRING" },
                                        "description": "Optional tags such as sparky, preference, or project name."
                                    },
                                    "pinned": {
                                        "type": "BOOLEAN",
                                        "description": "Whether to pin this note so Sparky always sees it."
                                    }
                                },
                                "required": ["title", "content"]
                            }
                        },
                        {
                            "name": "delete_from_second_brain",
                            "description": "Delete an outdated or unwanted note from DarkHorse's Second Brain by its note id.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "id": {
                                        "type": "STRING",
                                        "description": "The Second Brain note ID to delete."
                                    }
                                },
                                "required": ["id"]
                            }
                        },
                        {
                            "name": "learn_project",
                            "description": "Scan an accessible project folder on disk (AGENTS.md, README.md, stack, git branch/commits) and save its knowledge brief to Sparky's memory and DarkHorse's Second Brain.",
                            "parameters": {
                                "type": "OBJECT",
                                "properties": {
                                    "project": {
                                        "type": "STRING",
                                        "description": "Project name or folder path from configured Project Locations."
                                    }
                                },
                                "required": ["project"]
                            }
                        }
                    ]
                }
            ]
        }
    })
}

pub fn build_realtime_audio_payload(pcm16_base64: &str) -> Value {
    json!({
        "realtimeInput": {
            "audio": {
                "mimeType": "audio/pcm;rate=16000",
                "data": pcm16_base64
            }
        }
    })
}

pub fn build_client_text_payload(text: &str) -> Value {
    json!({
        "clientContent": {
            "turns": [
                {
                    "role": "user",
                    "parts": [{ "text": text }]
                }
            ],
            "turnComplete": true
        }
    })
}

pub fn build_tool_response_payload(id: &str, name: &str, response: &Value) -> Value {
    json!({
        "toolResponse": {
            "functionResponses": [
                {
                    "id": id,
                    "name": name,
                    "response": response
                }
            ]
        }
    })
}

pub fn parse_server_message(raw: &str) -> Vec<GeminiLiveIncomingEvent> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut events = Vec::new();

    if val.get("setupComplete").is_some() {
        events.push(GeminiLiveIncomingEvent::SetupComplete);
    }

    if let Some(calls) = val
        .get("toolCall")
        .and_then(|tc| tc.get("functionCalls"))
        .and_then(Value::as_array)
    {
        for call in calls {
            let id = call
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("call-0")
                .to_owned();
            let name = call
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if !name.is_empty() {
                let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
                events.push(GeminiLiveIncomingEvent::ToolCall { id, name, args });
            }
        }
    }

    if let Some(sc) = val.get("serverContent") {
        if sc
            .get("interrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            events.push(GeminiLiveIncomingEvent::Interrupted);
        }
        if let Some(in_tr) = sc.get("inputTranscription")
            && let Some(text) = in_tr.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            events.push(GeminiLiveIncomingEvent::InputTranscript {
                text: text.to_owned(),
                finished: in_tr
                    .get("finished")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        if let Some(out_tr) = sc.get("outputTranscription")
            && let Some(text) = out_tr.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            events.push(GeminiLiveIncomingEvent::OutputTranscript {
                text: text.to_owned(),
                finished: out_tr
                    .get("finished")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        if let Some(parts) = sc
            .get("modelTurn")
            .and_then(|mt| mt.get("parts"))
            .and_then(Value::as_array)
        {
            for part in parts {
                if let Some(inline) = part.get("inlineData") {
                    let mime = inline.get("mimeType").and_then(Value::as_str).unwrap_or("");
                    if mime.starts_with("audio/")
                        && let Some(data) = inline.get("data").and_then(Value::as_str)
                        && !data.is_empty()
                    {
                        events.push(GeminiLiveIncomingEvent::AudioChunk {
                            pcm24_base64: data.to_owned(),
                        });
                    }
                }
            }
        }
        if sc
            .get("turnComplete")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            events.push(GeminiLiveIncomingEvent::TurnComplete);
        }
    }

    events
}

fn resolve_project_path(
    query: &str,
    known_projects: &[SparkyLiveProjectRef],
) -> Option<(String, PathBuf)> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return known_projects
            .first()
            .map(|p| (p.name.clone(), PathBuf::from(&p.path)));
    }
    let needle = trimmed.to_ascii_lowercase().replace([' ', '-', '_'], "");
    for proj in known_projects {
        let norm_name = proj.name.to_ascii_lowercase().replace([' ', '-', '_'], "");
        if norm_name == needle || norm_name.contains(&needle) || needle.contains(&norm_name) {
            return Some((proj.name.clone(), PathBuf::from(&proj.path)));
        }
    }
    let candidate = PathBuf::from(trimmed);
    if candidate.is_dir() {
        let label = candidate
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(trimmed)
            .to_owned();
        return Some((label, candidate));
    }
    None
}

fn run_git_readonly(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = StdCommand::new("git");
    cmd.args(args).current_dir(dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

fn search_matching_paths(
    dir: &Path,
    query_lower: &str,
    depth: usize,
    walked: &mut usize,
    matches: &mut Vec<String>,
) {
    if *walked >= MAX_FILES_WALKED || matches.len() >= MAX_QUERY_MATCHES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *walked >= MAX_FILES_WALKED || matches.len() >= MAX_QUERY_MATCHES {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            ".git" | "target" | "node_modules" | "dist" | "build" | ".next" | "__pycache__"
        ) {
            continue;
        }
        *walked += 1;
        if name.to_ascii_lowercase().contains(query_lower) {
            matches.push(path.display().to_string());
        }
        if depth > 0 && path.is_dir() {
            search_matching_paths(&path, query_lower, depth - 1, walked, matches);
        }
    }
}

pub fn inspect_project_folder_on_disk(
    project: &str,
    query: Option<&str>,
    known_projects: &[SparkyLiveProjectRef],
) -> (Value, String) {
    let Some((label, root)) = resolve_project_path(project, known_projects) else {
        let known_list: Vec<String> = known_projects
            .iter()
            .map(|p| format!("{} ({})", p.name, p.path))
            .collect();
        let summary = format!("Project \"{project}\" not found in configured folders");
        return (
            json!({
                "ok": false,
                "error": summary,
                "configured_projects": known_list
            }),
            summary,
        );
    };

    if !root.is_dir() {
        let summary = format!("Folder does not exist: {}", root.display());
        return (json!({ "ok": false, "error": summary }), summary);
    }

    let mut top_entries = Vec::new();
    if let Ok(read_dir) = fs::read_dir(&root) {
        for entry in read_dir.flatten().take(MAX_INSPECT_ENTRIES) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" {
                continue;
            }
            let suffix = if entry.path().is_dir() { "/" } else { "" };
            top_entries.push(format!("{name}{suffix}"));
        }
    }
    top_entries.sort();

    let git_branch = run_git_readonly(&root, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let git_status = run_git_readonly(&root, &["status", "--short"]);
    let git_log = run_git_readonly(&root, &["log", "-n", "5", "--oneline"]);

    let mut readme_excerpt = None;
    for candidate in ["README.md", "AGENTS.md", "CLAUDE.md"] {
        let path = root.join(candidate);
        if path.is_file()
            && let Ok(content) = fs::read_to_string(&path)
        {
            let clipped: String = content.chars().take(1_200).collect();
            readme_excerpt = Some((candidate.to_owned(), clipped));
            break;
        }
    }

    let mut matches = Vec::new();
    if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        let mut walked = 0;
        search_matching_paths(&root, &q.to_ascii_lowercase(), 3, &mut walked, &mut matches);
    }

    let modified_count = git_status.as_ref().map_or(0, |s| s.lines().count());
    let branch_label = git_branch.as_deref().unwrap_or("no-git");
    let summary = format!(
        "{label} ({branch_label}) · {} items, {modified_count} modified{}",
        top_entries.len(),
        if matches.is_empty() {
            String::new()
        } else {
            format!(", {} matches", matches.len())
        }
    );

    let payload = json!({
        "ok": true,
        "project": label,
        "path": root.display().to_string(),
        "top_level_entries": top_entries,
        "git_branch": git_branch,
        "git_status_short": git_status,
        "recent_commits": git_log,
        "doc_excerpt": readme_excerpt.map(|(file, text)| json!({ "file": file, "excerpt": text })),
        "query_matches": matches
    });

    (payload, summary)
}

fn emit_state(app: &AppHandle, state: &str, model: &str, voice_name: &str, detail: Option<String>) {
    let _ = app.emit(
        SPARKY_LIVE_STATE_EVENT,
        SparkyLiveStatePayload {
            state: state.to_owned(),
            model: model.to_owned(),
            voice_name: voice_name.to_owned(),
            detail,
        },
    );
}

fn emit_tool(
    app: &AppHandle,
    id: &str,
    name: &str,
    args: Value,
    status: &str,
    summary: &str,
    needs_frontend: bool,
) {
    let _ = app.emit(
        SPARKY_LIVE_TOOL_EVENT,
        SparkyLiveToolPayload {
            id: id.to_owned(),
            name: name.to_owned(),
            args,
            status: status.to_owned(),
            summary: summary.to_owned(),
            needs_frontend,
        },
    );
}

impl GeminiLiveSessionManager {
    pub async fn start(
        &self,
        app: AppHandle,
        voice_name: Option<String>,
        system_instruction: String,
        known_projects: Vec<SparkyLiveProjectRef>,
    ) -> Result<SparkyLiveStatePayload, String> {
        let Some(api_key) = resolve_gemini_api_key() else {
            return Err(
                "No Google Gemini API key found. Connect Gemini in Settings -> Connectors or Sparky Setup to use Gemini Live."
                    .to_owned(),
            );
        };

        self.stop().await;

        let resolved_voice = sanitize_live_voice_name(voice_name.as_deref());
        let (tx, rx) = mpsc::channel::<OutboundFrame>(MAX_OUTBOUND_QUEUE);
        let loop_tx = tx.clone();
        let session_id = self
            .next_session_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .saturating_add(1);
        {
            let mut guard = self.state.write().await;
            *guard = Some((session_id, tx));
        }

        let state_slot = self.state.clone();
        let voice_clone = resolved_voice.clone();
        let initial_state = SparkyLiveStatePayload {
            state: "connecting".to_owned(),
            model: PRIMARY_GEMINI_LIVE_MODEL.to_owned(),
            voice_name: resolved_voice,
            detail: Some("Connecting to Gemini Live native audio...".to_owned()),
        };

        tokio::spawn(async move {
            run_live_loop(
                app,
                api_key,
                voice_clone,
                system_instruction,
                known_projects,
                loop_tx,
                rx,
                state_slot,
                session_id,
            )
            .await;
        });

        Ok(initial_state)
    }

    pub async fn send_audio(&self, pcm16_base64: String) -> Result<(), String> {
        if pcm16_base64.len() > MAX_PCM_CHUNK_BASE64_BYTES {
            return Err("audio chunk exceeds size limit".to_owned());
        }
        let sender = self.state.read().await.as_ref().map(|(_, tx)| tx.clone());
        let Some(tx) = sender else {
            return Err("no active live voice session".to_owned());
        };
        let _ = tx.try_send(OutboundFrame::Audio(pcm16_base64));
        Ok(())
    }

    pub async fn send_text(&self, text: String) -> Result<(), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let sender = self.state.read().await.as_ref().map(|(_, tx)| tx.clone());
        let Some(tx) = sender else {
            return Err("no active live voice session".to_owned());
        };
        tx.send(OutboundFrame::Text(trimmed.to_owned()))
            .await
            .map_err(|_| "live voice session closed".to_owned())
    }

    pub async fn send_tool_response(
        &self,
        id: String,
        name: String,
        response: Value,
    ) -> Result<(), String> {
        let sender = self.state.read().await.as_ref().map(|(_, tx)| tx.clone());
        let Some(tx) = sender else {
            return Err("no active live voice session".to_owned());
        };
        tx.send(OutboundFrame::ToolResponse { id, name, response })
            .await
            .map_err(|_| "live voice session closed".to_owned())
    }

    pub async fn stop(&self) {
        let prev = self.state.write().await.take();
        if let Some((_, tx)) = prev {
            let _ = tx.try_send(OutboundFrame::Close);
        }
    }
}

fn emit_state_if_changed(
    app: &AppHandle,
    last_state: &mut String,
    state: &str,
    model: &str,
    voice_name: &str,
    detail: Option<String>,
) {
    if state != "closed" && detail.is_none() && last_state == state {
        return;
    }
    state.clone_into(last_state);
    emit_state(app, state, model, voice_name, detail);
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn execute_sparky_memory_tool(
    name: &str,
    args: &Value,
    known_projects: &[SparkyLiveProjectRef],
) -> (Value, String) {
    let mem_dir = agent_core::default_global_memory_dir();
    let sparky_dir = crate::sparky_persona::default_sparky_persona_dir();
    match name {
        "search_second_brain" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(8);
            match crate::sparky_memory::second_brain_search_at(&mem_dir, query, limit) {
                Ok(hits) => {
                    let summary =
                        format!("Found {} Second Brain notes for \"{query}\"", hits.len());
                    (json!({ "ok": true, "hits": hits }), summary)
                }
                Err(err) => (json!({ "ok": false, "error": err }), err),
            }
        }
        "save_to_second_brain" => {
            let id = args.get("id").and_then(Value::as_str).map(str::to_owned);
            let title = args.get("title").and_then(Value::as_str).unwrap_or("");
            let content = args.get("content").and_then(Value::as_str).unwrap_or("");
            let pinned = args.get("pinned").and_then(Value::as_bool).unwrap_or(false);
            let tags: Vec<String> = args.get("tags").and_then(Value::as_array).map_or_else(
                || vec!["sparky".to_owned()],
                |arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                },
            );
            match crate::sparky_memory::second_brain_save_at(
                &mem_dir, id, title, content, tags, pinned,
            ) {
                Ok(saved) => {
                    let summary = format!("Saved \"{}\" to Second Brain", saved.title);
                    (json!({ "ok": true, "note": saved }), summary)
                }
                Err(err) => (json!({ "ok": false, "error": err }), err),
            }
        }
        "delete_from_second_brain" => {
            let id = args.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::sparky_memory::second_brain_delete_at(&mem_dir, id) {
                Ok(deleted) => {
                    let summary = if deleted {
                        format!("Deleted Second Brain note {id}")
                    } else {
                        format!("Second Brain note {id} not found")
                    };
                    (json!({ "ok": deleted, "deleted": deleted }), summary)
                }
                Err(err) => (json!({ "ok": false, "error": err }), err),
            }
        }
        "learn_project" => {
            let project = args.get("project").and_then(Value::as_str).unwrap_or("");
            let Some((label, root)) = resolve_project_path(project, known_projects) else {
                let summary = format!("Project \"{project}\" not found in configured folders");
                return (json!({ "ok": false, "error": summary }), summary);
            };
            let prefs = crate::sparky_memory::load_learning_prefs_at(&sparky_dir);
            let target = crate::sparky_memory::SparkyProjectTarget {
                name: label,
                path: root.display().to_string(),
            };
            match crate::sparky_memory::scan_project_at(
                &sparky_dir,
                &mem_dir,
                &target,
                prefs.sync_second_brain,
            ) {
                Ok(brief) => {
                    let summary = format!("Learned project: {}", brief.summary);
                    (json!({ "ok": true, "brief": brief }), summary)
                }
                Err(err) => (json!({ "ok": false, "error": err }), err),
            }
        }
        _ => (
            json!({ "ok": false, "error": "unsupported memory tool" }),
            "Unsupported memory tool".to_owned(),
        ),
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn handle_server_text(
    app: &AppHandle,
    model: &str,
    voice_name: &str,
    txt: &str,
    known_projects: &[SparkyLiveProjectRef],
    loop_tx: &mpsc::Sender<OutboundFrame>,
    setup_done: &mut bool,
    last_state: &mut String,
) {
    for ev in parse_server_message(txt) {
        match ev {
            GeminiLiveIncomingEvent::SetupComplete => {
                *setup_done = true;
                emit_state_if_changed(app, last_state, "listening", model, voice_name, None);
            }
            GeminiLiveIncomingEvent::AudioChunk { pcm24_base64 } => {
                emit_state_if_changed(app, last_state, "speaking", model, voice_name, None);
                let _ = app.emit(
                    SPARKY_LIVE_AUDIO_EVENT,
                    SparkyLiveAudioPayload {
                        pcm24_base64,
                        sample_rate: 24_000,
                    },
                );
            }
            GeminiLiveIncomingEvent::InputTranscript { text, finished } => {
                let _ = app.emit(
                    SPARKY_LIVE_TRANSCRIPT_EVENT,
                    SparkyLiveTranscriptPayload {
                        role: "user".to_owned(),
                        text,
                        finished,
                    },
                );
            }
            GeminiLiveIncomingEvent::OutputTranscript { text, finished } => {
                let _ = app.emit(
                    SPARKY_LIVE_TRANSCRIPT_EVENT,
                    SparkyLiveTranscriptPayload {
                        role: "assistant".to_owned(),
                        text,
                        finished,
                    },
                );
            }
            GeminiLiveIncomingEvent::ToolCall { id, name, args } => {
                emit_state_if_changed(app, last_state, "thinking", model, voice_name, None);
                if name == "inspect_project_folder" {
                    let project = args
                        .get("project")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let query = args.get("query").and_then(Value::as_str).map(str::to_owned);
                    emit_tool(
                        app,
                        &id,
                        &name,
                        args.clone(),
                        "running",
                        &format!(
                            "Inspecting {}…",
                            if project.is_empty() {
                                "project"
                            } else {
                                &project
                            }
                        ),
                        false,
                    );
                    let app_clone = app.clone();
                    let tx_clone = loop_tx.clone();
                    let projects_clone = known_projects.to_vec();
                    let id_clone = id.clone();
                    let name_clone = name.clone();
                    tokio::spawn(async move {
                        let (result, summary) = tokio::task::spawn_blocking(move || {
                            inspect_project_folder_on_disk(
                                &project,
                                query.as_deref(),
                                &projects_clone,
                            )
                        })
                        .await
                        .unwrap_or_else(|err| {
                            let msg = format!("Inspection failed: {err}");
                            (json!({ "ok": false, "error": msg }), msg)
                        });
                        let status = if result.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                            "done"
                        } else {
                            "error"
                        };
                        emit_tool(
                            &app_clone,
                            &id_clone,
                            &name_clone,
                            args,
                            status,
                            &summary,
                            false,
                        );
                        let _ = tx_clone
                            .send(OutboundFrame::ToolResponse {
                                id: id_clone,
                                name: name_clone,
                                response: result,
                            })
                            .await;
                    });
                } else if matches!(
                    name.as_str(),
                    "search_second_brain"
                        | "save_to_second_brain"
                        | "delete_from_second_brain"
                        | "learn_project"
                ) {
                    emit_tool(
                        app,
                        &id,
                        &name,
                        args.clone(),
                        "running",
                        &format!("Running {name}…"),
                        false,
                    );
                    let app_clone = app.clone();
                    let tx_clone = loop_tx.clone();
                    let projects_clone = known_projects.to_vec();
                    let id_clone = id.clone();
                    let name_clone = name.clone();
                    let args_clone = args.clone();
                    tokio::spawn(async move {
                        let name_inner = name_clone.clone();
                        let args_inner = args_clone.clone();
                        let (result, summary) = tokio::task::spawn_blocking(move || {
                            execute_sparky_memory_tool(&name_inner, &args_inner, &projects_clone)
                        })
                        .await
                        .unwrap_or_else(|err| {
                            let msg = format!("Memory tool failed: {err}");
                            (json!({ "ok": false, "error": msg }), msg)
                        });
                        let status = if result.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                            "done"
                        } else {
                            "error"
                        };
                        emit_tool(
                            &app_clone,
                            &id_clone,
                            &name_clone,
                            args_clone,
                            status,
                            &summary,
                            false,
                        );
                        let _ = tx_clone
                            .send(OutboundFrame::ToolResponse {
                                id: id_clone,
                                name: name_clone,
                                response: result,
                            })
                            .await;
                    });
                } else if name == "create_project_folder" {
                    let proj_name = args
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    let raw_path_input = args
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    let resolved_from_known = if raw_path_input.is_empty() && !proj_name.is_empty()
                    {
                        resolve_project_path(&proj_name, known_projects)
                            .map(|(label, path)| (label, path.display().to_string()))
                    } else {
                        None
                    };
                    let (effective_name, raw_path) = match resolved_from_known {
                        Some((label, path)) => {
                            let chosen_name = if proj_name.is_empty() {
                                label
                            } else {
                                proj_name.clone()
                            };
                            (chosen_name, path)
                        }
                        None => (proj_name.clone(), raw_path_input),
                    };
                    if raw_path.is_empty() {
                        let summary = "Missing folder path for create_project_folder".to_owned();
                        emit_tool(app, &id, &name, args, "error", &summary, false);
                        let tx_clone = loop_tx.clone();
                        let id_clone = id.clone();
                        let name_clone = name.clone();
                        tokio::spawn(async move {
                            let _ = tx_clone
                                .send(OutboundFrame::ToolResponse {
                                    id: id_clone,
                                    name: name_clone,
                                    response: json!({
                                        "ok": false,
                                        "error": "No folder path provided and no configured Project Location matched that name. Ask the user for the full folder path."
                                    }),
                                })
                                .await;
                        });
                    } else {
                        let dir = PathBuf::from(&raw_path);
                        match fs::create_dir_all(&dir) {
                            Ok(()) => {
                                let final_name = if effective_name.is_empty() {
                                    dir.file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or(&raw_path)
                                        .to_owned()
                                } else {
                                    effective_name
                                };
                                let resolved = dir.display().to_string();
                                let summary = format!("Opening project {final_name} ({resolved})");
                                emit_tool(
                                    app,
                                    &id,
                                    &name,
                                    json!({ "name": final_name, "path": resolved }),
                                    "running",
                                    &summary,
                                    true,
                                );
                            }
                            Err(err) => {
                                let summary = format!("Failed to create folder {raw_path}: {err}");
                                emit_tool(app, &id, &name, args, "error", &summary, false);
                                let tx_clone = loop_tx.clone();
                                let id_clone = id.clone();
                                let name_clone = name.clone();
                                tokio::spawn(async move {
                                    let _ = tx_clone
                                        .send(OutboundFrame::ToolResponse {
                                            id: id_clone,
                                            name: name_clone,
                                            response: json!({ "ok": false, "error": summary }),
                                        })
                                        .await;
                                });
                            }
                        }
                    }
                } else {
                    let running_label = match name.as_str() {
                        "start_coding_task" => {
                            let title = args.get("title").and_then(Value::as_str).unwrap_or("task");
                            format!("Launching chat: {title}…")
                        }
                        "create_kanban_card" => {
                            let title = args.get("title").and_then(Value::as_str).unwrap_or("card");
                            format!("Creating Kanban card: {title}…")
                        }
                        "list_active_chats" => "Checking live chats & teams…".to_owned(),
                        "set_team_mode" => {
                            let enabled =
                                args.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                            if enabled {
                                "Enabling Team Mode…".to_owned()
                            } else {
                                "Disabling Team Mode…".to_owned()
                            }
                        }
                        "send_to_current_chat" => "Sending to current chat…".to_owned(),
                        _ => format!("Running {name}…"),
                    };
                    emit_tool(app, &id, &name, args, "running", &running_label, true);
                }
            }
            GeminiLiveIncomingEvent::Interrupted => {
                emit_state_if_changed(app, last_state, "interrupted", model, voice_name, None);
            }
            GeminiLiveIncomingEvent::TurnComplete => {
                emit_state_if_changed(app, last_state, "listening", model, voice_name, None);
            }
        }
    }
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
async fn run_live_loop(
    app: AppHandle,
    api_key: String,
    voice_name: String,
    system_instruction: String,
    known_projects: Vec<SparkyLiveProjectRef>,
    loop_tx: mpsc::Sender<OutboundFrame>,
    mut rx: mpsc::Receiver<OutboundFrame>,
    state_slot: LiveSessionSlot,
    session_id: u64,
) {
    let models = [PRIMARY_GEMINI_LIVE_MODEL, FALLBACK_GEMINI_LIVE_MODEL];
    let mut last_error: Option<String> = None;

    for (idx, model) in models.iter().enumerate() {
        emit_state(
            &app,
            "connecting",
            model,
            &voice_name,
            Some(format!("Connecting to {model}...")),
        );
        let url = format!("{GEMINI_LIVE_WS_BASE}?key={api_key}");
        let Ok((ws_stream, _)) = connect_async(&url).await else {
            last_error = Some("Unable to reach Gemini Live WebSocket endpoint.".to_owned());
            break;
        };

        let (mut write, mut read) = ws_stream.split();
        let setup_msg = build_live_setup_payload(model, &voice_name, &system_instruction);
        if write
            .send(Message::Text(setup_msg.to_string().into()))
            .await
            .is_err()
        {
            last_error = Some("Failed to send Gemini Live setup handshake.".to_owned());
            continue;
        }

        let mut setup_done = false;
        let mut last_state = "connecting".to_owned();
        let mut should_try_fallback = false;
        let mut user_closed = false;

        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    match outbound {
                        Some(OutboundFrame::Audio(chunk)) => {
                            if setup_done {
                                let msg = build_realtime_audio_payload(&chunk);
                                if write.send(Message::Text(msg.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Some(OutboundFrame::Text(text)) => {
                            if setup_done {
                                let msg = build_client_text_payload(&text);
                                if write.send(Message::Text(msg.to_string().into())).await.is_err() {
                                    break;
                                }
                                emit_state_if_changed(
                                    &app,
                                    &mut last_state,
                                    "thinking",
                                    model,
                                    &voice_name,
                                    None,
                                );
                            }
                        }
                        Some(OutboundFrame::ToolResponse { id, name, response }) => {
                            if setup_done {
                                let msg = build_tool_response_payload(&id, &name, &response);
                                if write.send(Message::Text(msg.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Some(OutboundFrame::Close) | None => {
                            let _ = write.send(Message::Close(None)).await;
                            user_closed = true;
                            break;
                        }
                    }
                }
                incoming = read.next() => {
                    match incoming {
                        Some(Ok(Message::Text(txt))) => {
                            handle_server_text(
                                &app,
                                model,
                                &voice_name,
                                txt.as_str(),
                                &known_projects,
                                &loop_tx,
                                &mut setup_done,
                                &mut last_state,
                            );
                        }
                        Some(Ok(Message::Binary(bin))) => {
                            if let Ok(txt) = std::str::from_utf8(&bin) {
                                handle_server_text(
                                    &app,
                                    model,
                                    &voice_name,
                                    txt,
                                    &known_projects,
                                    &loop_tx,
                                    &mut setup_done,
                                    &mut last_state,
                                );
                            }
                        }
                        Some(Ok(Message::Close(frame))) => {
                            let reason = frame
                                .as_ref()
                                .map(|f| f.reason.to_string())
                                .unwrap_or_default();
                            if !setup_done && idx + 1 < models.len() {
                                should_try_fallback = true;
                            }
                            if !reason.is_empty() {
                                last_error = Some(reason);
                            }
                            break;
                        }
                        Some(Ok(Message::Ping(payload))) => {
                            let _ = write.send(Message::Pong(payload)).await;
                        }
                        Some(Ok(Message::Pong(_) | Message::Frame(_))) => {}
                        Some(Err(err)) => {
                            last_error = Some(format!("Live voice stream interrupted: {err}"));
                            if !setup_done && idx + 1 < models.len() {
                                should_try_fallback = true;
                            }
                            break;
                        }
                        None => {
                            if !setup_done && idx + 1 < models.len() {
                                should_try_fallback = true;
                            }
                            break;
                        }
                    }
                }
            }
        }

        if user_closed || !should_try_fallback {
            let mut guard = state_slot.write().await;
            if guard.as_ref().is_some_and(|(id, _)| *id == session_id) {
                *guard = None;
                emit_state(
                    &app,
                    "closed",
                    model,
                    &voice_name,
                    if user_closed { None } else { last_error },
                );
            }
            return;
        }
    }

    let mut guard = state_slot.write().await;
    if guard.as_ref().is_some_and(|(id, _)| *id == session_id) {
        *guard = None;
        emit_state(
            &app,
            "closed",
            FALLBACK_GEMINI_LIVE_MODEL,
            &voice_name,
            last_error,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_setup_with_tools_and_realtime_audio_payloads() {
        let setup = build_live_setup_payload(
            PRIMARY_GEMINI_LIVE_MODEL,
            "Fenrir",
            "You are Sparky, warm and concise.",
        );
        assert_eq!(setup["setup"]["model"], PRIMARY_GEMINI_LIVE_MODEL);
        let decls = setup["setup"]["tools"][0]["functionDeclarations"]
            .as_array()
            .map_or(0, Vec::len);
        assert_eq!(decls, 11);

        let audio = build_realtime_audio_payload("AAAA");
        assert_eq!(
            audio["realtimeInput"]["audio"]["mimeType"],
            "audio/pcm;rate=16000"
        );
        assert_eq!(audio["realtimeInput"]["audio"]["data"], "AAAA");

        let resp =
            build_tool_response_payload("call-1", "inspect_project_folder", &json!({"ok": true}));
        assert_eq!(resp["toolResponse"]["functionResponses"][0]["id"], "call-1");
        assert_eq!(
            resp["toolResponse"]["functionResponses"][0]["name"],
            "inspect_project_folder"
        );
    }

    #[test]
    fn parses_tool_calls_audio_transcripts_and_interrupted_events() {
        let tool_msg = r#"{
            "toolCall": {
                "functionCalls": [
                    {"id": "fc-1", "name": "inspect_project_folder", "args": {"project": "MyApp"}}
                ]
            }
        }"#;
        let parsed_tool = parse_server_message(tool_msg);
        assert_eq!(
            parsed_tool,
            vec![GeminiLiveIncomingEvent::ToolCall {
                id: "fc-1".to_owned(),
                name: "inspect_project_folder".to_owned(),
                args: json!({"project": "MyApp"})
            }]
        );

        let server_msg = r#"{
            "serverContent": {
                "interrupted": true,
                "inputTranscription": {"text": "Hey Sparky", "finished": true},
                "outputTranscription": {"text": "Hey there!", "finished": false},
                "modelTurn": {
                    "parts": [
                        {"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": "AQID"}}
                    ]
                },
                "turnComplete": true
            }
        }"#;
        let parsed = parse_server_message(server_msg);
        assert_eq!(parsed.len(), 5);
    }

    #[test]
    fn inspects_project_folder_on_disk_cleanly() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("README.md"), "# MyApp\nModern desktop app.")?;
        fs::create_dir_all(dir.path().join("src"))?;
        fs::write(dir.path().join("src").join("renderer.rs"), "fn main() {}")?;

        let projects = vec![SparkyLiveProjectRef {
            name: "MyApp".to_owned(),
            path: dir.path().display().to_string(),
        }];
        let (val, summary) = inspect_project_folder_on_disk("my app", Some("renderer"), &projects);
        assert_eq!(val["ok"], true);
        assert!(summary.contains("MyApp"));
        assert!(
            val["query_matches"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        );
        Ok(())
    }

    #[test]
    fn sanitizes_voice_name_to_warm_male_default() {
        assert_eq!(sanitize_live_voice_name(None), "Fenrir");
        assert_eq!(sanitize_live_voice_name(Some("unknown")), "Fenrir");
        assert_eq!(sanitize_live_voice_name(Some("Charon")), "Charon");
    }
}
