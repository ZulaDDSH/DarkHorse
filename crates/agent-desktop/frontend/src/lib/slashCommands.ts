export type SlashProviderScope =
  | "all"
  | "anthropic"
  | "open_ai"
  | "freebuff"
  | "open_ai_compatible";

export interface SlashCommandDef {
  command: string;
  usage: string;
  description: string;
  scope: SlashProviderScope;
  takesArgs?: boolean;
  handler: "local" | "forward";
}

export const SLASH_COMMANDS: SlashCommandDef[] = [
  {
    command: "/interview",
    usage: "/interview [topic]",
    description: "Ask 3-5 focused clarifying questions one step at a time before planning or editing",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/review",
    usage: "/review [focus]",
    description: "Inspect current git diff/changes for bugs, edge cases, security issues, and missing tests (read-only)",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/agent",
    usage: "/agent <name> [task]",
    description: "Invoke a named specialist (file-picker, explorer, implementer, verifier, reviewer)",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/file-picker",
    usage: "/file-picker <query>",
    description: "Fast read-only pass ranking the exact workspace files relevant to a query before coding",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/goal",
    usage: "/goal <objective>",
    description: "Run an autonomous goal loop that reviews each turn and sends follow-ups until complete (/goal stop to halt)",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/btw",
    usage: "/btw [message]",
    description: "Open a side chat that watches and talks with the main chat without interrupting it",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/help",
    usage: "/help",
    description: "List available slash commands for the active provider",
    scope: "all",
    handler: "local",
  },
  {
    command: "/status",
    usage: "/status",
    description: "Show active provider, model, connection, and context budget",
    scope: "all",
    handler: "local",
  },
  {
    command: "/usage",
    usage: "/usage",
    description: "Refresh and display Freebuff hourly usage left and session tokens",
    scope: "all",
    handler: "local",
  },
  {
    command: "/model",
    usage: "/model <model-id>",
    description: "Switch the active model (queues mid-turn if streaming)",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/fork",
    usage: "/fork",
    description: "Fork the current thread from the latest message",
    scope: "all",
    handler: "local",
  },
  {
    command: "/new",
    usage: "/new",
    description: "Start a fresh thread in the current session",
    scope: "all",
    handler: "local",
  },
  {
    command: "/clear",
    usage: "/clear",
    description: "Clear the composer draft or start a clean thread",
    scope: "all",
    handler: "local",
  },
  {
    command: "/plan",
    usage: "/plan <goal>",
    description: "Plan a typed Task DAG with MasterController",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/swarm",
    usage: "/swarm [goal]",
    description: "Enable Team Mode and dispatch a multi-agent team with subagents in this chat",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/team",
    usage: "/team [on|off]",
    description: "Toggle Team Mode (lead agent + subagents) for this chat",
    scope: "all",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/memory",
    usage: "/memory [query]",
    description: "Open the Memory panel for global and project memory",
    scope: "anthropic",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/permissions",
    usage: "/permissions",
    description: "Inspect and manage tool permission rules",
    scope: "anthropic",
    handler: "local",
  },
  {
    command: "/settings",
    usage: "/settings",
    description: "Open Studio Settings & Connectors",
    scope: "all",
    handler: "local",
  },
  {
    command: "/login",
    usage: "/login",
    description: "Start browser sign-in for the active provider",
    scope: "all",
    handler: "local",
  },
  {
    command: "/logout",
    usage: "/logout",
    description: "Sign out the active provider account",
    scope: "all",
    handler: "local",
  },
  {
    command: "/init",
    usage: "/init",
    description: "Initialize project instructions (AGENTS.md / CLAUDE.md)",
    scope: "anthropic",
    handler: "forward",
  },
  {
    command: "/cost",
    usage: "/cost",
    description: "Inspect token usage and estimated session cost",
    scope: "anthropic",
    handler: "local",
  },
  {
    command: "/diff",
    usage: "/diff",
    description: "Inspect uncommitted workspace changes",
    scope: "open_ai",
    handler: "forward",
  },
  {
    command: "/approvals",
    usage: "/approvals",
    description: "Open pending tool approvals",
    scope: "open_ai",
    handler: "local",
  },
  {
    command: "/models",
    usage: "/models",
    description: "Show available models including Freebuff and connected providers",
    scope: "freebuff",
    handler: "local",
  },
  {
    command: "/doctor",
    usage: "/doctor",
    description: "Run provider/CLI diagnostics and connection checks",
    scope: "freebuff",
    handler: "local",
  },
  {
    command: "/import",
    usage: "/import",
    description: "Review local CLI setup and imported rules",
    scope: "freebuff",
    handler: "forward",
  },
  {
    command: "/endpoint",
    usage: "/endpoint",
    description: "Open endpoint settings for OpenAI-Compatible providers",
    scope: "open_ai_compatible",
    handler: "local",
  },
  {
    command: "/clear",
    usage: "/clear",
    description: "Clear conversation context for Claude",
    scope: "anthropic",
    handler: "forward",
  },
  {
    command: "/permissions",
    usage: "/permissions",
    description: "Manage tool permissions",
    scope: "anthropic",
    handler: "local",
  },
  {
    command: "/doctor",
    usage: "/doctor",
    description: "Run Claude diagnostics",
    scope: "anthropic",
    handler: "local",
  },
  {
    command: "/compact",
    usage: "/compact [instructions]",
    description: "Compact Claude conversation context",
    scope: "anthropic",
    takesArgs: true,
    handler: "forward",
  },
  {
    command: "/compact",
    usage: "/compact [instructions]",
    description: "Compact Codex conversation context",
    scope: "open_ai",
    takesArgs: true,
    handler: "forward",
  },
  {
    command: "/status",
    usage: "/status",
    description: "Show Codex session status",
    scope: "open_ai",
    handler: "local",
  },
  {
    command: "/model",
    usage: "/model <model-id>",
    description: "Switch Codex model",
    scope: "open_ai",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/init",
    usage: "/init",
    description: "Initialize Codex project instructions",
    scope: "open_ai",
    handler: "forward",
  },
  {
    command: "/usage",
    usage: "/usage",
    description: "Show Freebuff usage and remaining quota",
    scope: "freebuff",
    handler: "local",
  },
  {
    command: "/doctor",
    usage: "/doctor",
    description: "Run Freebuff diagnostics",
    scope: "freebuff",
    handler: "local",
  },
  {
    command: "/login",
    usage: "/login",
    description: "Sign in to Freebuff CLI",
    scope: "freebuff",
    handler: "local",
  },
  {
    command: "/init",
    usage: "/init",
    description: "Initialize Freebuff project instructions",
    scope: "freebuff",
    handler: "forward",
  },
  {
    command: "/compact",
    usage: "/compact [instructions]",
    description: "Compact Freebuff conversation context",
    scope: "freebuff",
    takesArgs: true,
    handler: "forward",
  },
  {
    command: "/model",
    usage: "/model <model-id>",
    description: "Switch OpenAI-Compatible model",
    scope: "open_ai_compatible",
    takesArgs: true,
    handler: "local",
  },
  {
    command: "/status",
    usage: "/status",
    description: "Show OpenAI-Compatible endpoint status",
    scope: "open_ai_compatible",
    handler: "local",
  },
  {
    command: "/compact",
    usage: "/compact [instructions]",
    description: "Compact conversation context for this endpoint",
    scope: "open_ai_compatible",
    takesArgs: true,
    handler: "forward",
  },
];

export function detectActiveSlashProvider(model: string): SlashProviderScope {
  const m = model.trim().toLowerCase();
  if (m.startsWith("freebuff") || m.includes("fbc/") || m.includes("deepseek-v4")) {
    return "freebuff";
  }
  if (m.startsWith("claude") || m.includes("anthropic")) {
    return "anthropic";
  }
  if (m.startsWith("gpt") || m.startsWith("o1") || m.startsWith("o3") || m.startsWith("o4") || m.includes("codex")) {
    return "open_ai";
  }
  if (m.includes("ollama") || m.includes("local") || m.includes("deepseek") || m.includes("/")) {
    return "open_ai_compatible";
  }
  return "all";
}

export function scopeLabel(scope: SlashProviderScope): string {
  switch (scope) {
    case "all":
      return "All";
    case "anthropic":
      return "Claude";
    case "open_ai":
      return "OpenAI";
    case "freebuff":
      return "Freebuff";
    case "open_ai_compatible":
      return "Endpoint";
  }
}

export function filterSlashCommands(
  input: string,
  activeProvider: SlashProviderScope,
): SlashCommandDef[] {
  const trimmed = input.trimStart();
  if (!trimmed.startsWith("/")) return [];
  const firstToken = trimmed.split(/\s+/)[0].toLowerCase();
  const scoped =
    activeProvider === "all"
      ? SLASH_COMMANDS
      : SLASH_COMMANDS.filter((item) => item.scope === "all" || item.scope === activeProvider);
  const matches = scoped.filter((item) => {
    return (
      item.command.toLowerCase().startsWith(firstToken) ||
      item.description.toLowerCase().includes(firstToken.slice(1))
    );
  });
  return [...matches].sort((a, b) => {
    const aExact = a.command.toLowerCase() === firstToken ? 0 : 1;
    const bExact = b.command.toLowerCase() === firstToken ? 0 : 1;
    if (aExact !== bExact) return aExact - bExact;
    const aScope = a.scope === activeProvider ? 0 : a.scope === "all" ? 1 : 2;
    const bScope = b.scope === activeProvider ? 0 : b.scope === "all" ? 1 : 2;
    if (aScope !== bScope) return aScope - bScope;
    return a.command.localeCompare(b.command);
  });
}

const INLINE_KNOWN_COMMANDS = new Set(
  SLASH_COMMANDS.map((c) => c.command.toLowerCase()),
);

const STRUCTURED_OPERAND_COMMANDS = new Set<string>([
  "/agent",
  "/model",
  "/team",
  "/compact",
  "/memory",
  "/skills",
  "/plugins",
  "/hooks",
  "/mcp",
]);

export function parseSlashInput(raw: string): { command: string; args: string } | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith("/")) {
    const match = /^(\/[a-zA-Z0-9_-]+)(?:\s+([\s\S]*))?$/.exec(trimmed);
    if (!match) return null;
    return {
      command: match[1].toLowerCase(),
      args: (match[2] ?? "").trim(),
    };
  }
  const tokenRe = /(?:^|\s)(\/[a-zA-Z0-9_-]+)(?=\s|$)/g;
  let match: RegExpExecArray | null;
  while ((match = tokenRe.exec(trimmed)) !== null) {
    const cmd = match[1].toLowerCase();
    if (!INLINE_KNOWN_COMMANDS.has(cmd)) continue;
    const before = trimmed.slice(0, match.index).trim();
    const after = trimmed.slice(match.index + match[0].length).trim();
    const keepAfterOnly =
      STRUCTURED_OPERAND_COMMANDS.has(cmd) ||
      (cmd === "/goal" && /^(?:stop|cancel|off)\b/i.test(after));
    const args = keepAfterOnly ? after : [before, after].filter(Boolean).join(" ").trim();
    return { command: cmd, args };
  }
  return null;
}

export type SpecialistAgentName =
  | "file-picker"
  | "explorer"
  | "implementer"
  | "verifier"
  | "reviewer";

export const SPECIALIST_AGENTS: readonly SpecialistAgentName[] = [
  "file-picker",
  "explorer",
  "implementer",
  "verifier",
  "reviewer",
] as const;

export interface ResolvedLocalSlashPrompt {
  prompt: string;
  accessModeOverride?: "read_only";
  toastMessage?: string;
  error?: string;
}

function buildFilePickerPrompt(query: string): string {
  const target = query.trim();
  return [
    "[SPECIALIST: FILE-PICKER — FAST READ-ONLY PASS]",
    "You are acting as the `file-picker` specialist. Do NOT edit any files or run mutating commands.",
    "Perform a fast, read-only pass over the workspace to locate and rank the top relevant files (with line ranges or brief one-line reasons for each) so coding can start immediately with the exact right context.",
    target ? `\nQuery:\n${target}` : "\nQuery:\nIdentify the key entry points and core files in this workspace.",
  ].join("\n");
}

function buildReviewPrompt(focus: string): string {
  const target = focus.trim();
  return [
    "[CODE REVIEW — READ-ONLY]",
    "Inspect the current git diff and uncommitted changes in this workspace without modifying any files.",
    "Audit specifically for:",
    "1. Logic bugs, regressions, and unhandled edge cases",
    "2. Security vulnerabilities, unsafe assumptions, or error-handling gaps",
    "3. Missing or weak test coverage",
    "Report concrete findings with exact file paths, line references, severity, and suggested fixes. Do not edit files.",
    target ? `\nReview Focus:\n${target}` : "",
  ]
    .filter(Boolean)
    .join("\n");
}

function buildInterviewPrompt(topic: string): string {
  const target = topic.trim();
  return [
    "[INTERVIEW MODE — CLARIFY BEFORE PLANNING OR EDITING]",
    "Before proposing a plan or editing any files, conduct a brief, structured requirements interview:",
    "- Ask 3 to 5 focused clarifying questions total, ONE step at a time (start with your single most important question now, wait for my answer, then ask the next).",
    "- Keep each question concise with concrete options or a recommended default when helpful.",
    "- Do NOT propose an implementation plan or modify any files until the clarifying questions are answered.",
    target ? `\nTopic:\n${target}` : "\nTopic:\nClarify the goal, constraints, and acceptance criteria for the task I am about to describe.",
  ].join("\n");
}

function buildSpecialistPrompt(
  name: SpecialistAgentName,
  task: string,
): ResolvedLocalSlashPrompt {
  const trimmedTask = task.trim();
  if (name === "file-picker") {
    return {
      prompt: buildFilePickerPrompt(trimmedTask),
      accessModeOverride: "read_only",
      toastMessage: "Running file-picker specialist (read-only)",
    };
  }
  if (name === "reviewer") {
    return {
      prompt: buildReviewPrompt(trimmedTask),
      accessModeOverride: "read_only",
      toastMessage: "Running reviewer specialist (read-only)",
    };
  }
  if (name === "explorer") {
    return {
      prompt: [
        "[SPECIALIST: EXPLORER — READ-ONLY]",
        "You are acting as the `explorer` specialist. Do NOT edit files.",
        "Trace the relevant architecture, symbols, data flow, and call sites concisely, citing exact file paths and line numbers.",
        trimmedTask ? `\nTask:\n${trimmedTask}` : "\nTask:\nMap the high-level architecture and key modules of this workspace.",
      ].join("\n"),
      accessModeOverride: "read_only",
      toastMessage: "Running explorer specialist (read-only)",
    };
  }
  if (name === "verifier") {
    return {
      prompt: [
        "[SPECIALIST: VERIFIER — READ-ONLY]",
        "You are acting as the `verifier` specialist. Do NOT edit source files.",
        "Inspect current changes, run relevant build/lint/test verification checks, and report concrete pass/fail results with exact errors if any.",
        trimmedTask ? `\nVerification Scope:\n${trimmedTask}` : "\nVerification Scope:\nVerify current workspace changes, lints, builds, and tests.",
      ].join("\n"),
      accessModeOverride: "read_only",
      toastMessage: "Running verifier specialist (read-only)",
    };
  }
  return {
    prompt: [
      "[SPECIALIST: IMPLEMENTER]",
      "You are acting as the `implementer` specialist.",
      "Make focused, minimal, well-tested changes adhering strictly to repository coding standards and verify your changes before finishing.",
      trimmedTask ? `\nTask:\n${trimmedTask}` : "\nTask:\nImplement the requested changes cleanly and verify them.",
    ].join("\n"),
    toastMessage: "Running implementer specialist",
  };
}

const LEGACY_CHATVIEW_REVIEW_RE =
  /^Review the recent git changes in this workspace(?:\s+focusing on\s+([\s\S]+?))?\s+and report any bugs, regressions, or edge cases\.$/;

export function resolveLocalSlashPrompt(raw: string): ResolvedLocalSlashPrompt | null {
  const trimmed = raw.trim();
  const legacyReviewMatch = LEGACY_CHATVIEW_REVIEW_RE.exec(trimmed);
  if (legacyReviewMatch) {
    return {
      prompt: buildReviewPrompt(legacyReviewMatch[1] ?? ""),
      accessModeOverride: "read_only",
      toastMessage: "Starting read-only code review",
    };
  }

  const parsed = parseSlashInput(trimmed);
  if (!parsed) return null;

  if (parsed.command === "/interview") {
    return {
      prompt: buildInterviewPrompt(parsed.args),
      accessModeOverride: "read_only",
      toastMessage: "Starting clarifying interview",
    };
  }

  if (parsed.command === "/review") {
    return {
      prompt: buildReviewPrompt(parsed.args),
      accessModeOverride: "read_only",
      toastMessage: "Starting read-only code review",
    };
  }

  if (parsed.command === "/file-picker") {
    if (!parsed.args) {
      return {
        prompt: "",
        error: "Usage: /file-picker <query> — describe what files you want to locate.",
      };
    }
    return {
      prompt: buildFilePickerPrompt(parsed.args),
      accessModeOverride: "read_only",
      toastMessage: "Running file-picker specialist (read-only)",
    };
  }

  if (parsed.command === "/agent") {
    if (!parsed.args) {
      return {
        prompt: "",
        error: `Usage: /agent <name> [task] — specialists: ${SPECIALIST_AGENTS.join(", ")}`,
      };
    }
    const match = /^([a-zA-Z0-9_-]+)(?:\s+([\s\S]*))?$/.exec(parsed.args);
    const rawName = (match?.[1] ?? "").toLowerCase();
    const task = (match?.[2] ?? "").trim();
    if (!SPECIALIST_AGENTS.includes(rawName as SpecialistAgentName)) {
      return {
        prompt: "",
        error: `Unknown specialist "${rawName}". Available: ${SPECIALIST_AGENTS.join(", ")}`,
      };
    }
    return buildSpecialistPrompt(rawName as SpecialistAgentName, task);
  }

  return null;
}
