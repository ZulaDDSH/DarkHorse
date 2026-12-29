export const CONTEXT_WINDOW_STORAGE_KEY = "darkhorse.model.contextWindows.v1";

export type ContextWindowPrefs = Record<string, number>;

const TURN_METHODS = new Set(["turn/start", "goal/start"]);

function isWindow(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}

export function parseContextWindowPrefs(raw: string | null): ContextWindowPrefs {
  try {
    const parsed: unknown = JSON.parse(raw ?? "{}");
    if (!parsed || typeof parsed !== "object") return {};
    return Object.fromEntries(
      Object.entries(parsed).filter((entry): entry is [string, number] => isWindow(entry[1])),
    );
  } catch {
    return {};
  }
}

export function loadContextWindowPrefs(): ContextWindowPrefs {
  try {
    return parseContextWindowPrefs(window.localStorage.getItem(CONTEXT_WINDOW_STORAGE_KEY));
  } catch {
    return {};
  }
}

export function savedContextWindow(model?: string | null): number | null {
  return loadContextWindowPrefs()[(model ?? "").trim()] ?? null;
}

export function withModelWindow(
  prefs: ContextWindowPrefs,
  model: string,
  tokens: number | null,
): ContextWindowPrefs {
  const key = model.trim();
  if (!key) return prefs;
  const next = { ...prefs };
  if (isWindow(tokens)) next[key] = tokens;
  else delete next[key];
  return next;
}

export function saveContextWindowPrefs(prefs: ContextWindowPrefs): void {
  try {
    window.localStorage.setItem(CONTEXT_WINDOW_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    void 0;
  }
}

/** `0` clears a window the thread was given for an earlier model. */
export function withContextWindow(
  method: string,
  params: Record<string, unknown> | null,
  prefs: ContextWindowPrefs,
): Record<string, unknown> | null {
  if (!params || !TURN_METHODS.has(method) || typeof params.model !== "string") return params;
  return { ...params, context_window: prefs[params.model.trim()] ?? 0 };
}
