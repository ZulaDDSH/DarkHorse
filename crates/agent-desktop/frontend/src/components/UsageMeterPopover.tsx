import { useEffect, useMemo, useRef, useState } from "react";
import { Activity, Clock, Cpu, Gauge, RefreshCw, Sparkles, X } from "lucide-react";
import { budgetStatus } from "../lib/tauri";
import type {
  ConnectorStatus,
  ModelUsageEntry,
  ProviderQuotaSnapshot,
  ThreadView,
} from "../lib/types";

interface UsageMeterPopoverProps {
  connectors: ConnectorStatus[];
  modelUsage: ModelUsageEntry[];
  threads?: ThreadView[];
  onRefresh?: () => Promise<void>;
  onOpenConnectors?: () => void;
}

function providerDisplayName(connector: ConnectorStatus): string {
  switch (connector.provider.kind) {
    case "anthropic":
      return "Anthropic (Claude)";
    case "open_ai":
      return "OpenAI (Codex)";
    case "open_ai_compatible":
      return "OpenAI-Compatible";
    case "custom": {
      const n = connector.provider.name.trim().toLowerCase();
      if (n === "freebuff") return "Freebuff CLI";
      if (n === "opencode") return "OpenCode";
      if (n === "github" || n === "github-mcp") return "GitHub";
      if (n === "deepseek") return "DeepSeek";
      if (n === "meta") return "Meta (Llama)";
      if (n === "gemini") return "Google Gemini";
      if (n === "xai") return "xAI (Grok)";
      if (n === "openrouter") return "OpenRouter";
      return connector.provider.name;
    }
  }
}

function formatCompactTokens(tokens: number): string {
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(2)}M`;
  if (tokens >= 1_000) return `${(tokens / 1_000).toFixed(1)}k`;
  return String(tokens);
}

function formatCost(microUsd: number): string {
  if (microUsd <= 0) return "$0.00";
  const usd = microUsd / 1_000_000;
  if (usd < 0.01) return `$${usd.toFixed(4)}`;
  return `$${usd.toFixed(2)}`;
}

function parseRatioFromLabel(raw?: string | null): number | null {
  if (!raw?.trim()) return null;
  const s = raw.trim();
  const pctOf100 = /(\d+(?:\.\d+)?)\s*%\s*\/\s*100\s*%/i.exec(s);
  if (pctOf100) {
    return Math.min(100, Math.max(0, Math.round(Number(pctOf100[1]))));
  }
  const frac = /(\d+(?:,\d+)*(?:\.\d+)?)\s*\/\s*(\d+(?:,\d+)*(?:\.\d+)?)/.exec(s);
  if (frac) {
    const num = Number(frac[1].replace(/,/g, ""));
    const den = Number(frac[2].replace(/,/g, ""));
    if (den > 0 && Number.isFinite(num)) {
      return Math.min(100, Math.max(0, Math.round((num / den) * 100)));
    }
  }
  const pctLeft = /(\d+(?:\.\d+)?)\s*%/i.exec(s);
  if (pctLeft) {
    return Math.min(100, Math.max(0, Math.round(Number(pctLeft[1]))));
  }
  return null;
}

function parseGitHubGraphQlQuota(
  summary?: string | null,
): { remaining: number; limit: number; pct: number } | null {
  if (!summary?.trim()) return null;
  const match = /graphql[:\s]+(\d+(?:,\d+)*)\s*\/\s*(\d+(?:,\d+)*)/i.exec(summary);
  if (!match) return null;
  const remaining = Number(match[1].replace(/,/g, ""));
  const limit = Number(match[2].replace(/,/g, ""));
  if (!Number.isFinite(remaining) || !Number.isFinite(limit) || limit <= 0) return null;
  const pct = Math.min(100, Math.max(0, Math.round((remaining / limit) * 100)));
  return { remaining, limit, pct };
}

function quotaToneClasses(pct: number): { bar: string; text: string } {
  if (pct >= 50) {
    return { bar: "bg-emerald-400", text: "text-emerald-300" };
  }
  if (pct >= 20) {
    return { bar: "bg-amber-400", text: "text-amber-300" };
  }
  return { bar: "bg-rose-400", text: "text-rose-300" };
}

interface QuotaBarItem {
  id: string;
  label: string;
  pct: number | null;
  metaRight?: string | null;
}

function extractProviderQuotaBars(conn: ConnectorStatus): QuotaBarItem[] {
  const usage = conn.usage;
  if (!usage) return [];

  const bars: QuotaBarItem[] = [];
  const resetStr = formatResetShort(usage.daily_reset_at);
  const isGitHub =
    conn.provider.kind === "custom" &&
    (conn.provider.name.trim().toLowerCase() === "github" ||
      conn.provider.name.trim().toLowerCase() === "github-mcp");

  if (usage.daily_left_label?.trim()) {
    const dailyLeft = parseHoursFromLabel(usage.daily_left_label);
    const labelRatioPct = parseRatioFromLabel(usage.daily_left_label);
    const dailyPct =
      labelRatioPct !== null
        ? labelRatioPct
        : dailyLeft !== null && usage.daily_limit_hours != null && usage.daily_limit_hours > 0
          ? Math.min(100, Math.max(0, Math.round((dailyLeft / usage.daily_limit_hours) * 100)))
          : null;

    const label =
      usage.daily_limit_hours != null
        ? `Daily: ${usage.daily_left_label} / ${usage.daily_limit_hours}h left`
        : isGitHub && !usage.daily_left_label.toLowerCase().includes("rest")
          ? `REST: ${usage.daily_left_label}`
          : usage.daily_left_label;

    bars.push({
      id: "daily",
      label,
      pct: dailyPct,
      metaRight: resetStr ? `Resets ${resetStr}` : null,
    });
  }

  if (usage.monthly_left_hours != null) {
    const isPercentWeekly =
      (conn.provider.kind === "anthropic" && usage.monthly_limit_hours === 100) ||
      (usage.monthly_limit_hours === 100 &&
        (usage.summary_text?.toLowerCase().includes("7d") ||
          usage.summary_text?.toLowerCase().includes("7-day") ||
          usage.summary_text?.toLowerCase().includes("week")));

    const monthlyPct =
      usage.monthly_limit_hours != null && usage.monthly_limit_hours > 0
        ? Math.min(
            100,
            Math.max(0, Math.round((usage.monthly_left_hours / usage.monthly_limit_hours) * 100)),
          )
        : isPercentWeekly
          ? Math.min(100, Math.max(0, Math.round(usage.monthly_left_hours)))
          : null;

    const label = isPercentWeekly
      ? `7d window: ${usage.monthly_left_hours}% left`
      : `Monthly: ${usage.monthly_left_hours}h${
          usage.monthly_limit_hours != null ? ` / ${usage.monthly_limit_hours}h` : ""
        } left`;

    const activeSessionsText =
      usage.active_sessions != null && usage.active_sessions > 0
        ? `${usage.active_sessions} active`
        : !usage.daily_left_label && resetStr
          ? `Resets ${resetStr}`
          : null;

    bars.push({
      id: "monthly",
      label,
      pct: monthlyPct,
      metaRight: activeSessionsText,
    });
  }

  if (isGitHub) {
    const gql = parseGitHubGraphQlQuota(usage.summary_text);
    if (gql) {
      bars.push({
        id: "github-graphql",
        label: `GraphQL: ${gql.remaining.toLocaleString()} / ${gql.limit.toLocaleString()}`,
        pct: gql.pct,
        metaRight: null,
      });
    }
  }

  return bars;
}

function parseHoursFromLabel(raw?: string | null): number | null {
  if (!raw?.trim()) return null;
  const s = raw.trim();
  const hhmm = /^(\d+):(\d{1,2})$/.exec(s);
  if (hhmm) {
    return Number(hhmm[1]) + Number(hhmm[2]) / 60;
  }
  const hMatch = /(\d+(?:\.\d+)?)\s*h/i.exec(s);
  const mMatch = /(\d+(?:\.\d+)?)\s*m/i.exec(s);
  if (hMatch || mMatch) {
    return (hMatch ? Number(hMatch[1]) : 0) + (mMatch ? Number(mMatch[1]) / 60 : 0);
  }
  const plain = Number(s);
  return Number.isFinite(plain) ? plain : null;
}

function formatResetShort(iso?: string | null): string | null {
  if (!iso) return null;
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return null;
  return parsed.toLocaleString(undefined, {
    weekday: "short",
    hour: "numeric",
    minute: "2-digit",
  });
}

interface ActiveModelRow {
  model: string;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  requests: number;
  costMicroUsd: number;
}

export function UsageMeterPopover({
  connectors,
  modelUsage,
  threads = [],
  onRefresh,
  onOpenConnectors,
}: UsageMeterPopoverProps) {
  const [open, setOpen] = useState(false);
  const [dailyQuotas, setDailyQuotas] = useState<ProviderQuotaSnapshot[]>([]);
  useEffect(() => {
    if (!open) return;
    void budgetStatus().then(setDailyQuotas).catch(() => {});
  }, [open]);
  const [refreshing, setRefreshing] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const connectedProviders = useMemo(
    () => connectors.filter((c) => c.connected),
    [connectors],
  );

  const { liveQuotaProviders, tokenTrackedProviders } = useMemo(() => {
    const live: Array<{ conn: ConnectorStatus; bars: QuotaBarItem[] }> = [];
    const tracked: ConnectorStatus[] = [];
    for (const conn of connectedProviders) {
      const bars = extractProviderQuotaBars(conn);
      if (bars.length > 0) {
        live.push({ conn, bars });
      } else {
        tracked.push(conn);
      }
    }
    return { liveQuotaProviders: live, tokenTrackedProviders: tracked };
  }, [connectedProviders]);

  const activeModels = useMemo<ActiveModelRow[]>(() => {
    const map = new Map<string, ActiveModelRow>();

    for (const u of modelUsage) {
      const total = u.input_tokens + u.output_tokens;
      if (total === 0 && u.requests === 0) continue;
      map.set(u.model, {
        model: u.model,
        inputTokens: u.input_tokens,
        outputTokens: u.output_tokens,
        cachedTokens: u.cached_input_tokens,
        requests: u.requests,
        costMicroUsd: u.cost_micro_usd,
      });
    }

    if (map.size === 0) {
      for (const th of threads) {
        const tel = th.telemetry;
        if (!tel) continue;
        const total = (tel.input_tokens ?? 0) + (tel.output_tokens ?? 0);
        if (total === 0) continue;
        const modelKey = th.active_model?.trim() || "Session Model";
        const existing = map.get(modelKey) ?? {
          model: modelKey,
          inputTokens: 0,
          outputTokens: 0,
          cachedTokens: 0,
          requests: 0,
          costMicroUsd: 0,
        };
        existing.inputTokens += tel.input_tokens ?? 0;
        existing.outputTokens += tel.output_tokens ?? 0;
        existing.cachedTokens += tel.cached_input_tokens ?? 0;
        existing.requests += th.summary.turn_count ?? 1;
        existing.costMicroUsd += tel.cost_micro_usd ?? 0;
        map.set(modelKey, existing);
      }
    }

    return Array.from(map.values()).sort(
      (a, b) => b.inputTokens + b.outputTokens - (a.inputTokens + a.outputTokens),
    );
  }, [modelUsage, threads]);

  const totals = useMemo(() => {
    let input = 0;
    let output = 0;
    let cached = 0;
    let cost = 0;
    let requests = 0;
    for (const row of activeModels) {
      input += row.inputTokens;
      output += row.outputTokens;
      cached += row.cachedTokens;
      cost += row.costMicroUsd;
      requests += row.requests;
    }
    const total = input + output;
    const cachePct = input > 0 ? Math.round((cached / input) * 100) : 0;
    return { input, output, total, cachePct, cost, requests };
  }, [activeModels]);

  const maxRowTokens = useMemo(
    () => Math.max(1, ...activeModels.map((r) => r.inputTokens + r.outputTokens)),
    [activeModels],
  );

  const handleRefresh = async () => {
    if (!onRefresh || refreshing) return;
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        onClick={() => setOpen((prev) => !prev)}
        aria-label="Usage meter for all connected providers"
        aria-expanded={open}
        title={
          totals.total > 0
            ? `Usage: ${formatCompactTokens(totals.total)} tok (${formatCost(totals.cost)}) · ${connectedProviders.length} connected`
            : `Usage Meter · ${connectedProviders.length} connected provider(s)`
        }
        className={`relative inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border transition ${
          open
            ? "border-indigo-400/50 bg-[#262A32] text-indigo-300"
            : "border-transparent text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
        }`}
      >
        <Gauge className="h-4 w-4" />
        {(totals.total > 0 || connectedProviders.length > 0) && (
          <span
            className={`absolute right-1 top-1 h-1.5 w-1.5 rounded-full ${
              totals.total > 0 ? "bg-emerald-400" : "bg-sky-400"
            }`}
          />
        )}
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Usage Meter"
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className="fixed bottom-12 left-3 z-50 flex max-h-[78vh] w-[420px] max-w-[92vw] flex-col overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl"
        >
          <div className="flex items-center justify-between gap-2 border-b border-[#2D313A] px-3.5 py-2.5">
            <div className="flex items-center gap-2">
              <Gauge className="h-4 w-4 text-emerald-400" />
              <div>
                <div className="text-[12.5px] font-semibold text-[#ECEEF2]">Overall Usage</div>
                <div className="text-[10.5px] text-[#9AA2B1]">
                  {connectedProviders.length} connected provider
                  {connectedProviders.length === 1 ? "" : "s"}
                  {totals.requests > 0 ? ` · ${totals.requests} calls` : ""}
                </div>
              </div>
            </div>
            <div className="flex items-center gap-1">
              {onRefresh && (
                <button
                  type="button"
                  disabled={refreshing}
                  onClick={() => void handleRefresh()}
                  title="Refresh live provider quotas & usage"
                  className="rounded-md p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:opacity-50"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
                </button>
              )}
              <button
                type="button"
                onClick={() => setOpen(false)}
                aria-label="Close usage meter"
                className="rounded-md p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div className="flex-1 space-y-3 overflow-y-auto p-3 text-[12px]">
            <div className="grid grid-cols-3 gap-2">
              <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-2">
                <div className="text-[10px] uppercase tracking-wider text-[#687080]">Tokens</div>
                <div className="mt-0.5 font-mono text-[13px] font-semibold text-[#ECEEF2]">
                  {formatCompactTokens(totals.total)}
                </div>
              </div>
              <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-2">
                <div className="text-[10px] uppercase tracking-wider text-[#687080]">Cache Hit</div>
                <div className="mt-0.5 font-mono text-[13px] font-semibold text-sky-300">
                  {totals.input > 0 ? `${totals.cachePct}%` : "—"}
                </div>
              </div>
              <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-2">
                <div className="text-[10px] uppercase tracking-wider text-[#687080]">Est. Cost</div>
                <div className="mt-0.5 font-mono text-[13px] font-semibold text-emerald-300">
                  {formatCost(totals.cost)}
                </div>
              </div>
            </div>

            {connectedProviders.length === 0 ? (
              <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-[11.5px] text-amber-200">
                <div>No providers connected yet.</div>
                {onOpenConnectors && (
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      onOpenConnectors();
                    }}
                    className="mt-2 rounded-md border border-amber-400/40 bg-amber-500/20 px-2.5 py-1 text-[11px] font-semibold text-amber-100 hover:bg-amber-500/30"
                  >
                    Open Connectors
                  </button>
                )}
              </div>
            ) : (
              <div className="space-y-3">
                {liveQuotaProviders.length > 0 && (
                  <div className="space-y-1.5">
                    <div className="flex items-center justify-between text-[10.5px] font-semibold uppercase tracking-wider text-[#9AA2B1]">
                      <span>Live Quotas ({liveQuotaProviders.length})</span>
                      <span className="font-mono text-[9.5px] font-normal normal-case text-[#687080]">
                        Remaining capacity
                      </span>
                    </div>
                    <div className="divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#191B1F]">
                      {liveQuotaProviders.map(({ conn, bars }) => {
                        const pKey =
                          conn.provider.kind === "custom"
                            ? `custom:${conn.provider.name}`
                            : conn.provider.kind;
                        const modelCount = new Set([
                          ...(conn.model ? [conn.model] : []),
                          ...(conn.available_models ?? []),
                        ]).size;

                        return (
                          <div key={pKey} className="space-y-2 px-3 py-2.5">
                            <div className="flex items-center justify-between gap-2">
                              <span className="flex min-w-0 items-center gap-1.5 font-medium text-[#ECEEF2]">
                                <span className="h-2 w-2 shrink-0 rounded-full bg-emerald-400" />
                                <span className="whitespace-nowrap">
                                  {providerDisplayName(conn)}
                                </span>
                                {conn.usage?.plan_status && (
                                  <span className="shrink-0 rounded border border-indigo-400/30 bg-indigo-500/15 px-1.5 py-0.5 text-[9.5px] font-medium leading-none text-indigo-200">
                                    {conn.usage.plan_status}
                                  </span>
                                )}
                              </span>
                              <span className="flex shrink-0 items-center gap-1.5 font-mono text-[10px] text-[#9AA2B1]">
                                {modelCount > 0 && (
                                  <span className="rounded bg-[#262A32] px-1.5 py-0.5">
                                    {modelCount}m
                                  </span>
                                )}
                                <span className="max-w-[115px] truncate">
                                  {conn.account_label || conn.auth_mode}
                                </span>
                              </span>
                            </div>

                            <div className="space-y-2">
                              {bars.map((bar) => {
                                const tone =
                                  bar.pct !== null
                                    ? quotaToneClasses(bar.pct)
                                    : { bar: "bg-sky-400", text: "text-slate-300" };
                                return (
                                  <div key={bar.id} className="space-y-1">
                                    <div className="flex items-center justify-between gap-2 font-mono text-[10.5px]">
                                      <span
                                        className={`inline-flex min-w-0 items-center gap-1 truncate ${tone.text}`}
                                      >
                                        <Clock className="h-3 w-3 shrink-0 opacity-80" />
                                        <span className="truncate">{bar.label}</span>
                                      </span>
                                      <span className="flex shrink-0 items-center gap-2">
                                        {bar.metaRight && (
                                          <span className="text-[10px] text-[#687080]">
                                            {bar.metaRight}
                                          </span>
                                        )}
                                        {bar.pct !== null && (
                                          <span className={`font-semibold ${tone.text}`}>
                                            {bar.pct}%
                                          </span>
                                        )}
                                      </span>
                                    </div>
                                    {bar.pct !== null && (
                                      <div className="h-1.5 overflow-hidden rounded-full bg-[#101218]">
                                        <div
                                          className={`h-full rounded-full transition-all duration-300 ${tone.bar}`}
                                          style={{ width: `${Math.max(2, bar.pct)}%` }}
                                        />
                                      </div>
                                    )}
                                  </div>
                                );
                              })}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}

                {tokenTrackedProviders.length > 0 && (
                  <div className="space-y-1.5">
                    <div className="flex items-center justify-between text-[10.5px] font-semibold uppercase tracking-wider text-[#9AA2B1]">
                      <span>Token-Tracked ({tokenTrackedProviders.length})</span>
                      <span className="font-mono text-[9.5px] font-normal normal-case text-[#687080]">
                        Tracked per turn below
                      </span>
                    </div>
                    <div className="divide-y divide-[#2D313A]/60 rounded-lg border border-[#2D313A] bg-[#191B1F]">
                      {tokenTrackedProviders.map((conn) => {
                        const pKey =
                          conn.provider.kind === "custom"
                            ? `custom:${conn.provider.name}`
                            : conn.provider.kind;
                        const modelCount = new Set([
                          ...(conn.model ? [conn.model] : []),
                          ...(conn.available_models ?? []),
                        ]).size;
                        return (
                          <div key={pKey} className="space-y-0.5 px-3 py-2">
                            <div className="flex items-center justify-between gap-2">
                              <span className="flex min-w-0 items-center gap-1.5 text-[11.5px] font-medium text-[#ECEEF2]">
                                <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-sky-400" />
                                <span className="whitespace-nowrap">
                                  {providerDisplayName(conn)}
                                </span>
                                {conn.usage?.plan_status && (
                                  <span className="shrink-0 rounded border border-indigo-400/30 bg-indigo-500/15 px-1.5 py-0.5 text-[9px] font-medium leading-none text-indigo-200">
                                    {conn.usage.plan_status}
                                  </span>
                                )}
                              </span>
                              <span className="flex shrink-0 items-center gap-1.5 font-mono text-[10px] text-[#9AA2B1]">
                                {modelCount > 0 && (
                                  <span className="rounded bg-[#262A32] px-1.5 py-0.5">
                                    {modelCount} model{modelCount === 1 ? "" : "s"}
                                  </span>
                                )}
                                <span className="max-w-[115px] truncate">
                                  {conn.account_label || conn.auth_mode}
                                </span>
                              </span>
                            </div>
                            {conn.usage?.summary_text && (
                              <div className="pl-3 font-mono text-[10px] text-[#687080]">
                                {conn.usage.summary_text}
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            )}

            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-[10.5px] font-semibold uppercase tracking-wider text-[#9AA2B1]">
                <span className="inline-flex items-center gap-1">
                  <Activity className="h-3 w-3" />
                  Active Usage ({activeModels.length})
                </span>
                <span className="font-mono normal-case text-[#ECEEF2]">
                  {formatCompactTokens(totals.input)} in · {formatCompactTokens(totals.output)} out
                </span>
              </div>

              {activeModels.length === 0 ? (
                <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] p-3 text-center text-[11px] text-[#687080]">
                  No tokens spent in this session yet. Send a message to see live per-model usage.
                </div>
              ) : (
                <div className="divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#191B1F]">
                  {activeModels.map((row) => {
                    const rowTotal = row.inputTokens + row.outputTokens;
                    const barPct = Math.max(4, Math.round((rowTotal / maxRowTokens) * 100));
                    const cachePct =
                      row.inputTokens > 0
                        ? Math.round((row.cachedTokens / row.inputTokens) * 100)
                        : 0;
                    return (
                      <div key={row.model} className="px-3 py-2">
                        <div className="flex items-center justify-between gap-2">
                          <span
                            className="flex min-w-0 items-center gap-1.5 font-mono text-[11.5px] font-medium text-[#ECEEF2]"
                            title={row.model}
                          >
                            <Cpu className="h-3 w-3 shrink-0 text-indigo-400" />
                            <span className="truncate">{row.model}</span>
                          </span>
                          <span className="shrink-0 font-mono text-[11px] font-semibold text-emerald-300">
                            {formatCost(row.costMicroUsd)}
                          </span>
                        </div>

                        <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-[#101218]">
                          <div
                            className="h-full rounded-full bg-indigo-400 transition-all"
                            style={{ width: `${barPct}%` }}
                          />
                        </div>

                        <div className="mt-1 flex flex-wrap items-center justify-between gap-2 font-mono text-[10.5px] text-[#9AA2B1]">
                          <span>
                            {formatCompactTokens(row.inputTokens)} in ·{" "}
                            {formatCompactTokens(row.outputTokens)} out
                          </span>
                          <span className="flex items-center gap-2">
                            {cachePct > 0 && <span className="text-sky-300">{cachePct}% cache</span>}
                            <span>
                              {row.requests} req{row.requests === 1 ? "" : "s"}
                            </span>
                          </span>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            {dailyQuotas.length > 0 && (
              <div className="space-y-1.5">
                <div className="flex items-center justify-between text-[10.5px] font-semibold uppercase tracking-wider text-[#9AA2B1]">
                  <span className="inline-flex items-center gap-1">
                    <Gauge className="h-3 w-3" />
                    Daily Budgets ({dailyQuotas.length})
                  </span>
                </div>
                <div className="divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#191B1F]">
                  {dailyQuotas.map((q) => (
                    <div key={q.provider} className="px-3 py-2">
                      <div className="flex items-center justify-between gap-2 font-mono text-[11px]">
                        <span className="text-[#ECEEF2]">{q.provider}</span>
                        <span className="text-[#9AA2B1]">
                          {q.pct_used}% · {q.mode}
                        </span>
                      </div>
                      <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-[#101218]">
                        <div
                          className={`h-full rounded-full ${
                            q.pct_used >= 100
                              ? "bg-rose-400"
                              : q.pct_used >= q.warn_pct
                                ? "bg-amber-400"
                                : "bg-emerald-400"
                          }`}
                          style={{ width: `${Math.min(100, q.pct_used)}%` }}
                        />
                      </div>
                      <div className="mt-1 flex justify-between font-mono text-[10px] text-[#9AA2B1]">
                        <span>
                          {formatCompactTokens(q.used_tokens)}
                          {q.max_tokens != null ? ` / ${formatCompactTokens(q.max_tokens)}` : ""} tok
                        </span>
                        <span>
                          {formatCost(q.used_micro_usd)}
                          {q.max_usd != null ? ` / $${q.max_usd.toFixed(2)}` : ""}
                        </span>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>

          <div className="flex items-center justify-between border-t border-[#2D313A] bg-[#101218] px-3.5 py-2 font-mono text-[11px] text-[#9AA2B1]">
            <span className="inline-flex items-center gap-1.5">
              <Sparkles className="h-3 w-3 text-indigo-300" />
              <span>Total: {formatCompactTokens(totals.total)} tok</span>
            </span>
            <span className="font-semibold text-emerald-300">{formatCost(totals.cost)}</span>
          </div>
        </div>
      )}
    </div>
  );
}
