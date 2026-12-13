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
    usage: "/swarm <goal>",
    description: "Dispatch a multi-agent swarm run on the session board",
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
    command: "/review",
    usage: "/review [target]",
    description: "Run a code review on recent changes or a target file",
    scope: "anthropic",
    takesArgs: true,
    handler: "forward",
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
    command: "/review",
    usage: "/review [target]",
    description: "Review changes with Codex",
    scope: "open_ai",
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

export function parseSlashInput(raw: string): { command: string; args: string } | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith("/")) return null;
  const match = /^(\/[a-zA-Z0-9_-]+)(?:\s+([\s\S]*))?$/.exec(trimmed);
  if (!match) return null;
  return {
    command: match[1].toLowerCase(),
    args: (match[2] ?? "").trim(),
  };
}
