import type { ConnectorStatus, ThreadView } from "../../lib/types";

export function deriveThreadTitle(thread: ThreadView): string {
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
    return line.length > 44 ? `${line.slice(0, 44)}…` : line;
  }
  return "Untitled";
}

export interface ThreadTreeEntry<T> {
  item: T;
  id: string;
  parentId: string | null;
  depth: number;
}

export function flattenThreadTree<T>(
  items: T[],
  getId: (item: T) => string,
  getParentId: (item: T) => string | null | undefined,
  enableTree: boolean,
): ThreadTreeEntry<T>[] {
  if (!enableTree) {
    return items.map((item) => ({
      item,
      id: getId(item),
      parentId: getParentId(item) ?? null,
      depth: 0,
    }));
  }
  const byId = new Map<string, T>();
  for (const item of items) {
    byId.set(getId(item), item);
  }
  const childrenMap = new Map<string, T[]>();
  const roots: T[] = [];
  for (const item of items) {
    const id = getId(item);
    const parentId = getParentId(item) ?? null;
    if (parentId && parentId !== id && byId.has(parentId)) {
      const list = childrenMap.get(parentId) ?? [];
      list.push(item);
      childrenMap.set(parentId, list);
    } else {
      roots.push(item);
    }
  }
  const out: ThreadTreeEntry<T>[] = [];
  const visited = new Set<string>();
  const walk = (item: T, depth: number) => {
    const id = getId(item);
    if (visited.has(id)) return;
    visited.add(id);
    out.push({ item, id, parentId: getParentId(item) ?? null, depth });
    const children = childrenMap.get(id) ?? [];
    for (const child of children) {
      walk(child, Math.min(depth + 1, 4));
    }
  };
  for (const root of roots) {
    walk(root, 0);
  }
  for (const item of items) {
    if (!visited.has(getId(item))) {
      walk(item, 0);
    }
  }
  return out;
}

export function formatRelativeTime(iso: string): string {
  const diffMs = Math.max(0, Date.now() - new Date(iso).getTime());
  const mins = Math.floor(diffMs / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  return `${Math.floor(hrs / 24)}d`;
}

export function primaryAuthSummary(
  connectors: ConnectorStatus[],
  harnessConnected: boolean,
): { badge: string; label: string; subtitle: string } {
  const active = connectors.find((c) => c.connected);
  if (active) {
    const badge =
      active.auth_mode === "o_auth"
        ? "OAuth"
        : active.auth_mode === "api_key"
          ? "API Key"
          : "CLI";
    const provider =
      active.provider.kind === "anthropic"
        ? "Anthropic"
        : active.provider.kind === "open_ai"
          ? "OpenAI"
          : active.provider.kind === "open_ai_compatible"
            ? "OpenAI-Compat"
            : active.provider.name || "Custom";
    return {
      badge,
      label: active.account_label || provider,
      subtitle: active.model ? `${provider} · ${active.model}` : `${provider} connected`,
    };
  }
  return {
    badge: harnessConnected ? "Setup" : "Offline",
    label: "DarkHorse",
    subtitle: harnessConnected ? "Connect a provider" : "Harness offline",
  };
}
