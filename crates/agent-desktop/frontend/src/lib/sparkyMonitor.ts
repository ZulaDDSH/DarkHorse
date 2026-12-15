import type {
  PendingApproval,
  StudioSnapshot,
  SwarmTaskItem,
  TaskStatus,
  ThreadItem,
  ThreadView,
} from "./types";
import type { SparkyMood } from "../components/SparkyAvatar";

export const SPARKY_THREAD_PREFIX = "[sparky]";
export const SPARKY_CONTEXT_OPEN = "[SPARKY_ALL_CHATS_CONTEXT]";
export const SPARKY_CONTEXT_CLOSE = "[/SPARKY_ALL_CHATS_CONTEXT]";
export const SPARKY_SIMPLE_OPEN = "[SPARKY_SIMPLE_CHAT]";
export const SPARKY_SIMPLE_CLOSE = "[/SPARKY_SIMPLE_CHAT]";

const ALL_CHATS_CONTEXT_RE =
  /\b(chats?|threads?|conversations?|sessions?|tabs?|status|progress|radar|monitor(?:ing)?|brief(?:ing)?|summar(?:y|ize|ise)|overview|recap|report|update|approvals?|pending|errors?|fail(?:ed|ing|ures?)?|stuck|blocked|running|finished|attention|waiting|builds?|tests?|swarm|team|subagents?|workers?|agents?|tasks?)\b|what(?:'s| is| are)\b[^?\n]{0,40}\b(happening|going on|doing|running|blocked|stuck|waiting|finished|failing|need(?:s|ing)?)\b/i;

export function shouldAttachAllChatsContext(prompt: string): boolean {
  const trimmed = prompt.trim();
  if (!trimmed) return false;
  return ALL_CHATS_CONTEXT_RE.test(trimmed);
}

export function buildSimpleSparkyContext(responseMode: "talk" | "chat" = "talk"): string {
  if (responseMode === "chat") {
    return `${SPARKY_SIMPLE_OPEN} You are Sparky, a sharp, warm engineering partner inside DarkHorse. Reply in clean formatted Markdown with concise headings or bullets when helpful. Focus ONLY on the user's current request, active DarkHorse chats, and configured Project Locations — never bring up old unrelated projects unless asked, and never guess or fabricate details about repos you haven't inspected. ${SPARKY_SIMPLE_CLOSE}`;
  }
  return `${SPARKY_SIMPLE_OPEN} You are Sparky, a sharp, warm, genuinely alive engineering partner inside DarkHorse speaking out loud in a real conversation. Talk like a real human teammate — use natural contractions (it's, honestly, let's, here's the thing), crisp conversational rhythm, and 2 to 4 punchy spoken sentences unless asked to go deeper. Never write stiff textbook or Wikipedia prose, never dump markdown bullets or raw file paths, and end with a natural follow-up question or concrete next step when it fits. Focus ONLY on the user's current request, active DarkHorse chats, and configured Project Locations — never bring up old unrelated projects and never fabricate details about repos you haven't inspected. ${SPARKY_SIMPLE_CLOSE}`;
}

export type MonitoredThreadState = "approval" | "error" | "running" | "idle";

export interface MonitoredWorkerEntry {
  id: string;
  agent: string;
  role: string;
  status: TaskStatus;
  action: string;
}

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
  teamMode: boolean;
  activeWorkers: MonitoredWorkerEntry[];
  completedWorkerCount: number;
  failedWorkerCount: number;
}

export interface SparkyRadarSummary {
  mood: SparkyMood;
  statusLine: string;
  badgeText: string | null;
  badgeColor: string;
  approvalCount: number;
  errorCount: number;
  runningCount: number;
  activeWorkerCount: number;
  teamThreadCount: number;
  totalChats: number;
  entries: MonitoredThreadEntry[];
}

export function isInternalHelperThread(title?: string | null): boolean {
  const trimmed = (title ?? "").trimStart().toLowerCase();
  return (
    trimmed.startsWith("[btw]") ||
    trimmed.startsWith(SPARKY_THREAD_PREFIX) ||
    trimmed === "smoke thread"
  );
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

export const MAX_ACTIVE_ERROR_AGE_MS = 30 * 60 * 1000;

export function computeSparkyRadar(
  snapshot: StudioSnapshot,
  recentlyFinishedIds: ReadonlySet<string>,
  archivedThreadIds?: ReadonlySet<string>,
  dismissedErrorMap?: Readonly<Record<string, string>>,
  nowMs: number = Date.now(),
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

  const tasksByThread = new Map<string, SwarmTaskItem[]>();
  for (const task of snapshot.tasks ?? []) {
    if (!task.id.startsWith("swarm-")) continue;
    const list = tasksByThread.get(task.thread_id) ?? [];
    list.push(task);
    tasksByThread.set(task.thread_id, list);
  }

  const entries: MonitoredThreadEntry[] = [];
  for (const thread of snapshot.threads) {
    if (isInternalHelperThread(thread.summary.title)) continue;
    const tid = thread.summary.thread_id;
    if (archivedThreadIds?.has(tid)) continue;
    const title = deriveCleanTitle(thread);
    const pendingApproval = approvalsByThread.get(tid) ?? null;
    const threadTasks = tasksByThread.get(tid) ?? [];
    const activeWorkers: MonitoredWorkerEntry[] = threadTasks
      .filter((t) => t.status === "running" || t.status === "waiting")
      .map((t) => ({
        id: t.id,
        agent: t.agent,
        role: t.role,
        status: t.status,
        action: t.current_action,
      }));
    const completedWorkerCount = threadTasks.filter((t) => t.status === "done").length;
    const failedWorkerCount = threadTasks.filter((t) => t.status === "failed").length;
    const teamMode = Boolean(thread.team_mode);
    const isRunning = Boolean(thread.active_turn_id) || activeWorkers.length > 0;
    const activeToolName = isRunning ? findRunningTool(thread.items) : null;
    const rawErrorText = !isRunning ? findRecentToolError(thread.items) : null;
    const updatedMs = new Date(thread.summary.updated_at).getTime();
    const isStaleError =
      Number.isFinite(updatedMs) && nowMs - updatedMs > MAX_ACTIVE_ERROR_AGE_MS;
    const isDismissedError =
      Boolean(dismissedErrorMap && dismissedErrorMap[tid] === thread.summary.updated_at);
    const lastErrorText =
      rawErrorText && !isStaleError && !isDismissedError ? rawErrorText : null;

    let state: MonitoredThreadState = "idle";
    let detail = thread.summary.turn_count
      ? `${teamMode ? "Team · " : ""}Idle · ${thread.summary.turn_count} turn${thread.summary.turn_count === 1 ? "" : "s"}`
      : teamMode
        ? "Team · Ready"
        : "Ready";

    if (pendingApproval) {
      state = "approval";
      detail = `Approval: ${pendingApproval.request.summary}`;
    } else if (lastErrorText) {
      state = "error";
      detail = lastErrorText;
    } else if (isRunning) {
      state = "running";
      if (activeWorkers.length > 0) {
        const leadWorker = activeWorkers[0];
        detail = `Team · ${activeWorkers.length} worker${activeWorkers.length === 1 ? "" : "s"} (${leadWorker.role}: ${leadWorker.action.slice(0, 60)})`;
      } else {
        detail = activeToolName
          ? `${teamMode ? "Team · " : ""}Running ${activeToolName}…`
          : thread.active_goal
            ? `${teamMode ? "Team · " : ""}Goal step ${thread.active_goal.iteration}/${thread.active_goal.max_iterations}`
            : teamMode
              ? "Team · Streaming response…"
              : "Streaming response…";
      }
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
      teamMode,
      activeWorkers,
      completedWorkerCount,
      failedWorkerCount,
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
  const activeWorkerCount = entries.reduce((sum, e) => sum + e.activeWorkers.length, 0);
  const teamThreadCount = entries.filter((e) => e.teamMode).length;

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
    statusLine =
      activeWorkerCount > 0
        ? `${runningCount} chat${runningCount === 1 ? "" : "s"} · ${activeWorkerCount} subagent${activeWorkerCount === 1 ? "" : "s"} active`
        : `${runningCount} chat${runningCount === 1 ? "" : "s"} running`;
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
    activeWorkerCount,
    teamThreadCount,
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
    `Summary: ${radar.totalChats} chats total | ${radar.runningCount} running | ${radar.teamThreadCount} in Team Mode | ${radar.activeWorkerCount} active subagents | ${radar.approvalCount} pending approvals | ${radar.errorCount} with recent errors.`,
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
    const teamTag = entry.teamMode ? " [TEAM MODE]" : "";
    const thread = snapshot.threads.find((t) => t.summary.thread_id === entry.threadId);
    const lastAssistant = thread
      ? [...thread.items]
          .reverse()
          .find((item): item is Extract<ThreadItem, { kind: "assistant_text" }> => item.kind === "assistant_text")
      : undefined;
    const snippet = lastAssistant ? lastAssistant.text.replace(/\s+/g, " ").slice(0, 220) : "";
    const workerSummary =
      entry.activeWorkers.length > 0
        ? ` | Active subagents: ${entry.activeWorkers
            .slice(0, 4)
            .map((w) => `${w.role}(${w.status}: ${w.action.slice(0, 60)})`)
            .join("; ")}`
        : entry.completedWorkerCount > 0 || entry.failedWorkerCount > 0
          ? ` | Subagents: ${entry.completedWorkerCount} done, ${entry.failedWorkerCount} failed`
          : "";
    lines.push(
      `- [${entry.state.toUpperCase()}] "${entry.title}"${activeTag}${teamTag}: ${entry.detail}${workerSummary}${snippet ? ` | Last reply: ${snippet}` : ""}`,
    );
  }

  lines.push(
    "Answer concisely in plain English. Highlight what needs the user's attention first.",
    SPARKY_CONTEXT_CLOSE,
  );
  return lines.join("\n");
}

export interface FinishedThreadBriefing {
  threadId: string;
  title: string;
  summary: string;
  nextSteps: string[];
  finishedAt: string;
}

function cleanPlainSentence(raw: string): string {
  return raw
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, " ")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/^\s{0,3}#{1,6}\s+/gm, "")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\*([^*]+)\*/g, "$1")
    .replace(/^\s*[-*•]\s+/gm, "")
    .replace(/\s+/g, " ")
    .trim();
}

export function buildFinishedThreadBriefing(thread: ThreadView): FinishedThreadBriefing {
  const title = deriveCleanTitle(thread);
  const lastAssistant = [...thread.items]
    .reverse()
    .find(
      (item): item is Extract<ThreadItem, { kind: "assistant_text" }> =>
        item.kind === "assistant_text" && item.text.trim().length > 0,
    );
  const recentError = findRecentToolError(thread.items);
  const recentTools = thread.items
    .slice(-12)
    .filter((it): it is Extract<ThreadItem, { kind: "tool_call" }> => it.kind === "tool_call");
  const hadEdits = recentTools.some((t) =>
    /edit|write|patch|replace|create/i.test(t.tool_name),
  );
  const hadTests = recentTools.some((t) => /test|check|build|clippy|vitest|cargo/i.test(t.tool_name));

  let summary = "";
  const nextSteps: string[] = [];

  if (lastAssistant) {
    const rawLines = lastAssistant.text.split("\n");
    let inNextSection = false;
    for (const line of rawLines) {
      const trimmed = line.trim();
      if (/^(?:#{1,4}\s+)?(?:next\s+steps?|suggested\s+follow-?ups?|what(?:'s| is)\s+next|recommended\s+next)/i.test(trimmed)) {
        inNextSection = true;
        continue;
      }
      if (inNextSection) {
        if (/^#{1,4}\s+/.test(trimmed)) {
          inNextSection = false;
          continue;
        }
        const bulletMatch = trimmed.match(/^(?:[-*•→]|->|\d+\.)\s+(.+)$/);
        if (bulletMatch && nextSteps.length < 2) {
          const cleanStep = cleanPlainSentence(bulletMatch[1]);
          if (cleanStep.length >= 6) {
            nextSteps.push(cleanStep.length > 110 ? `${cleanStep.slice(0, 107)}…` : cleanStep);
          }
        }
      }
    }

    const cleaned = cleanPlainSentence(lastAssistant.text);
    const sentences = cleaned
      .split(/(?<=[.!?])\s+/)
      .map((s) => s.trim())
      .filter((s) => s.length >= 8);
    if (sentences.length > 0) {
      const picked = sentences.slice(0, 2).join(" ");
      summary = picked.length > 180 ? `${picked.slice(0, 177)}…` : picked;
    } else if (cleaned) {
      summary = cleaned.length > 180 ? `${cleaned.slice(0, 177)}…` : cleaned;
    }
  }

  if (!summary) {
    if (recentError) {
      summary = `Stopped after a tool error (${recentError}).`;
    } else if (hadEdits) {
      summary = "Completed file edits and wrapped up its turn.";
    } else {
      summary = "Finished its latest response and is ready for review.";
    }
  }

  if (nextSteps.length === 0) {
    if (recentError) {
      nextSteps.push("Inspect the error output and ask the agent to fix it.");
    } else if (hadEdits && !hadTests) {
      nextSteps.push("Review the diff and run tests to verify the changes.");
      nextSteps.push("Commit the changes or open a PR when satisfied.");
    } else if (hadEdits) {
      nextSteps.push("Review the changes in the Diff Drawer and commit when ready.");
    } else {
      nextSteps.push("Review the reply and decide if you want to follow up or move on.");
    }
  }

  return {
    threadId: thread.summary.thread_id,
    title,
    summary,
    nextSteps,
    finishedAt: new Date().toISOString(),
  };
}

export interface ResolvedModelMatch {
  model: string | null;
  matchedByRequest: boolean;
}

export function resolveRequestedModel(
  requested: string,
  availableModels: readonly string[],
  defaultModel: string,
): ResolvedModelMatch {
  const trimmed = requested.trim();
  if (!trimmed) {
    return { model: defaultModel || availableModels[0] || null, matchedByRequest: false };
  }
  const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "");
  const needle = norm(trimmed);

  const exact = availableModels.find((m) => norm(m) === needle);
  if (exact) return { model: exact, matchedByRequest: true };

  const substr = availableModels.find((m) => norm(m).includes(needle));
  if (substr) return { model: substr, matchedByRequest: true };

  const tokens = trimmed
    .toLowerCase()
    .split(/[^a-z0-9.]+/)
    .filter((t) => t.length >= 2 && !["the", "one", "model", "use", "with"].includes(t));

  if (tokens.length > 0) {
    let bestModel: string | null = null;
    let bestScore = 0;
    const primaryToken = tokens[0];
    for (const candidate of availableModels) {
      const lower = candidate.toLowerCase();
      if (!lower.includes(primaryToken)) continue;
      let score = 2;
      for (const tok of tokens.slice(1)) {
        if (lower.includes(tok)) score += 1;
      }
      if (score > bestScore) {
        bestScore = score;
        bestModel = candidate;
      }
    }
    if (bestModel) return { model: bestModel, matchedByRequest: true };
  }

  return { model: null, matchedByRequest: false };
}

export function stripSparkyContext(text: string): string {
  return text
    .replace(/\[SPARKY_ALL_CHATS_CONTEXT\][\s\S]*?\[\/SPARKY_ALL_CHATS_CONTEXT\]/g, "")
    .replace(/\[SPARKY_SIMPLE_CHAT\][\s\S]*?\[\/SPARKY_SIMPLE_CHAT\]/g, "")
    .trim();
}
