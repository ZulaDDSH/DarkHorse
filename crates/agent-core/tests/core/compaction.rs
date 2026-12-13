use agent_core::{ChatMessage, ContextCompactor, truncate_head_tail};

#[test]
fn head_tail_truncation_and_context_compaction() {
    let small = "line 1\nline 2";
    let unchanged = truncate_head_tail(small, 1024, 10);
    assert!(!unchanged.truncated);
    assert_eq!(unchanged.content, small);
    assert_eq!(unchanged.total_lines, 2);
    assert_eq!(unchanged.total_bytes, small.len());

    let many_lines: String = (0..100)
        .map(|i| format!("line-{i:03}-payload"))
        .collect::<Vec<_>>()
        .join("\n");
    let truncated = truncate_head_tail(&many_lines, 240, 8);
    assert!(truncated.truncated);
    assert_eq!(truncated.total_lines, 100);
    assert_eq!(truncated.total_bytes, many_lines.len());
    assert!(truncated.content.len() <= 240);
    assert!(truncated.content.contains("omitted"));
    assert!(truncated.content.contains("line-000-payload"));
    assert!(truncated.content.contains("line-099-payload"));

    let compactor = ContextCompactor::new(60, 2);
    let mut messages = vec![ChatMessage::system("Always be concise.")];
    for i in 0..10 {
        messages.push(ChatMessage::user(format!("Turn {i}: {}", "x".repeat(80))));
    }
    let result = compactor.compact(Some("Root system prompt"), &messages);
    assert!(result.compacted);
    assert!(result.after_tokens < result.before_tokens);
    assert!(result.summary.is_some());
    assert_eq!(result.messages[0].content, "Always be concise.");
    assert_eq!(result.messages.len(), 4);
    assert!(result.messages[2].content.starts_with("Turn 8:"));
    assert!(result.messages[3].content.starts_with("Turn 9:"));
}
