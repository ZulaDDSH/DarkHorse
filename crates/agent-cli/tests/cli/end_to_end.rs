use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use agent_cli::commands::execute_mcp;
use agent_cli::{CliPaths, McpAddArgs, McpCommands};
use agent_control::{ControlConfig, MasterController};
use agent_core::{
    ContextCompactor, CoreError, HierarchyStore, JsonlSessionStore, MessageRole, MockProvider,
    ProviderBudgetStore, SessionRecord, StreamEvent, TokenUsage, ToolCallRequest, ToolRegistry,
};
use agent_harness::{ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, HarnessEvent, SessionStatus,
    ThreadCreateParams, ToolOutputEnvelope, TurnId,
};
use agent_swarm::{SwarmCoordinator, register_deferred_swarm_tools};
use agent_tools::{McpManager, register_builtin_tools};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::task::JoinHandle;

const PING: &str = "mcp__demo__ping";
const RUN_LIMIT: Duration = Duration::from_secs(60);

type Script = Vec<Result<StreamEvent, CoreError>>;
type Log = Arc<Mutex<Vec<String>>>;

fn usage() -> Result<StreamEvent, CoreError> {
    Ok(StreamEvent::Usage(TokenUsage {
        input_tokens: 8,
        output_tokens: 4,
        total_tokens: 12,
        ..TokenUsage::default()
    }))
}

fn text(reply: &str) -> Script {
    vec![Ok(StreamEvent::TextDelta(reply.to_owned())), usage()]
}

fn calls(requested: &[(&str, &str, Value)]) -> Script {
    let mut script: Script = requested
        .iter()
        .map(|(id, name, arguments)| {
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
                arguments: arguments.clone(),
            }))
        })
        .collect();
    script.push(usage());
    script
}

/// Reads one HTTP request and returns its JSON body.
async fn read_body(stream: &mut TcpStream) -> Value {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let read = stream.read(&mut buf).await.unwrap();
        assert!(read > 0, "mock MCP request ended early");
        raw.extend_from_slice(&buf[..read]);
        let Some(end) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let body = end + 4;
        let length: usize = String::from_utf8_lossy(&raw[..body])
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, value)| value.trim().parse().unwrap());
        if raw.len() >= body + length {
            return serde_json::from_slice(&raw[body..body + length]).unwrap();
        }
    }
}

async fn answer(mut stream: TcpStream, pings: Log) {
    let request = read_body(&mut stream).await;
    let response = if let Some(id) = request.get("id") {
        let result = match request["method"].as_str().unwrap() {
            "initialize" => json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "mock-mcp", "version": "1.0.0" }
            }),
            "tools/list" => json!({ "tools": [{
                "name": "ping",
                "description": "Returns pong with the message",
                "inputSchema": {
                    "type": "object",
                    "properties": { "msg": { "type": "string" } }
                }
            }] }),
            "tools/call" => {
                let msg = request["params"]["arguments"]["msg"].as_str().unwrap();
                pings.lock().unwrap().push(msg.to_owned());
                json!({
                    "content": [{ "type": "text", "text": format!("pong:{msg}") }],
                    "isError": false
                })
            }
            other => panic!("unexpected MCP method: {other}"),
        };
        let body = json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string();
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    } else {
        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    };
    stream.write_all(response.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
}

/// Saves the server with `darkhorse mcp add`, then loads it into a registry the
/// way the CLI runtime does.
async fn registry_with_cli_mcp_server(config_dir: &Path, pings: &Log) -> ToolRegistry {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let pings = Arc::clone(pings);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(answer(stream, Arc::clone(&pings)));
        }
    });

    let paths = CliPaths::resolve(Some(config_dir.to_path_buf())).unwrap();
    let add = McpCommands::Add(McpAddArgs {
        name: "demo".to_owned(),
        stdio: None,
        args: Vec::new(),
        http: Some(url),
        oauth_provider: None,
        headers: Vec::new(),
        disabled: false,
    });
    execute_mcp(&add, &paths, &mut Vec::new()).await.unwrap();

    let mut manager = McpManager::new().with_credential_store(paths.credential_store());
    for server in paths.load_mcp_servers().unwrap() {
        manager.add_server(server);
    }
    let mut registry = ToolRegistry::new();
    register_builtin_tools(&mut registry);
    let registered = manager.register_all_enabled(&mut registry).await.unwrap();
    assert_eq!(registered, vec![PING.to_owned()]);
    registry
}

fn approval_label(request: &ApprovalRequest) -> String {
    let details = &request.details;
    if request.kind == ApprovalKind::McpTool {
        format!(
            "{} {}",
            details["tool"].as_str().unwrap(),
            details["arguments"]["msg"].as_str().unwrap()
        )
    } else {
        let path = Path::new(details["path"].as_str().unwrap());
        path.file_name().unwrap().to_string_lossy().into_owned()
    }
}

/// Approves every request except those whose label ends in `denied`.
fn spawn_approver(
    mut events: broadcast::Receiver<HarnessEvent>,
    approvals: Arc<ApprovalBroker>,
    seen: Log,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(HarnessEvent::ApprovalRequested { request, .. }) => {
                    let label = approval_label(&request);
                    let decision = if label.ends_with("denied") {
                        ApprovalDecision::Deny { reason: None }
                    } else {
                        ApprovalDecision::ApproveOnce
                    };
                    seen.lock().unwrap().push(label);
                    assert!(approvals.resolve(&request.id, decision));
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            }
        }
    })
}

fn policy_for(workspace: &Path) -> Arc<PolicyEngine> {
    let policy = SandboxPolicy::workspace_default(workspace.to_path_buf());
    Arc::new(PolicyEngine::new(policy).unwrap())
}

/// Tool results of a replayed thread, keyed by tool call id.
fn tool_results(records: &[SessionRecord]) -> HashMap<String, ToolOutputEnvelope> {
    records
        .iter()
        .filter_map(|record| match record {
            SessionRecord::Message(msg) if msg.role == MessageRole::Tool => Some((
                msg.tool_call_id.clone().unwrap(),
                serde_json::from_str(&msg.content).unwrap(),
            )),
            _ => None,
        })
        .collect()
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn harness_turn_reaches_tools_mcp_and_a_swarm_subagent() {
    let temp = TempDir::new().unwrap();
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    let pings = Log::default();
    let mut registry = registry_with_cli_mcp_server(&temp.path().join("config"), &pings).await;

    let provider = MockProvider::new(vec![
        calls(&[
            (
                "lead_write",
                "write_file",
                json!({ "path": "lead.txt", "content": "from lead" }),
            ),
            ("lead_ping", PING, json!({ "msg": "denied" })),
            (
                "lead_spawn",
                "spawn_subagent",
                json!({ "objective": "write the child note", "role": "implementer" }),
            ),
        ]),
        calls(&[(
            "child_write",
            "write_file",
            json!({ "path": "child.txt", "content": "from child" }),
        )]),
        calls(&[("child_ping", PING, json!({ "msg": "child" }))]),
        text("child done"),
        text("all done"),
    ]);

    let child_tools = Arc::new(registry.clone());
    let slot = Arc::new(OnceLock::new());
    register_deferred_swarm_tools(&mut registry, Arc::clone(&slot));
    let policy = policy_for(&workspace);
    let approvals = Arc::new(ApprovalBroker::default());
    let sessions_dir = temp.path().join("sessions");
    let budgets = ProviderBudgetStore::open(temp.path().join("budgets.json")).unwrap();
    let runtime = HarnessRuntime::new(
        Arc::new(provider.clone()),
        Arc::new(registry),
        Arc::clone(&policy),
        Arc::clone(&approvals),
        JsonlSessionStore::new(sessions_dir.clone()),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace.clone(), "mock-model"),
    )
    .with_budget_store(Arc::new(budgets))
    .with_global_dir(temp.path().join("global"));
    let coordinator = SwarmCoordinator::new(
        Arc::new(provider.clone()),
        child_tools,
        policy,
        Arc::clone(&approvals),
        runtime.event_sender().clone(),
        "mock-model".to_owned(),
    );
    slot.set(coordinator).unwrap();

    let thread = runtime
        .create_thread(ThreadCreateParams::default())
        .unwrap();
    runtime.set_thread_team_mode(&thread.thread_id, true);
    let seen = Log::default();
    let approver = spawn_approver(runtime.subscribe(), approvals, Arc::clone(&seen));
    let turn_id = TurnId::new_v4();
    let turn = runtime.run_turn(&thread.thread_id, &turn_id, "go".to_owned(), None);
    let reply = tokio::time::timeout(RUN_LIMIT, turn)
        .await
        .unwrap()
        .unwrap();
    approver.abort();

    assert_eq!(reply, "all done");
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "lead.txt".to_owned(),
            format!("{PING} denied"),
            "child.txt".to_owned(),
            format!("{PING} child"),
        ]
    );
    assert_eq!(*pings.lock().unwrap(), ["child"]);
    assert_eq!(
        fs::read_to_string(workspace.join("lead.txt")).unwrap(),
        "from lead"
    );
    assert_eq!(
        fs::read_to_string(workspace.join("child.txt")).unwrap(),
        "from child"
    );

    let requests = provider.recorded_requests().await;
    assert_eq!(requests.len(), 5);
    assert!(
        requests[3]
            .messages
            .iter()
            .any(|msg| msg.role == MessageRole::Tool && msg.content.contains("pong:child"))
    );

    let records = JsonlSessionStore::new(sessions_dir)
        .load(&thread.thread_id)
        .unwrap();
    let results = tool_results(&records);
    assert_eq!(results.len(), 3);
    assert_eq!(results["lead_write"].exit_code, Some(0));
    assert_eq!(results["lead_ping"].exit_code, Some(1));
    assert!(results["lead_ping"].stderr.contains("was not run"));
    assert_eq!(results["lead_spawn"].exit_code, Some(0));
    assert!(results["lead_spawn"].stdout.contains("child done"));
}

#[tokio::test]
async fn master_controller_worker_uses_tools_and_mcp() {
    let temp = TempDir::new().unwrap();
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    let pings = Log::default();
    let registry = registry_with_cli_mcp_server(&temp.path().join("config"), &pings).await;

    let provider = MockProvider::new(vec![
        text("scouted"),
        calls(&[
            (
                "coder_write",
                "write_file",
                json!({ "path": "coder.txt", "content": "from coder" }),
            ),
            ("coder_ping", PING, json!({ "msg": "coder" })),
        ]),
        text("coder done"),
        text("verified"),
    ]);

    let approvals = Arc::new(ApprovalBroker::default());
    let (event_tx, events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        Arc::new(provider.clone()),
        Arc::new(registry),
        policy_for(&workspace),
        Arc::clone(&approvals),
        event_tx.clone(),
        "mock-model".to_owned(),
    );
    let store_dir = temp.path().join("projects");
    let controller = MasterController::new(
        HierarchyStore::new(store_dir.clone()),
        coordinator,
        event_tx,
        workspace.clone(),
        ControlConfig::new("mock-model", &workspace).without_gate(),
    );
    let project = controller.ensure_project("demo", &workspace).unwrap();
    let session = controller.create_session(&project.id, "e2e").unwrap();

    let seen = Log::default();
    let approver = spawn_approver(events, approvals, Arc::clone(&seen));
    let run = controller.run(session.clone(), Some("write a note"), None);
    let outcome = tokio::time::timeout(RUN_LIMIT, run).await.unwrap().unwrap();
    approver.abort();

    assert!(outcome.succeeded(), "status was {:?}", outcome.status);
    assert_eq!(
        *seen.lock().unwrap(),
        ["coder.txt".to_owned(), format!("{PING} coder")]
    );
    assert_eq!(*pings.lock().unwrap(), ["coder"]);
    assert_eq!(
        fs::read_to_string(workspace.join("coder.txt")).unwrap(),
        "from coder"
    );
    assert_eq!(provider.recorded_requests().await.len(), 4);

    let reloaded = controller.find_session(&session.id).unwrap();
    assert_eq!(reloaded.status, SessionStatus::Completed);
    let replay = HierarchyStore::new(store_dir);
    let persisted = controller
        .list_threads(&reloaded)
        .unwrap()
        .iter()
        .flat_map(|thread| replay.replay_messages(thread).unwrap())
        .any(|msg| msg.role == MessageRole::Assistant && msg.content == "coder done");
    assert!(persisted, "coder reply was not persisted");
}
