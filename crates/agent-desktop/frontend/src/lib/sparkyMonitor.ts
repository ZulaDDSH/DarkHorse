import type { PendingApproval, StudioSnapshot, ThreadItem, ThreadView } from "./types";
import type { SparkyMood } from "../components/SparkyAvatar";

export const SPARKY_THREAD_PREFIX = "[sparky]";
export const SPARKY_CONTEXT_OPEN = "[SPARKY_ALL_CHATS_CONTEXT]";
export const SPARKY_CONTEXT_CLOSE = "[/SPARKY_ALL_CHATS_CONTEXT]";
export const SPARKY_SIMPLE_OPEN = "[SPARKY_SIMPLE_CHAT]";
export const SPARKY_SIMPLE_CLOSE = "[/SPARKY_SIMPLE_CHAT]";

const ALL_CHATS_CONTEXT_RE =
  /\b(chats?|threads?|conversations?|sessions?|tabs?|status|progress|radar|monitor(?:ing)?|brief(?:ing)?|summar(?:y|ize|ise)|overview|recap|report|update|approvals?|pending|errors?|fail(?:ed|ing|ures?)?|stuck|blocked|running|finished|attention|waiting|builds?|tests?|swarm|workers?|agents?|tasks?)\b|what(?:'s| is| are)\b[^?\n]{0,40}\b(happening|going on|doing|running|blocked|stuck|waiting|finished|failing|need(?:s|ing)?)\b/i;

export function shouldAttachAllChatsContext(prompt: string): boolean {
  const trimmed = prompt.trim();
  if (!trimmed) return false;
  return ALL_CHATS_CONTEXT_RE.test(trimmed);
}

export function buildSimpleSparkyContext(): string {
  return `${SPARKY_SIMPLE_OPEN} You are Sparky, the user's friendly companion inside DarkHorse. Reply naturally and concisely in plain English without scanning or summarizing chats unless asked. ${SPARKY_SIMPLE_CLOSE}`;
}

export type MonitoredThreadState = "approval" | "error" | "running" | "idle";

export interface MonitoredThreadEntry {
  threadId: string;
  title: string;
  state: MonitoredThreadState;
  detail: string;
  updatedAt: string;
  turnCount: number;
  activeToolName: string | null;
  lastErrorText: string | null;
  pendingApproval: PendingApproval | null;
  workspaceDir: string | null;
}

export interface SparkyRadarSummary {
  mood: SparkyMood;
  statusLine: string;
  badgeText: string | null;
  badgeColor: string;
  approvalCount: number;
  errorCount: number;
  runningCount: number;
  totalChats: number;
  entries: MonitoredThreadEntry[];
}

export function isInternalHelperThread(title?: string | null): boolean {
  const trimmed = (title ?? "").trimStart().toLowerCase();
  return trimmed.startsWith("[btw]") || trimmed.startsWith(SPARKY_THREAD_PREFIX);
}

function deriveCleanTitle(thread: ThreadView): string {
  const explicit = thread.summary.title?.trim();
  if (
    explicit &&
    explicit !== "New Conversation" &&
    explicit !== "New Thread" &&
    explicit !== "New Studio Thread"
  ) {
    return explicit;
  }
  const firstUser = thread.items.find((item) => item.kind === "user_message");
  if (firstUser && firstUser.kind === "user_message" && firstUser.text.trim()) {
    const line = firstUser.text.trim().split("\n")[0];
    return line.length > 42 ? `${line.slice(0, 42)}…` : line;
  }
  return "Untitled";
}

function findRunningTool(items: ThreadItem[]): string | null {
  for (let i = items.length - 1; i >= 0; i--) {
    const item = items[i];
    if (item.kind === "tool_call" && !item.completed) {
      return item.tool_name;
    }
  }
  return null;
}

function findRecentToolError(items: ThreadItem[]): string | null {
  const recent = items.slice(-6);
  for (let i = recent.length - 1; i >= 0; i--) {
    const item = recent[i];
    if (item.kind === "tool_call" && item.completed && item.is_error) {
      const errOut = item.output?.stderr?.trim() || item.output?.stdout?.trim() || "";
      const firstLine = errOut.split("\n")[0]?.slice(0, 90) ?? "";
      return firstLine ? `${item.tool_name}: ${firstLine}` : `${item.tool_name} failed`;
    }
    if (item.kind === "assistant_text" || item.kind === "user_message") {
      break;
    }
  }
  return null;
}

export function computeSparkyRadar(
  snapshot: StudioSnapshot,
  recentlyFinishedIds: ReadonlySet<string>,
  archivedThreadIds?: ReadonlySet<string>,
): SparkyRadarSummary {
  const approvalsByThread = new Map<string, PendingApproval>();
  let visibleApprovalCount = 0;
  for (const ap of snapshot.pending_approvals) {
    if (archivedThreadIds?.has(ap.thread_id)) continue;
    visibleApprovalCount += 1;
    if (!approvalsByThread.has(ap.thread_id)) {
      approvalsByThread.set(ap.thread_id, ap);
    }
  }

  const entries: MonitoredThreadEntry[] = [];
  for (const thread of snapshot.threads) {
    if (isInternalHelperThread(thread.summary.title)) continue;
    const tid = thread.summary.thread_id;
    if (archivedThreadIds?.has(tid)) continue;
    const title = deriveCleanTitle(thread);
    const pendingApproval = approvalsByThread.get(tid) ?? null;
    const isRunning = Boolean(thread.active_turn_id);
    const activeToolName = isRunning ? findRunningTool(thread.items) : null;
    const lastErrorText = !isRunning ? findRecentToolError(thread.items) : null;

    let state: MonitoredThreadState = "idle";
    let detail = thread.summary.turn_count
      ? `Idle · ${thread.summary.turn_count} turn${thread.summary.turn_count === 1 ? "" : "s"}`
      : "Ready";

    if (pendingApproval) {
      state = "approval";
      detail = `Approval: ${pendingApproval.request.summary}`;
    } else if (lastErrorText) {
      state = "error";
      detail = lastErrorText;
    } else if (isRunning) {
      state = "running";
      detail = activeToolName
        ? `Running ${activeToolName}…`
        : thread.active_goal
          ? `Goal step ${thread.active_goal.iteration}/${thread.active_goal.max_iterations}`
          : "Streaming response…";
    }

    entries.push({
      threadId: tid,
      title,
      state,
      detail,
      updatedAt: thread.summary.updated_at,
      turnCount: thread.summary.turn_count,
      activeToolName,
      lastErrorText,
      pendingApproval,
      workspaceDir: thread.summary.workspace_dir ?? null,
    });
  }

  const priority: Record<MonitoredThreadState, number> = {
    approval: 0,
    error: 1,
    running: 2,
    idle: 3,
  };
  entries.sort((a, b) => {
    const p = priority[a.state] - priority[b.state];
    if (p !== 0) return p;
    return new Date(b.updatedAt).getTime() - new Date(a.updatedAt).getTime();
  });

  const approvalCount = visibleApprovalCount;
  const errorCount = entries.filter((e) => e.state === "error").length;
  const runningCount = entries.filter((e) => e.state === "running").length;

  let mood: SparkyMood = "idle";
  let statusLine = entries.length === 0 ? "Watching for chats" : `All quiet · ${entries.length} chat${entries.length === 1 ? "" : "s"}`;
  let badgeText: string | null = null;
  let badgeColor = "#0EA5E9";

  if (approvalCount > 0) {
    mood = "approval";
    statusLine = `${approvalCount} approval${approvalCount === 1 ? "" : "s"} waiting`;
    badgeText = String(approvalCount);
    badgeColor = "#F59E0B";
  } else if (errorCount > 0) {
    mood = "alert";
    statusLine = `${errorCount} chat error${errorCount === 1 ? "" : "s"}`;
    badgeText = "!";
    badgeColor = "#EF4444";
  } else if (runningCount > 0) {
    mood = "monitoring";
    statusLine = `${runningCount} chat${runningCount === 1 ? "" : "s"} running`;
    badgeText = String(runningCount);
    badgeColor = "#0EA5E9";
  } else if (recentlyFinishedIds.size > 0) {
    mood = "done";
    statusLine = `${recentlyFinishedIds.size} chat${recentlyFinishedIds.size === 1 ? "" : "s"} finished`;
    badgeText = "✓";
    badgeColor = "#10B981";
  }

  return {
    mood,
    statusLine,
    badgeText,
    badgeColor,
    approvalCount,
    errorCount,
    runningCount,
    totalChats: entries.length,
    entries,
  };
}

export function buildAllChatsContextSnapshot(
  snapshot: StudioSnapshot,
  radar: SparkyRadarSummary,
  activeThreadId: string | null,
): string {
  const lines: string[] = [
    SPARKY_CONTEXT_OPEN,
    "You are Sparky, the user's dedicated companion bot inside DarkHorse who monitors ALL chats and keeps the user informed clearly in plain English.",
    `Summary: ${radar.totalChats} chats total | ${radar.runningCount} running | ${radar.approvalCount} pending approvals | ${radar.errorCount} with recent errors.`,
  ];

  if (snapshot.pending_approvals.length > 0) {
    lines.push("Pending approvals:");
    for (const ap of snapshot.pending_approvals.slice(0, 8)) {
      lines.push(`- [Approval ${ap.request.kind}] thread=${ap.thread_id}: ${ap.request.summary}`);
    }
  }

  lines.push("Monitored chats (most urgent first):");
  for (const entry of radar.entries.slice(0, 12)) {
    const activeTag = entry.threadId === activeThreadId ? " [CURRENTLY OPEN]" : "";
    const thread = snapshot.threads.find((t) => t.summary.thread_id === entry.threadId);
    const lastAssistant = thread
      ? [...thread.items]
          .reverse()
          .find((item): item is Extract<ThreadItem, { kind: "assistant_text" }> => item.kind === "assistant_text")
      : undefined;
    const snippet = lastAssistant ? lastAssistant.text.replace(/\s+/g, " ").slice(0, 220) : "";
    lines.push(
      `- [${entry.state.toUpperCase()}] "${entry.title}"${activeTag}: ${entry.detail}${snippet ? ` | Last reply: ${snippet}` : ""}`,
    );
  }

  lines.push(
    "Answer concisely in plain English. Highlight what needs the user's attention first.",
    SPARKY_CONTEXT_CLOSE,
  );
  return lines.join("\n");
}

export function stripSparkyContext(text: string): string {
  const trimmed = text.trimStart();
  const fullEnd = trimmed.indexOf(SPARKY_CONTEXT_CLOSE);
  if (trimmed.startsWith(SPARKY_CONTEXT_OPEN) && fullEnd !== -1) {
    return trimmed.slice(fullEnd + SPARKY_CONTEXT_CLOSE.length).trim();
  }
  const simpleEnd = trimmed.indexOf(SPARKY_SIMPLE_CLOSE);
  if (trimmed.startsWith(SPARKY_SIMPLE_OPEN) && simpleEnd !== -1) {
    return trimmed.slice(simpleEnd + SPARKY_SIMPLE_CLOSE.length).trim();
  }
  return text;
}
