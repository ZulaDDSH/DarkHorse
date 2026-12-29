export const MIN_COMPACT_TOKENS = 8_000;

export function modelMaxContextTokens(model?: string | null): number {
  const lower = (model ?? "").trim().toLowerCase();
  if (!lower) return 200_000;
  if (lower.includes("subq-savant")) return 4_194_304;
  if (
    lower.includes("gpt-4.1") ||
    lower.includes("gemini") ||
    lower.includes("llama-4") ||
    lower.includes("hy4") ||
    lower.includes("muse-ember") ||
    lower.includes("muse-spark") ||
    lower.includes("nemotron-3.5-super") ||
    lower.includes("tidepool") ||
    lower.includes("deepseek-v4") ||
    lower.includes("deepseek v4") ||
    lower.includes("sonnet-4") ||
    lower.includes("sonnet 4") ||
    lower.includes("opus-4") ||
    lower.includes("opus 4") ||
    lower.includes("claude-4") ||
    ((lower.includes("claude") || lower.includes("sonnet") || lower.includes("opus")) &&
      lower.includes("1m"))
  ) {
    return 1_000_000;
  }
  if (lower.includes("gpt-5") || lower.includes("codex")) return 272_000;
  if (
    lower.includes("flint") ||
    lower.includes("iceman") ||
    lower.includes("nemotron-3.5-lightning") ||
    lower.includes("qwen") ||
    lower.includes("kimi") ||
    lower.includes("minimax") ||
    lower.includes("glm-") ||
    lower.includes("grok")
  ) {
    return 262_144;
  }
  if (
    lower.includes("claude") ||
    lower.includes("sonnet") ||
    lower.includes("opus") ||
    lower.includes("haiku") ||
    lower.includes("o1") ||
    lower.includes("o3") ||
    lower.includes("o4") ||
    lower.includes("big-pickle") ||
    lower.includes("deepseek") ||
    lower.includes("mimo") ||
    lower.includes("beam") ||
    lower.includes("longcat")
  ) {
    return 200_000;
  }
  if (lower.includes("gpt-4o") || lower.includes("gpt-4-") || lower.includes("llama")) return 128_000;
  return 200_000;
}

export function clampCompactTokens(
  model?: string | null,
  requested?: number | null,
  contextWindow?: number | null,
): number {
  const maxCtx =
    contextWindow != null && contextWindow > 0 ? contextWindow : modelMaxContextTokens(model);
  const fallback = Math.floor((maxCtx * 4) / 5);
  const floor = Math.min(MIN_COMPACT_TOKENS, fallback);
  const raw =
    requested != null && Number.isFinite(requested) && requested > 0
      ? Math.round(requested)
      : fallback;
  return Math.max(floor, Math.min(maxCtx, raw));
}

export function formatTokenCount(tokens: number): string {
  if (!Number.isFinite(tokens) || tokens <= 0) return "0";
  if (tokens >= 1_000_000) {
    const m = tokens / 1_000_000;
    return `${m >= 10 ? Math.round(m) : m.toFixed(1).replace(/\.0$/, "")}M`;
  }
  if (tokens >= 1_000) {
    const k = tokens / 1_000;
    return `${k >= 100 ? Math.round(k) : k.toFixed(1).replace(/\.0$/, "")}k`;
  }
  return String(Math.round(tokens));
}
