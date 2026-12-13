import type { AuthMode, ConnectorStatus, ProviderKind } from "../../lib/types";

export const DEFAULT_PROVIDERS: ConnectorStatus[] = [
  { provider: { kind: "anthropic" }, auth_mode: "o_auth", connected: false },
  { provider: { kind: "open_ai" }, auth_mode: "api_key", connected: false },
  { provider: { kind: "open_ai_compatible" }, auth_mode: "api_key", connected: false },
  { provider: { kind: "custom", name: "github" }, auth_mode: "cli", connected: false },
];

export function providerKey(p: ProviderKind): string {
  return p.kind === "custom" ? `custom:${p.name}` : p.kind;
}

export function providerName(provider: ProviderKind): string {
  switch (provider.kind) {
    case "anthropic":
      return "Anthropic";
    case "open_ai":
      return "OpenAI";
    case "open_ai_compatible":
      return "OpenAI-Compatible";
    case "custom":
      return provider.name === "github" ? "GitHub" : provider.name || "Custom";
  }
}

export function defaultCliBinary(provider: ProviderKind): string {
  switch (provider.kind) {
    case "anthropic":
      return "claude";
    case "open_ai":
      return "codex";
    case "custom":
      return "gh";
    default:
      return "ollama";
  }
}

export function authModeLabel(mode: AuthMode): string {
  switch (mode) {
    case "o_auth":
      return "OAuth 2.0";
    case "api_key":
      return "API Key";
    case "cli":
      return "CLI Tool";
  }
}

export function mergeConnectors(connectors: ConnectorStatus[]): ConnectorStatus[] {
  const byKey = new Map<string, ConnectorStatus>();
  for (const def of DEFAULT_PROVIDERS) {
    byKey.set(providerKey(def.provider), def);
  }
  for (const live of connectors) {
    byKey.set(providerKey(live.provider), live);
  }
  return Array.from(byKey.values());
}
