export const PROVIDER_ORDER = [
  "Claude",
  "Freebuff",
  "OpenAI",
  "OpenCode",
  "DeepSeek",
  "Gemini",
  "Meta",
  "xAI",
  "OpenRouter",
  "Endpoint",
] as const;

export function providerForModel(model: string): string {
  const m = model.trim().toLowerCase();
  if (m.startsWith("opencode/") || m.startsWith("opencode-go/") || m.includes("opencode")) {
    return "OpenCode";
  }
  if (
    m.startsWith("freebuff") ||
    m.includes("freebuff") ||
    m.includes("flint") ||
    m.includes("codebuff") ||
    m.includes("fbc/") ||
    m.includes("deepseek-v4") ||
    m.includes("deepseek v4")
  ) {
    return "Freebuff";
  }
  if (m.startsWith("openrouter/")) {
    return "OpenRouter";
  }
  if (m.startsWith("deepseek")) {
    return "DeepSeek";
  }
  if (m.startsWith("gemini")) {
    return "Gemini";
  }
  if (m.startsWith("llama") || m.startsWith("meta")) {
    return "Meta";
  }
  if (m.startsWith("grok") || m.startsWith("xai")) {
    return "xAI";
  }
  if (m.startsWith("claude") || m.includes("anthropic")) {
    return "Claude";
  }
  if (
    m.startsWith("gpt") ||
    m.startsWith("o1") ||
    m.startsWith("o3") ||
    m.startsWith("o4") ||
    m.includes("codex") ||
    m.includes("openai") ||
    m.includes("open-ai")
  ) {
    return "OpenAI";
  }
  return "Endpoint";
}

export function shortModelName(model: string): string {
  const trimmed = model.trim();
  if (!trimmed) return "Select model";
  if (/^m-[0-9a-f]{6,}$/i.test(trimmed)) return trimmed;
  const lastSegment = trimmed.includes("/") ? trimmed.split("/").pop() ?? trimmed : trimmed;
  const withoutDate = lastSegment
    .replace(/[-_](?:19|20)\d{2}[-_]\d{2}[-_]\d{2}$/, "")
    .replace(/[-_]\d{8}$/, "")
    .replace(/[-_]latest$/i, "");
  const words = withoutDate
    .replace(/[-_]+/g, " ")
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((word) => {
      const lower = word.toLowerCase();
      if (lower === "gpt") return "GPT";
      if (lower === "claude") return "Claude";
      if (lower === "openai") return "OpenAI";
      if (lower === "deepseek") return "DeepSeek";
      if (/^\d+$/.test(word)) return word;
      return lower.charAt(0).toUpperCase() + lower.slice(1);
    });
  const joined = words.join(" ").replace(/ (\d) (\d)$/, " $1.$2");
  return joined || trimmed;
}

export function filterModelsForTab(
  visibleModels: readonly string[],
  activeTab: string,
  query: string,
  favoriteVisibleModels: readonly string[],
  pinnedFavSnapshot: readonly string[],
): string[] {
  let base: string[];
  if (activeTab === "Favorites") {
    const merged = new Set<string>(favoriteVisibleModels);
    for (const m of pinnedFavSnapshot) {
      if (visibleModels.includes(m)) merged.add(m);
    }
    base = visibleModels.filter((m) => merged.has(m));
  } else if (activeTab === "All") {
    base = [...visibleModels];
  } else {
    base = visibleModels.filter((m) => providerForModel(m) === activeTab);
  }

  const needle = query.trim().toLowerCase();
  if (!needle) return base;
  return base.filter((m) => {
    const provider = providerForModel(m);
    return (
      m.toLowerCase().includes(needle) ||
      provider.toLowerCase().includes(needle) ||
      shortModelName(m).toLowerCase().includes(needle)
    );
  });
}
