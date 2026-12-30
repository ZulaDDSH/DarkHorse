#![forbid(unsafe_code)]
#![allow(clippy::expect_used)]

use std::path::Path;

use agent_core::provider::cli::{CliStreamFormat, build_claude_cli_args, parse_opencode_line};
use agent_core::{ChatMessage, CliProvider, CompletionRequest, LlmProvider, StreamEvent};
use agent_protocol::{AccessMode, ProviderKind};
use futures_util::StreamExt;
use tempfile::tempdir;

#[test]
fn claude_args_respect_read_only_and_effort() {
    let request = CompletionRequest {
        model: "claude-sonnet-4-6".to_owned(),
        system: None,
        messages: Vec::new(),
        tools: vec![agent_core::ToolSpec {
            name: "write_file".to_owned(),
            description: "write".to_owned(),
            input_schema: serde_json::json!({"type": "object"}),
        }],
        max_tokens: None,
        temperature: None,
        reasoning_effort: Some("ultracode".to_owned()),
        session_id: None,
        access_mode: Some(AccessMode::ReadOnly),
    };
    let args = build_claude_cli_args("claude-sonnet-4-6", &request, None);
    assert!(args.iter().any(|arg| arg == "--tools"));
    assert!(args.iter().any(|arg| arg == "mcp__*"));
    assert!(!args.iter().any(|arg| arg == "bypassPermissions"));
    assert!(args.iter().any(|arg| arg == "max"));
}

#[test]
fn opencode_json_lines_emit_text_usage_and_session() {
    let mut session = None;
    let events = parse_opencode_line(
        r#"{"sessionID":"ses_test","type":"text","part":{"text":"hi"}}"#,
        &mut session,
    );
    assert_eq!(session.as_deref(), Some("ses_test"));
    assert!(matches!(
        events.as_slice(),
        [StreamEvent::TextDelta(text)] if text == "hi"
    ));

    let usage_events = parse_opencode_line(
        r#"{"sessionID":"ses_test","type":"step_finish","part":{"cost":0.002,"tokens":{"input":10,"output":5,"cache":{"read":3,"write":2},"total":18}}}"#,
        &mut session,
    );
    assert!(matches!(
        usage_events.as_slice(),
        [StreamEvent::Usage(usage)]
            if usage.input_tokens == 13
                && usage.output_tokens == 5
                && usage.total_tokens == 18
                && usage.cache_read_input_tokens == 3
                && usage.cache_creation_input_tokens == 2
                && usage.cost_micro_usd == Some(2_000)
    ));
}

#[cfg(windows)]
fn write_fake_cli(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("fake-claude.cmd");
    std::fs::write(
        &path,
        concat!(
            "@echo off\r\n",
            "set /p prompt=\r\n",
            "echo {\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hello from fake\"}}}\r\n",
            "echo {\"type\":\"result\",\"result\":\"hello from fake\",\"usage\":{\"input_tokens\":4,\"output_tokens\":2},\"total_cost_usd\":0.001}\r\n",
        ),
    )
    .expect("write fake cli");
    path
}

#[cfg(unix)]
fn write_fake_cli(dir: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    let path = dir.join("fake-claude");
    std::fs::write(
        &path,
        concat!(
            "#!/bin/sh\n",
            "cat >/dev/null\n",
            "printf '%s\\n' '{\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hello from fake\"}}}'\n",
            "printf '%s\\n' '{\"type\":\"result\",\"result\":\"hello from fake\",\"usage\":{\"input_tokens\":4,\"output_tokens\":2},\"total_cost_usd\":0.001}'\n",
        ),
    )
    .expect("write fake cli");
    let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod fake cli");
    path
}

#[tokio::test]
async fn cli_provider_streams_text_usage_and_finish_from_fake_binary() {
    let dir = tempdir().expect("tempdir");
    let binary = write_fake_cli(dir.path());
    let provider = CliProvider::new(
        ProviderKind::Anthropic,
        binary.display().to_string(),
        dir.path().to_path_buf(),
    )
    .expect("create cli provider");
    let request = CompletionRequest {
        model: "claude-sonnet-4-6".to_owned(),
        system: Some("be concise".to_owned()),
        messages: vec![ChatMessage::user("say hi")],
        tools: Vec::new(),
        max_tokens: None,
        temperature: None,
        reasoning_effort: None,
        session_id: Some("thread-1".to_owned()),
        access_mode: Some(AccessMode::ReadOnly),
    };
    let mut stream = provider
        .stream_completion(request)
        .await
        .expect("stream from fake cli");
    let mut text = String::new();
    let mut usage = None;
    let mut finished_stop = None;
    while let Some(item) = stream.next().await {
        match item.expect("stream event") {
            StreamEvent::TextDelta(delta) => text.push_str(&delta),
            StreamEvent::Usage(value) => usage = Some(value),
            StreamEvent::Finished { stop_reason } => finished_stop = stop_reason,
            _ => {}
        }
    }
    assert_eq!(text, "hello from fake");
    let usage = usage.expect("usage event");
    assert_eq!(usage.input_tokens, 4);
    assert_eq!(usage.output_tokens, 2);
    assert_eq!(usage.total_tokens, 6);
    assert_eq!(usage.cost_micro_usd, Some(1_000));
    assert_eq!(finished_stop.as_deref(), Some("end_turn"));
}

#[test]
fn cli_stream_format_is_reusable_by_desktop() {
    assert_ne!(CliStreamFormat::PlainText, CliStreamFormat::OpenCodeJson);
}
