export type AppLogLevel = "error" | "warn" | "info";

export interface AppLogEntry {
  id: string;
  timestamp: string;
  level: AppLogLevel;
  source: "frontend" | "backend";
  target: string;
  message: string;
}

const MAX_FRONTEND_LOGS = 500;
const frontendLogs: AppLogEntry[] = [];
const listeners = new Set<() => void>();
let seq = 0;
let installed = false;

function notifyListeners(): void {
  listeners.forEach((fn) => fn());
}

export function logAppEvent(
  level: AppLogLevel,
  target: string,
  message: string,
): void {
  const clean = message.trim();
  if (!clean) return;
  seq += 1;
  frontendLogs.push({
    id: `fe-${seq}`,
    timestamp: new Date().toISOString(),
    level,
    source: "frontend",
    target,
    message: clean,
  });
  if (frontendLogs.length > MAX_FRONTEND_LOGS) {
    frontendLogs.splice(0, frontendLogs.length - MAX_FRONTEND_LOGS);
  }
  notifyListeners();
}

export function getFrontendLogs(): AppLogEntry[] {
  return [...frontendLogs];
}

export function clearFrontendLogs(): void {
  frontendLogs.length = 0;
  notifyListeners();
}

export function subscribeFrontendLogs(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function formatArgs(args: unknown[]): string {
  return args
    .map((arg) => {
      if (arg instanceof Error) return arg.stack || arg.message;
      if (typeof arg === "string") return arg;
      try {
        return JSON.stringify(arg);
      } catch {
        return String(arg);
      }
    })
    .join(" ");
}

export function installGlobalLogCapture(): void {
  if (installed || typeof window === "undefined") return;
  installed = true;

  window.addEventListener("error", (event) => {
    const detail = event.error instanceof Error ? event.error.stack || event.error.message : event.message;
    logAppEvent("error", "window.error", detail || "Unhandled window error");
  });

  window.addEventListener("unhandledrejection", (event) => {
    const reason =
      event.reason instanceof Error
        ? event.reason.stack || event.reason.message
        : String(event.reason ?? "Unhandled promise rejection");
    logAppEvent("error", "window.unhandledrejection", reason);
  });

  const origError = console.error.bind(console);
  console.error = (...args: unknown[]) => {
    logAppEvent("error", "console.error", formatArgs(args));
    origError(...args);
  };

  const origWarn = console.warn.bind(console);
  console.warn = (...args: unknown[]) => {
    logAppEvent("warn", "console.warn", formatArgs(args));
    origWarn(...args);
  };
}

export function formatDiagnosticLogText(entries: AppLogEntry[]): string {
  const header = [
    "# DarkHorse Studio Diagnostic Logs",
    `Generated: ${new Date().toISOString()}`,
    `User-Agent: ${typeof navigator !== "undefined" ? navigator.userAgent : "unknown"}`,
    `Entries: ${entries.length}`,
    "",
  ];
  const lines = entries.map(
    (entry) =>
      `[${entry.timestamp}] [${entry.level.toUpperCase()}] [${entry.source}:${entry.target}] ${entry.message}`,
  );
  return [...header, ...lines].join("\n");
}

export function buildGitHubIssueBody(entries: AppLogEntry[], notes: string): string {
  const tail = entries.slice(-120);
  const logBlock = formatDiagnosticLogText(tail);
  const trimmedNotes = notes.trim();
  const sections = [
    "## Summary",
    trimmedNotes || "_Describe what happened and how to reproduce it._",
    "",
    "## Environment",
    `- App: DarkHorse Studio`,
    `- Platform: ${typeof navigator !== "undefined" ? navigator.platform : "unknown"}`,
    `- Captured at: ${new Date().toISOString()}`,
    "",
    `## Diagnostic Logs (last ${tail.length} of ${entries.length} entries)`,
    "```log",
    logBlock,
    "```",
  ];
  return sections.join("\n");
}
