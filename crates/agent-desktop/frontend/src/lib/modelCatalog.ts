export interface ConnectorCatalogEntry {
  provider:
    | { kind: "anthropic" }
    | { kind: "open_ai" }
    | { kind: "open_ai_compatible" }
    | { kind: "custom"; name: string }
    | { kind: string; name?: string };
  connected: boolean;
  model?: string | null;
  available_models?: string[];
}

const OPAQUE_DIGEST_RE = /^m-[0-9a-f]{6,}$/i;

export function isOpaqueModelDigest(model: string): boolean {
  return OPAQUE_DIGEST_RE.test(model.trim());
}

export function connectorProviderKey(connector: ConnectorCatalogEntry): string {
  return connector.provider.kind === "custom"
    ? `custom:${(connector.provider.name ?? "").trim().toLowerCase()}`
    : connector.provider.kind;
}

export function fallbackModelsForConnector(key: string): string[] {
  switch (key) {
    case "anthropic":
      return ["claude-opus-4-6", "claude-sonnet-4-6", "claude-haiku-4-5"];
    case "open_ai":
    case "openai":
      return ["gpt-5.3-codex", "gpt-5", "gpt-4.1", "gpt-4o"];
    case "custom:freebuff":
      return ["freebuff/default"];
    case "custom:opencode":
      return ["opencode/big-pickle"];
    case "custom:deepseek":
      return ["deepseek-chat", "deepseek-reasoner"];
    case "custom:gemini":
    case "custom:google":
      return ["gemini-3.5-flash-lite", "gemini-3.5-flash", "gemini-3.5-pro"];
    case "custom:xai":
    case "custom:grok":
      return ["grok-3", "grok-3-mini"];
    case "custom:openrouter":
      return ["openrouter/auto"];
    case "custom:meta":
    case "custom:llama":
      return ["Llama-4-Maverick-17B-128E-Instruct-FP8"];
    default:
      return [];
  }
}

export function buildLiveModelsByProvider(
  connectors: ConnectorCatalogEntry[],
): Record<string, string[]> {
  const map: Record<string, string[]> = {};
  for (const connector of connectors) {
    if (!connector.connected) continue;
    const key = connectorProviderKey(connector);
    const isOpencode = key === "custom:opencode";
    const isFreebuff = key === "custom:freebuff";
    const normalize = (raw: string): string => {
      const trimmed = raw.trim();
      const lower = trimmed.toLowerCase();
      if (isOpencode && !lower.startsWith("opencode/") && !lower.startsWith("opencode-go/")) {
        return `opencode/${trimmed}`;
      }
      if (isFreebuff && !lower.startsWith("freebuff/")) {
        return `freebuff/${trimmed}`;
      }
      return trimmed;
    };
    const liveModels = (connector.available_models ?? [])
      .map((m) => m?.trim())
      .filter((m): m is string => Boolean(m && !isOpaqueModelDigest(m)))
      .map(normalize);
    const list = [...liveModels];
    if (list.length === 0) {
      const current = connector.model?.trim();
      if (current && !isOpaqueModelDigest(current)) {
        list.push(normalize(current));
      }
    }
    map[key] = Array.from(new Set(list));
  }
  return map;
}

export function mergeProviderModelsCache(
  prev: Record<string, string[]>,
  liveModelsByProvider: Record<string, string[]>,
): { next: Record<string, string[]>; changed: boolean } {
  let changed = false;
  const next: Record<string, string[]> = { ...prev };
  for (const [key, live] of Object.entries(liveModelsByProvider)) {
    if (live.length === 0) continue;
    const existing = prev[key] ?? [];
    if (live.length !== existing.length || live.some((m, i) => m !== existing[i])) {
      next[key] = live;
      changed = true;
    }
  }
  return { next: changed ? next : prev, changed };
}

export function resolveAvailableModels(
  connectors: ConnectorCatalogEntry[],
  liveModelsByProvider: Record<string, string[]>,
  providerModelsCache: Record<string, string[]>,
): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const connector of connectors) {
    if (!connector.connected) continue;
    const key = connectorProviderKey(connector);
    const live = liveModelsByProvider[key] ?? [];
    const cached = (providerModelsCache[key] ?? []).filter((m) => !isOpaqueModelDigest(m));
    const merged =
      live.length > 0
        ? live
        : cached.length > 0
          ? cached
          : fallbackModelsForConnector(key);
    for (const trimmed of merged) {
      if (!seen.has(trimmed)) {
        seen.add(trimmed);
        out.push(trimmed);
      }
    }
  }
  return out;
}
