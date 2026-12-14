import type { ThreadItem } from "./types";

type ToolCallItem = Extract<ThreadItem, { kind: "tool_call" }>;

export interface TodoEntry {
  text: string;
  status: "done" | "in_progress" | "pending";
}

export interface ExtractedCliTool {
  id: string;
  toolName: string;
  summary: string;
  commandOrArgs: string;
  output: string;
  status: "done" | "running" | "failed";
}

export interface FileEditBlock {
  id: string;
  toolName: string;
  filePath: string;
  added: number;
  removed: number;
  diff: string;
}

export type RichTranscriptBlock =
  | { type: "markdown"; content: string }
  | { type: "thinking"; content: string }
  | { type: "todo_list"; title: string; items: TodoEntry[] }
  | { type: "tool_group"; tools: ExtractedCliTool[] }
  | { type: "file_edit"; edit: FileEditBlock }
  | { type: "followups"; title: string; items: string[] };

const TOOL_BULLET_RE =
  /^[•●○]\s+(Read|Glob|List|List Directories|Edit|Write|Search|Code Search|Find|Find Files|Run|Terminal|Shell|Fetch|Delete|Grep|Str Replace|Replace|Patch|Create|Remove|Move|Inspect|Diff|Git)\b(.*)$/i;

const FILE_EDIT_TOOL_RE = /^(?:Edit|Write|Str Replace|Replace|Patch|Create)$/i;
const THINKING_HEADER_RE = /^[•●○]\s+Thinking\s*$/i;
const TODO_HEADER_RE = /^[•●○]\s+TODOs?\s*$/i;
const FOLLOWUPS_HEADER_RE = /^(?:#{1,4}\s+)?Suggested\s+follow-?ups:?\s*$/i;
const FOLLOWUP_ITEM_RE = /^(?:→|->|[-*])\s+(.+)$/;

const TODO_LINE_RE = /^(?:[-*]\s+)?(\[[ xX~/-]\]|[☐☑✓✔✅▣■◐◑▶▸▷•])\s+(.+)$/;
const COMMAND_PREFIX_RE = /^(?:\$\s+|command:\s*)(.+)$/i;

const TOOL_META_LINE_RE =
  /^(?:path|paths|pattern|cwd|dir|directory|file|files|query|flags|maxResults|offset|limit|glob|include|exclude|caseSensitive|timeout|processId|backgroundProcessStatus|exitCode|exit_code|stdout|stderr):\s*/i;

const EXIT_CODE_RE = /^[A-Za-z0-9_]*exit(?:_code)?=\d+\s*$/i;
const SHOW_MORE_RE = /\bShow\s+\d+\s+more\s+lines?\b/i;
const SHELL_BANNER_RE = /^(?:={3,}|-{3,})\s*[A-Za-z0-9 _/-]+\s*(?:={3,}|-{3,})$/;
const COMPILER_OR_DIFF_RE =
  /^(?:warning:|error(?:\[[A-Z0-9]+\])?:|note:|help:|-->\s+\S+:\d+:\d+|diff --git\s+|Diff in\s+|DONE after\s+|Compiling\s+\S+\s+v\d|index\s+[0-9a-f]+\.\.[0-9a-f]+|@@\s+-\d+|\d+\s+files?\s+changed,\s+|running\s+\d+\s+tests?\b|test\s+\S+\s+\.\.\.\s+(?:ok|FAILED|ignored)\b|(?:fmt|clippy|test)=\d+\b)/i;
const DIFF_STAT_LINE_RE = /\|\s+\d+\s+[+-]+/;
const WC_OR_GREP_LINE_RE =
  /^(?:\s*\d+\s+(?:src\/|crates\/|total\b)|\S+:\d+:\s*.*|\S+\s+\(\d+\s+results?\))$/;

const WRAPPED_SHELL_FRAGMENT_RE =
  /(?:2>\/dev\/null|2>&1|\(\d+[smh]\s+timeout\)|\s\|\s*(?:head|tail|grep|rg|wc|sed|awk)\b)/i;

const WRAPPED_SHELL_CONTINUATION_START_RE =
  /^(?:--?[A-Za-z0-9]|(?:\||&&|;)\s*|[./~]|\S+\/\S+)/;

function isWrappedShellFragment(line: string): boolean {
  const t = line.trim();
  if (!t || t.length > 220) return false;
  if (FINAL_ANSWER_START_RE.test(t)) return false;
  if (/^[-*]\s+/.test(t)) return false;
  if (
    WRAPPED_SHELL_FRAGMENT_RE.test(t) &&
    (WRAPPED_SHELL_CONTINUATION_START_RE.test(t) || /\(\d+[smh]\s+timeout\)/i.test(t))
  ) {
    return true;
  }
  return false;
}

const CODE_DIFF_LINE_RE =
  /^[+-]\s+(?:let\s+|fn\s+|pub\s+|if\s+|else\b|match\s+|return\s+|use\s+|struct\s+|enum\s+|impl\s+|const\s+|for\s+|while\s+|async\s+|await\b|\.[a-z_]+\(|[{}()[\];]|#[a-z[])/;

function isStandaloneCodeDiffLine(rawLine: string): boolean {
  const t = rawLine.trim();
  if (t === "+" || t === "-") return true;
  if (CODE_DIFF_LINE_RE.test(t)) return true;
  if ((t.startsWith("+ ") || t.startsWith("- ")) && (t.includes("::") || t.includes("=>") || t.includes(");") || t.includes(" + "))) {
    return true;
  }
  const inlinePlusMatches = t.match(/\s\+\s+(?:fn |let |if |return |pub |\}|\.)/g);
  if (inlinePlusMatches && inlinePlusMatches.length >= 2) {
    return true;
  }
  return false;
}

const FINAL_ANSWER_START_RE =
  /^(?:All\s+\w+.*(?:done|complete|verified|fixed|passed)|Done\b|Completed\b|Summary\b|Result\b|Changes\b|Checks\b|What\s+I\s+(?:changed|fixed|found|could\s+not)|I\s+(?:removed|fixed|added|updated|implemented|created|built|verified|pushed)|PR\s+open:|Here\s+(?:is|are)\b)/i;

function looksLikeRawCodeDump(text: string): boolean {
  const trimmed = text.trim();
  if (trimmed.length < 140) return false;
  if (FINAL_ANSWER_START_RE.test(trimmed)) return false;
  const bracesAndSemicolons = (trimmed.match(/[{}();]/g)?.length ?? 0);
  if (bracesAndSemicolons < 10) return false;
  const codeKeywords =
    trimmed.match(
      /(?:\bfn\s+[a-z_]+\s*\(|\blet\s+(?:mut\s+)?[a-z_]+\s*=|\bpub(?:\(crate\))?\s+(?:fn|struct|enum|mod)\b|\bimpl\b|=>\s*\{|;\s*\})/g,
    )?.length ?? 0;
  return codeKeywords >= 3;
}

function looksLikeInternalThinkingParagraph(text: string): boolean {
  const trimmed = text.trim();
  if (trimmed.length < 80) return false;
  if (
    FINAL_ANSWER_START_RE.test(trimmed) ||
    FOLLOWUPS_HEADER_RE.test(trimmed) ||
    /^(?:\d+\.|[-*])\s+/.test(trimmed)
  ) {
    return false;
  }
  if (looksLikeRawCodeDump(trimmed)) return true;
  const markers = [
    /\bLet me (?:check|search|read|verify|inspect|batch|run|do both|find|look|apply|write|update|add|fix)\b/i,
    /\bWait\s*[—-]/i,
    /\bActually\b/i,
    /\bCould I avoid\b/i,
    /\bNot necessary:/i,
    /\bRisk of timeout\b/i,
    /\bThat's enough:/i,
    /\bGood[:.]\s+(?:Where|Also|Now|[a-z_]+ is\b)/i,
    /\bNeed to know\b/i,
    /\bNow read\b/i,
    /\bNow the\b/i,
    /\bNow let me\b/i,
    /\bSimpler:/i,
    /\bPriorities for edits:/i,
    /\bClippy denies\b/i,
    /\bCheck\s+[A-Z]\w+/i,
  ];
  let hits = 0;
  for (const re of markers) {
    if (re.test(trimmed)) hits += 1;
  }
  return hits >= 1 && (trimmed.length >= 160 || hits >= 2);
}

function stripLeakedPromptHeader(text: string): string {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const headWindow = Math.min(lines.length, 10);
  const headText = lines.slice(0, headWindow).join(" ");
  if (
    headText.includes("freebuff-thread-context.md") ||
    headText.includes("Latest user request:")
  ) {
    const copyIdx = lines.slice(0, headWindow).findIndex((l) => l.includes("⎘"));
    if (copyIdx !== -1) {
      return lines.slice(copyIdx + 1).join("\n").trimStart();
    }
  }
  return text;
}

function parseTodoMarker(marker: string): "done" | "in_progress" | "pending" {
  const m = marker.trim();
  if (
    m === "[x]" ||
    m === "[X]" ||
    m === "☑" ||
    m === "✓" ||
    m === "✔" ||
    m === "✅" ||
    m === "▣" ||
    m === "■"
  ) {
    return "done";
  }
  if (m === "[~]" || m === "[/]" || m === "[-]" || m === "◐" || m === "◑" || m === "▶" || m === "▸") {
    return "in_progress";
  }
  return "pending";
}

function isStrictTodoLine(line: string): TodoEntry | null {
  const trimmed = line.trim();
  if (!trimmed) return null;
  const checkbox = trimmed.match(/^(?:[-*]\s+)?(\[[ xX~/-]\]|[☐☑✓✔✅▣◐◑])\s+(.+)$/);
  if (!checkbox) return null;
  return {
    status: parseTodoMarker(checkbox[1]),
    text: checkbox[2].trim(),
  };
}

function isTodoSectionItem(line: string): TodoEntry | null {
  const trimmed = line.trim();
  if (!trimmed) return null;
  const m = trimmed.match(TODO_LINE_RE);
  if (!m) return null;
  return {
    status: parseTodoMarker(m[1]),
    text: m[2].trim(),
  };
}

function isDiffPatchLine(rawLine: string): boolean {
  const t = rawLine.trim();
  if (t === "+" || t === "-") return true;
  if (rawLine.startsWith("+ ") || rawLine.startsWith("- ") || rawLine.startsWith("@@ ")) {
    return true;
  }
  if (t.startsWith("+ ") && !t.startsWith("+ -")) return true;
  if (t.startsWith("@@ ")) return true;
  return false;
}

function isToolOutputContinuation(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed) return false;
  if (
    TOOL_META_LINE_RE.test(trimmed) ||
    EXIT_CODE_RE.test(trimmed) ||
    SHOW_MORE_RE.test(trimmed) ||
    SHELL_BANNER_RE.test(trimmed) ||
    COMPILER_OR_DIFF_RE.test(trimmed) ||
    DIFF_STAT_LINE_RE.test(trimmed) ||
    WC_OR_GREP_LINE_RE.test(trimmed) ||
    trimmed.startsWith("./") ||
    trimmed.startsWith("../") ||
    trimmed.startsWith("/e/") ||
    trimmed.startsWith("E:\\") ||
    trimmed.startsWith("C:\\") ||
    trimmed.startsWith("crates/") ||
    trimmed.startsWith("src/") ||
    trimmed.startsWith("timeout)") ||
    trimmed.startsWith("head ") ||
    trimmed.startsWith("null ") ||
    trimmed.startsWith("git ") ||
    trimmed.startsWith("echo ") ||
    trimmed.startsWith("remote -v") ||
    trimmed.includes(" | head ") ||
    trimmed.includes("; echo ") ||
    /^\d+\s*>&\s*\d+/.test(trimmed) ||
    /^>\s*\//.test(trimmed)
  ) {
    return true;
  }
  return false;
}

function looksLikeShellContinuation(prevCmd: string, nextLine: string): boolean {
  const trimmed = nextLine.trim();
  if (!trimmed) return false;
  if (
    THINKING_HEADER_RE.test(trimmed) ||
    TODO_HEADER_RE.test(trimmed) ||
    FOLLOWUPS_HEADER_RE.test(trimmed) ||
    TOOL_BULLET_RE.test(trimmed) ||
    COMMAND_PREFIX_RE.test(trimmed) ||
    isStrictTodoLine(trimmed) !== null
  ) {
    return false;
  }
  if (
    prevCmd.endsWith("\\") ||
    prevCmd.endsWith("&&") ||
    prevCmd.endsWith("||") ||
    prevCmd.endsWith("|") ||
    prevCmd.endsWith("(") ||
    prevCmd.endsWith("-") ||
    prevCmd.endsWith("/")
  ) {
    return true;
  }
  return (
    trimmed.startsWith("timeout)") ||
    trimmed.startsWith("warnings ") ||
    trimmed.startsWith("echo ") ||
    trimmed.startsWith("head ") ||
    trimmed.startsWith("null ") ||
    trimmed.startsWith("2>&1") ||
    trimmed.startsWith("OpenCommonwealth ")
  );
}

function inferToolStatus(output: string): "done" | "running" | "failed" {
  const lower = output.toLowerCase();
  if (lower.includes("backgroundprocessstatus: running")) {
    return "running";
  }
  const exitMatch = output.match(/exit(?:_code)?=(\d+)/i);
  if (exitMatch && exitMatch[1] !== "0") {
    return "failed";
  }
  return "done";
}

function cleanToolSummary(toolName: string, args: string): string {
  const compact = args.replace(/\s+/g, " ").trim();
  if (!compact) return toolName;
  return compact.length > 96 ? `${compact.slice(0, 93)}…` : compact;
}

export function parseRichTranscript(
  rawText: string,
  sourceId = "msg",
): { blocks: RichTranscriptBlock[]; tools: ExtractedCliTool[] } {
  const text = stripLeakedPromptHeader(rawText);
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const blocks: RichTranscriptBlock[] = [];
  const allTools: ExtractedCliTool[] = [];
  let mdBuffer: string[] = [];
  let pendingTools: ExtractedCliTool[] = [];
  let inCodeFence = false;

  const flushMarkdown = () => {
    while (mdBuffer.length > 0 && mdBuffer[0].trim() === "") mdBuffer.shift();
    while (mdBuffer.length > 0 && mdBuffer[mdBuffer.length - 1].trim() === "") mdBuffer.pop();
    if (mdBuffer.length === 0) return;
    const rawContent = mdBuffer.join("\n");
    mdBuffer = [];
    const paragraphs = rawContent.split(/\n{2,}/);
    let mdGroup: string[] = [];
    let fenceOpen = false;
    const flushGroup = () => {
      if (mdGroup.length > 0) {
        blocks.push({ type: "markdown", content: mdGroup.join("\n\n") });
        mdGroup = [];
      }
    };
    for (const para of paragraphs) {
      const fenceTicks = (para.match(/```/g) ?? []).length;
      const startsInFence = fenceOpen;
      if (fenceTicks % 2 === 1) fenceOpen = !fenceOpen;
      if (!startsInFence && looksLikeInternalThinkingParagraph(para)) {
        flushGroup();
        blocks.push({ type: "thinking", content: para.trim() });
      } else {
        mdGroup.push(para);
      }
    }
    flushGroup();
  };

  const flushTools = () => {
    if (pendingTools.length > 0) {
      blocks.push({ type: "tool_group", tools: pendingTools });
      pendingTools = [];
    }
  };

  const pushTool = (tool: Omit<ExtractedCliTool, "id">, addToPendingGroup = true): ExtractedCliTool => {
    if (addToPendingGroup) {
      const prev = pendingTools[pendingTools.length - 1];
      if (
        prev &&
        prev.toolName === tool.toolName &&
        (prev.commandOrArgs === tool.commandOrArgs ||
          (tool.toolName === "Shell" &&
            prev.commandOrArgs.slice(0, 48) === tool.commandOrArgs.slice(0, 48)))
      ) {
        if (tool.commandOrArgs.length > prev.commandOrArgs.length) {
          prev.commandOrArgs = tool.commandOrArgs;
          prev.summary = cleanToolSummary(tool.toolName, tool.commandOrArgs);
        }
        if (tool.output) {
          prev.output = prev.output ? `${prev.output}\n${tool.output}` : tool.output;
          prev.status = inferToolStatus(prev.output);
        }
        return prev;
      }
    }
    const full: ExtractedCliTool = {
      ...tool,
      id: `${sourceId}:cli-tool:${allTools.length}`,
    };
    allTools.push(full);
    if (addToPendingGroup) {
      pendingTools.push(full);
    }
    return full;
  };

  let i = 0;
  while (i < lines.length) {
    const raw = lines[i];
    const trimmed = raw.trim();

    if (trimmed.startsWith("```")) {
      flushTools();
      inCodeFence = !inCodeFence;
      mdBuffer.push(raw);
      i += 1;
      continue;
    }

    if (inCodeFence) {
      mdBuffer.push(raw);
      i += 1;
      continue;
    }

    if (FOLLOWUPS_HEADER_RE.test(trimmed)) {
      flushMarkdown();
      flushTools();
      i += 1;
      const items: string[] = [];
      while (i < lines.length) {
        const ct = lines[i].trim();
        if (ct === "") {
          if (items.length > 0) {
            i += 1;
            break;
          }
          i += 1;
          continue;
        }
        const m = ct.match(FOLLOWUP_ITEM_RE);
        if (!m) break;
        items.push(m[1].trim());
        i += 1;
      }
      if (items.length > 0) {
        blocks.push({ type: "followups", title: "Suggested followups", items });
      }
      continue;
    }

    if (THINKING_HEADER_RE.test(trimmed)) {
      flushMarkdown();
      flushTools();
      i += 1;
      const thoughtLines: string[] = [];
      while (i < lines.length) {
        const cur = lines[i];
        const ct = cur.trim();
        if (
          THINKING_HEADER_RE.test(ct) ||
          TODO_HEADER_RE.test(ct) ||
          FOLLOWUPS_HEADER_RE.test(ct) ||
          TOOL_BULLET_RE.test(ct) ||
          COMMAND_PREFIX_RE.test(ct) ||
          isStrictTodoLine(ct) !== null ||
          /^#{1,4}\s+/.test(ct) ||
          ct.startsWith("```")
        ) {
          break;
        }
        if (ct === "" && thoughtLines.length > 0) {
          const nextNonBlank = lines.slice(i + 1).find((l) => l.trim() !== "");
          if (
            !nextNonBlank ||
            THINKING_HEADER_RE.test(nextNonBlank.trim()) ||
            TODO_HEADER_RE.test(nextNonBlank.trim()) ||
            FOLLOWUPS_HEADER_RE.test(nextNonBlank.trim()) ||
            TOOL_BULLET_RE.test(nextNonBlank.trim()) ||
            COMMAND_PREFIX_RE.test(nextNonBlank.trim()) ||
            isStrictTodoLine(nextNonBlank.trim()) !== null ||
            FINAL_ANSWER_START_RE.test(nextNonBlank.trim()) ||
            /^(?:[-*]|\d+\.)\s+/.test(nextNonBlank.trim()) ||
            /^#{1,4}\s+/.test(nextNonBlank.trim())
          ) {
            i += 1;
            break;
          }
        }
        thoughtLines.push(cur);
        i += 1;
      }
      const cleanedThought = thoughtLines.join("\n").trim();
      if (cleanedThought) {
        blocks.push({ type: "thinking", content: cleanedThought });
      }
      continue;
    }

    if (TODO_HEADER_RE.test(trimmed)) {
      flushMarkdown();
      flushTools();
      i += 1;
      const todos: TodoEntry[] = [];
      while (i < lines.length) {
        const ct = lines[i].trim();
        if (ct === "") {
          if (todos.length > 0) {
            i += 1;
            break;
          }
          i += 1;
          continue;
        }
        const entry = isTodoSectionItem(ct);
        if (!entry) break;
        todos.push(entry);
        i += 1;
      }
      if (todos.length > 0) {
        blocks.push({ type: "todo_list", title: "TODOs", items: todos });
      }
      continue;
    }

    const standaloneTodo = isStrictTodoLine(trimmed);
    if (standaloneTodo) {
      flushMarkdown();
      flushTools();
      const todos: TodoEntry[] = [standaloneTodo];
      i += 1;
      while (i < lines.length) {
        const ct = lines[i].trim();
        if (ct === "") break;
        const nextTodo = isStrictTodoLine(ct);
        if (!nextTodo) break;
        todos.push(nextTodo);
        i += 1;
      }
      blocks.push({ type: "todo_list", title: "Tasks", items: todos });
      continue;
    }

    const cmdMatch = trimmed.match(COMMAND_PREFIX_RE);
    if (cmdMatch) {
      flushMarkdown();
      let cmdText = cmdMatch[1].trim();
      const outputLines: string[] = [];
      i += 1;
      while (i < lines.length && looksLikeShellContinuation(cmdText, lines[i])) {
        cmdText = `${cmdText} ${lines[i].trim()}`;
        i += 1;
      }
      while (i < lines.length) {
        const ct = lines[i].trim();
        if (ct === "") {
          const nextNonBlank = lines.slice(i + 1).find((l) => l.trim() !== "");
          if (nextNonBlank && isToolOutputContinuation(nextNonBlank)) {
            i += 1;
            continue;
          }
          i += 1;
          break;
        }
        if (
          THINKING_HEADER_RE.test(ct) ||
          TODO_HEADER_RE.test(ct) ||
          FOLLOWUPS_HEADER_RE.test(ct) ||
          TOOL_BULLET_RE.test(ct) ||
          COMMAND_PREFIX_RE.test(ct) ||
          isStrictTodoLine(ct) !== null
        ) {
          break;
        }
        if (isToolOutputContinuation(ct)) {
          outputLines.push(ct);
          i += 1;
          continue;
        }
        break;
      }
      const output = outputLines.join("\n");
      pushTool({
        toolName: "Shell",
        summary: cleanToolSummary("Shell", cmdText),
        commandOrArgs: cmdText,
        output,
        status: inferToolStatus(output),
      });
      continue;
    }

    const bulletToolMatch = trimmed.match(TOOL_BULLET_RE);
    if (bulletToolMatch) {
      flushMarkdown();
      const toolName = bulletToolMatch[1].trim();
      let args = bulletToolMatch[2].trim();
      const isFileEdit = FILE_EDIT_TOOL_RE.test(toolName);
      const outputLines: string[] = [];
      const diffLines: string[] = [];
      i += 1;
      while (i < lines.length) {
        const curRaw = lines[i];
        const ct = curRaw.trim();
        if (ct === "") {
          const nextNonBlank = lines.slice(i + 1).find((l) => l.trim() !== "");
          if (
            nextNonBlank &&
            (isToolOutputContinuation(nextNonBlank) ||
              (isFileEdit && isDiffPatchLine(nextNonBlank)))
          ) {
            i += 1;
            continue;
          }
          i += 1;
          break;
        }
        if (
          THINKING_HEADER_RE.test(ct) ||
          TODO_HEADER_RE.test(ct) ||
          FOLLOWUPS_HEADER_RE.test(ct) ||
          TOOL_BULLET_RE.test(ct) ||
          COMMAND_PREFIX_RE.test(ct) ||
          isStrictTodoLine(ct) !== null
        ) {
          break;
        }
        if (isFileEdit && isDiffPatchLine(curRaw)) {
          diffLines.push(curRaw);
          i += 1;
          continue;
        }
        if (isToolOutputContinuation(ct)) {
          outputLines.push(ct);
          i += 1;
          continue;
        }
        if (
          (toolName.toLowerCase() === "read" || toolName.toLowerCase() === "glob") &&
          args.endsWith(",")
        ) {
          args = `${args} ${ct}`;
          i += 1;
          continue;
        }
        break;
      }

      if (isFileEdit && diffLines.length > 0) {
        const diffText = diffLines.join("\n");
        const added = diffLines.filter((l) => l.trimStart().startsWith("+")).length;
        const removed = diffLines.filter((l) => l.trimStart().startsWith("-")).length;
        const toolRecord = pushTool(
          {
            toolName,
            summary: cleanToolSummary(toolName, args),
            commandOrArgs: args,
            output: diffText,
            status: "done",
          },
          false,
        );
        flushTools();
        blocks.push({
          type: "file_edit",
          edit: {
            id: toolRecord.id,
            toolName,
            filePath: args || "file",
            added,
            removed,
            diff: diffText,
          },
        });
      } else {
        const output = outputLines.join("\n");
        pushTool({
          toolName,
          summary: cleanToolSummary(toolName, args),
          commandOrArgs: args,
          output,
          status: inferToolStatus(output),
        });
      }
      continue;
    }

    if (TOOL_META_LINE_RE.test(trimmed)) {
      flushMarkdown();
      const metaLines = [trimmed];
      i += 1;
      while (i < lines.length && TOOL_META_LINE_RE.test(lines[i].trim())) {
        metaLines.push(lines[i].trim());
        i += 1;
      }
      if (pendingTools.length > 0) {
        const last = pendingTools[pendingTools.length - 1];
        const joined = metaLines.join("\n");
        last.output = last.output ? `${last.output}\n${joined}` : joined;
      } else {
        pushTool({
          toolName: "Tool",
          summary: cleanToolSummary("Tool", metaLines[0]),
          commandOrArgs: metaLines.join(" · "),
          output: metaLines.join("\n"),
          status: "done",
        });
      }
      continue;
    }

    if (isStandaloneCodeDiffLine(raw)) {
      let lookahead = i;
      const diffLines: string[] = [];
      while (lookahead < lines.length) {
        const l = lines[lookahead];
        const lt = l.trim();
        if (lt === "") {
          const nextNonBlank = lines.slice(lookahead + 1).find((x) => x.trim() !== "");
          if (nextNonBlank && isStandaloneCodeDiffLine(nextNonBlank)) {
            lookahead += 1;
            continue;
          }
          break;
        }
        if (isStandaloneCodeDiffLine(l)) {
          diffLines.push(l);
          lookahead += 1;
          continue;
        }
        break;
      }
      const isSingleHugeDiff =
        diffLines.length === 1 &&
        (diffLines[0].length >= 140 || (diffLines[0].match(/\s\+\s+/g)?.length ?? 0) >= 2);
      if (diffLines.length >= 2 || isSingleHugeDiff) {
        flushMarkdown();
        const diffText = diffLines.join("\n");
        const added = diffLines.filter((l) => l.trimStart().startsWith("+")).length;
        const removed = diffLines.filter((l) => l.trimStart().startsWith("-")).length;
        const toolRecord = pushTool(
          {
            toolName: "Edit",
            summary: `Patch diff (+${added} / -${removed})`,
            commandOrArgs: `Patch diff (+${added} / -${removed})`,
            output: diffText,
            status: "done",
          },
          false,
        );
        flushTools();
        blocks.push({
          type: "file_edit",
          edit: {
            id: toolRecord.id,
            toolName: "Edit",
            filePath: "Code diff",
            added,
            removed,
            diff: diffText,
          },
        });
        i = lookahead;
        continue;
      }
    }

    if (pendingTools.length > 0 && trimmed === "") {
      i += 1;
      continue;
    }

    if (pendingTools.length > 0 && (isToolOutputContinuation(trimmed) || isWrappedShellFragment(trimmed))) {
      const last = pendingTools[pendingTools.length - 1];
      last.output = last.output ? `${last.output}\n${trimmed}` : trimmed;
      last.status = inferToolStatus(last.output);
      i += 1;
      continue;
    }

    if (isWrappedShellFragment(trimmed)) {
      flushMarkdown();
      pushTool({
        toolName: "Shell",
        summary: cleanToolSummary("Shell", trimmed),
        commandOrArgs: trimmed,
        output: "",
        status: "done",
      });
      i += 1;
      continue;
    }

    flushTools();
    mdBuffer.push(raw);
    i += 1;
  }

  flushTools();
  flushMarkdown();

  const followupsBlocks: RichTranscriptBlock[] = [];
  const mainBlocks: RichTranscriptBlock[] = [];
  for (const b of blocks) {
    if (b.type === "followups") {
      followupsBlocks.push(b);
    } else {
      mainBlocks.push(b);
    }
  }
  const ordered = [...mainBlocks, ...followupsBlocks];
  return { blocks: ordered, tools: allTools };
}

export function extractedToolsToToolCallItems(
  tools: ExtractedCliTool[],
  timestamp: string,
  turnId?: string,
): ToolCallItem[] {
  return tools.map((t) => {
    const stdout = t.output || t.commandOrArgs;
    const isError = t.status === "failed";
    const completed = t.status !== "running";
    return {
      kind: "tool_call",
      item_id: t.id,
      turn_id: turnId ?? "cli-turn",
      timestamp,
      tool_name: t.toolName,
      arguments: t.commandOrArgs
        ? t.toolName === "Shell"
          ? { command: t.commandOrArgs }
          : { target: t.commandOrArgs }
        : {},
      is_error: isError,
      completed,
      output: completed
        ? {
            stdout,
            stderr: isError ? t.output : "",
            exit_code: isError ? 1 : 0,
            duration_ms: 0,
            truncated: false,
            total_bytes: stdout.length,
            total_lines: stdout ? stdout.split("\n").length : 0,
          }
        : null,
    };
  });
}
