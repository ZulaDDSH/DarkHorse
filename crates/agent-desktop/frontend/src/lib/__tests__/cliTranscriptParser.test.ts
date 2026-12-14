import assert from "node:assert/strict";
import test from "node:test";

import {
  extractedToolsToToolCallItems,
  parseRichTranscript,
} from "../cliTranscriptParser.ts";

test("extracts Freebuff shell commands, reads, thinking, and TODOs into structured blocks", () => {
  const sample = [
    '$ cd "/workspace/demo-app" && cargo fmt --all -- --check; echo "FMT_EXIT=$?"',
    "FMT_EXIT=0",
    "",
    "• Thinking",
    "We're on branch feat/studio-power-controls-goal-btw-hooks.",
    "Let me audit the repo and set up a todo list.",
    "",
    "• TODOs",
    "☑ Audit repo and collect the concrete defects to fix",
    "☐ Fix each defect",
    "☐ Run fmt, clippy and tests",
    "",
    'command: cd "/workspace/demo-app" && cargo clippy --workspace',
    "processId: 11960",
    "backgroundProcessStatus: running",
    "Show 8 more lines",
    "• Read crates/agent-protocol/src/codec/mod.rs, crates/agent-core/src/truncation/mod.rs",
    "",
    "## Summary",
    "Found 2 issues in the workspace.",
  ].join("\n");

  const { blocks, tools } = parseRichTranscript(sample, "item-1");

  assert.equal(tools.length, 3);
  assert.equal(tools[0].toolName, "Shell");
  assert.equal(tools[0].status, "done");
  assert.equal(tools[1].toolName, "Shell");
  assert.equal(tools[1].status, "running");
  assert.equal(tools[2].toolName, "Read");

  const thinking = blocks.find((b) => b.type === "thinking");
  assert.ok(thinking && thinking.type === "thinking");
  assert.ok(thinking.content.includes("audit the repo"));

  const todoBlock = blocks.find((b) => b.type === "todo_list");
  assert.ok(todoBlock && todoBlock.type === "todo_list");
  assert.equal(todoBlock.items.length, 3);
  assert.equal(todoBlock.items[0].status, "done");
  assert.equal(todoBlock.items[1].status, "pending");

  const mdBlocks = blocks.filter((b) => b.type === "markdown");
  assert.ok(mdBlocks.some((b) => b.type === "markdown" && b.content.includes("## Summary")));
  assert.ok(
    !mdBlocks.some((b) => b.type === "markdown" && b.content.includes("processId: 11960")),
  );

  const toolItems = extractedToolsToToolCallItems(tools, "2026-12-13T04:00:00Z", "turn-1");
  assert.equal(toolItems.length, 3);
  assert.equal(toolItems[1].completed, false);
  assert.equal(toolItems[0].completed, true);
});

test("filters shell banners, compiler warnings, git diffs, and line-count bloat into Tools", () => {
  const sample = [
    "$ cargo fmt --all -- --check; echo fmt_exit=$?",
    "=== FMT ===",
    "",
    "fmt_exit=0",
    "",
    "=== CLIPPY ===",
    "",
    "warning: unused field repository in workspace.package",
    "",
    "--> Cargo.toml:19:1",
    "",
    "Show 25 more lines rs' | wc -l (1m timeout)",
    "",
    "crates/agent-cli/src: 11 files, 1986 lines",
    "crates/agent-core/src: 32 files, 10443 lines",
    "1 file changed, 6 insertions(+), 1 deletion(-)",
    "--- DIFF ---",
    "diff --git a/crates/agent-harness/tests/harness_tests.rs b/crates/agent-harness/tests/harness_tests.rs",
    "index b835fcc..835c0e4 100644",
    "",
    "All workspace checks are now clean.",
  ].join("\n");

  const { blocks, tools } = parseRichTranscript(sample, "item-2");
  assert.equal(tools.length, 1);
  assert.equal(tools[0].toolName, "Shell");
  assert.ok(tools[0].output.includes("fmt_exit=0"));
  assert.ok(tools[0].output.includes("Cargo.toml:19:1"));
  assert.ok(tools[0].output.includes("crates/agent-cli/src"));

  const mdText = blocks
    .filter((b) => b.type === "markdown")
    .map((b) => (b.type === "markdown" ? b.content : ""))
    .join("\n");
  assert.equal(mdText.trim(), "All workspace checks are now clean.");
});

test("parses suggested followups, file edits with diffs, and strips leaked prompt header", () => {
  const sample = [
    "freebuff-thread-context.md  — read it first so you have every item verbatim.",
    "Latest user request: you should now be able to see the previous chat ⎘",
    "",
    "• Edit crates/agent-core/src/session/mod.rs",
    "",
    "+ fn restrict_file_permissions(_path: &Path) -> Result<(), CoreError> {",
    "+     Ok(())",
    "+ }",
    "- fn old_helper() {}",
    "",
    "flags: -n -C 20",
    "maxResults: 10",
    "",
    "All 20 fixes are complete.",
    "",
    "Suggested followups:",
    "→ Retire the open bind",
    "→ Report gate errors",
    "→ Desktop smoke test",
  ].join("\n");

  const { blocks, tools } = parseRichTranscript(sample, "item-3");

  const editBlock = blocks.find((b) => b.type === "file_edit");
  assert.ok(editBlock && editBlock.type === "file_edit");
  assert.equal(editBlock.edit.filePath, "crates/agent-core/src/session/mod.rs");
  assert.equal(editBlock.edit.added, 3);
  assert.equal(editBlock.edit.removed, 1);

  const followups = blocks.find((b) => b.type === "followups");
  assert.ok(followups && followups.type === "followups");
  assert.deepEqual(followups.items, [
    "Retire the open bind",
    "Report gate errors",
    "Desktop smoke test",
  ]);

  const mdText = blocks
    .filter((b) => b.type === "markdown")
    .map((b) => (b.type === "markdown" ? b.content : ""))
    .join("\n");
  assert.equal(mdText.trim(), "All 20 fixes are complete.");
  assert.ok(tools.some((t) => t.toolName === "Edit"));
});

test("folds standalone code diff hunks, diff-stat lines, and untagged thinking out of Chat", () => {
  const sample = [
    "- if let Some(expected) = state.token.as_deref() {",
    "- let header_token = headers",
    "- .get(\"x-darkhorse-token\")",
    "- return (StatusCode::UNAUTHORIZED, \"missing\").into_response();",
    "- }",
    "",
    "$ cargo test -p agent-harness",
    "fmt=0 clippy=0 running 9 tests test async_stdio... ok Show 51 more lines",
    "../agent-harness/tests/checkpoint_rewind_tests.rs | 2 + crates/agent-harness/tests/harness_tests.rs | 14 +++ Show 167 more lines",
    "",
    "The studio test target directory includes e2e.rs and integration.rs. Could I avoid the binary build for the test? Actually cargo test --test studio builds the bin too. Wait — clippy with --all-targets passed for agent-desktop. That's enough: say it compiles. Let me also verify no remaining references. Let me do both.",
    "",
    "I removed the unauthenticated WebSocket bind.",
  ].join("\n");

  const { blocks, tools } = parseRichTranscript(sample, "item-4");
  assert.ok(blocks.some((b) => b.type === "file_edit"));
  assert.ok(blocks.some((b) => b.type === "thinking"));
  assert.ok(tools.some((t) => t.toolName === "Edit"));
  assert.ok(tools.some((t) => t.toolName === "Shell"));

  const mdText = blocks
    .filter((b) => b.type === "markdown")
    .map((b) => (b.type === "markdown" ? b.content : ""))
    .join("\n");
  assert.equal(mdText.trim(), "I removed the unauthenticated WebSocket bind.");
});

test("keeps final summary mentioning code symbols visible instead of folding as Thinking", () => {
  const sample = [
    "$ cargo test -p agent-desktop --test studio",
    "DONE after ~70s --- tail --- Compiling agent-desktop v0.1.0 Show 17 more lines",
    "",
    "All three follow-ups are done and verified. 1. Token test — strengthened ws_server_guard with StatusCode::UNAUTHORIZED and Result<()>. 2. Bind guard — verified WsServer::bind returns a non-empty token. 3. Studio e2e — all 7 tests passed.",
  ].join("\n");

  const { blocks } = parseRichTranscript(sample, "item-5");
  const mdText = blocks
    .filter((b) => b.type === "markdown")
    .map((b) => (b.type === "markdown" ? b.content : ""))
    .join("\n");
  assert.ok(mdText.includes("All three follow-ups are done and verified."));
  assert.ok(!mdText.includes("DONE after ~70s"));
});

test("folds wrapped shell command fragments like -sh target/debug/build 2>/dev/null into Tools", () => {
  const sample = [
    "• Run du -sh target/debug/build",
    "-sh target/debug/build 2>/dev/null (2m timeout)",
    "",
    "All checks passed.",
  ].join("\n");

  const { blocks } = parseRichTranscript(sample, "item-wrapped-shell");
  const mdText = blocks
    .filter((b) => b.type === "markdown")
    .map((b) => (b.type === "markdown" ? b.content : ""))
    .join("\n");
  assert.ok(!mdText.includes("2>/dev/null"));
  assert.ok(mdText.includes("All checks passed."));
});

test("keeps prose instructions mentioning 2>/dev/null visible as markdown", () => {
  const sample = [
    "Use the following options:",
    "- Use 2>/dev/null to suppress errors.",
  ].join("\n");

  const { blocks, tools } = parseRichTranscript(sample, "item-prose-redirect");
  const mdText = blocks
    .filter((b) => b.type === "markdown")
    .map((b) => (b.type === "markdown" ? b.content : ""))
    .join("\n");
  assert.equal(tools.length, 0);
  assert.ok(mdText.includes("Use the following options:"));
  assert.ok(mdText.includes("- Use 2>/dev/null to suppress errors."));
});
