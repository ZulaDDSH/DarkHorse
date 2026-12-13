import { useEffect, useMemo, useRef, useState } from "react";
import { Activity, Clock, Cpu, Gauge, RefreshCw, Sparkles, X } from "lucide-react";
import type { ConnectorStatus, ModelUsageEntry, ThreadView } from "../lib/types";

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
      if (n === "opencode") return "OpenCode CLI";
      if (n === "github" || n === "github-mcp") return "GitHub";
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
  const pct = /(\d+(?:\.\d+)?)\s*%\s*\/\s*100\s*%/i.exec(s);
  if (pct) {
    return Math.min(100, Math.max(0, Math.round(Number(pct[1]))));
  }
  const frac = /^(\d+(?:\.\d+)?)\s*\/\s*(\d+(?:\.\d+)?)/.exec(s);
  if (frac) {
    const num = Number(frac[1]);
    const den = Number(frac[2]);
    if (den > 0 && Number.isFinite(num)) {
      return Math.min(100, Math.max(0, Math.round((num / den) * 100)));
    }
  }
  return null;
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
          className="fixed bottom-12 left-3 z-50 flex max-h-[76vh] w-[370px] flex-col overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl"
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
              <div className="space-y-1.5">
                <div className="text-[10.5px] font-semibold uppercase tracking-wider text-[#9AA2B1]">
                  Connected Providers &amp; Quotas
                </div>
                <div className="divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#191B1F]">
                  {connectedProviders.map((conn) => {
                    const pKey =
                      conn.provider.kind === "custom"
                        ? `custom:${conn.provider.name}`
                        : conn.provider.kind;
                    const modelCount = new Set([
                      ...(conn.model ? [conn.model] : []),
                      ...(conn.available_models ?? []),
                    ]).size;
                    const dailyLeft = parseHoursFromLabel(conn.usage?.daily_left_label);
                    const labelRatioPct = parseRatioFromLabel(conn.usage?.daily_left_label);
                    const dailyPct =
                      labelRatioPct !== null
                        ? labelRatioPct
                        : dailyLeft !== null &&
                            conn.usage?.daily_limit_hours != null &&
                            conn.usage.daily_limit_hours > 0
                          ? Math.min(
                              100,
                              Math.max(
                                0,
                                Math.round((dailyLeft / conn.usage.daily_limit_hours) * 100),
                              ),
                            )
                          : null;
                    const isPercentWeekly =
                      conn.provider.kind === "anthropic" &&
                      conn.usage?.monthly_limit_hours === 100;
                    const monthlyPct =
                      conn.usage?.monthly_left_hours != null &&
                      conn.usage?.monthly_limit_hours != null &&
                      conn.usage.monthly_limit_hours > 0
                        ? Math.min(
                            100,
                            Math.max(
                              0,
                              Math.round(
                                (conn.usage.monthly_left_hours / conn.usage.monthly_limit_hours) *
                                  100,
                              ),
                            ),
                          )
                        : null;
                    const resetStr = formatResetShort(conn.usage?.daily_reset_at);

                    return (
                      <div key={pKey} className="space-y-1.5 px-3 py-2.5">
                        <div className="flex items-center justify-between gap-2">
                          <span className="flex min-w-0 items-center gap-1.5 font-medium text-[#ECEEF2]">
                            <span className="h-2 w-2 shrink-0 rounded-full bg-emerald-400" />
                            <span className="truncate">{providerDisplayName(conn)}</span>
                            {conn.usage?.plan_status && (
                              <span className="shrink-0 rounded border border-indigo-400/30 bg-indigo-500/15 px-1.5 py-0.2 text-[9.5px] font-medium text-indigo-200">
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
                            <span className="max-w-[110px] truncate">
                              {conn.account_label || conn.auth_mode}
                            </span>
                          </span>
                        </div>

                        {conn.usage?.daily_left_label ? (
                          <div className="space-y-1.5 pt-0.5">
                            <div>
                              <div className="flex items-center justify-between font-mono text-[10.5px]">
                                <span className="inline-flex items-center gap-1 text-emerald-300">
                                  <Clock className="h-3 w-3" />
                                  {conn.usage.daily_limit_hours != null
                                    ? `Daily: ${conn.usage.daily_left_label} / ${conn.usage.daily_limit_hours}h left`
                                    : conn.usage.daily_left_label}
                                </span>
                                {resetStr && (
                                  <span className="text-[10px] text-[#687080]">
                                    Resets {resetStr}
                                  </span>
                                )}
                              </div>
                              {dailyPct !== null && (
                                <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-[#101218]">
                                  <div
                                    className="h-full rounded-full bg-emerald-400 transition-all"
                                    style={{ width: `${dailyPct}%` }}
                                  />
                                </div>
                              )}
                            </div>
                            {conn.usage.monthly_left_hours != null && (
                              <div>
                                <div className="flex items-center justify-between font-mono text-[10.5px] text-[#9AA2B1]">
                                  <span>
                                    {isPercentWeekly
                                      ? `7-Day Window: ${conn.usage.monthly_left_hours}% left`
                                      : `Monthly: ${conn.usage.monthly_left_hours}h${
                                          conn.usage.monthly_limit_hours != null
                                            ? ` / ${conn.usage.monthly_limit_hours}h`
                                            : ""
                                        } left`}
                                  </span>
                                  {conn.usage.active_sessions != null &&
                                    conn.usage.active_sessions > 0 && (
                                      <span className="text-sky-300">
                                        {conn.usage.active_sessions} active
                                      </span>
                                    )}
                                </div>
                                {monthlyPct !== null && (
                                  <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-[#101218]">
                                    <div
                                      className="h-full rounded-full bg-sky-400 transition-all"
                                      style={{ width: `${monthlyPct}%` }}
                                    />
                                  </div>
                                )}
                              </div>
                            )}
                            {conn.usage.summary_text &&
                              conn.provider.kind === "custom" &&
                              (conn.provider.name.toLowerCase() === "github" ||
                                conn.provider.name.toLowerCase() === "github-mcp") && (
                                <div className="font-mono text-[10px] text-[#687080]">
                                  {conn.usage.summary_text}
                                </div>
                              )}
                          </div>
                        ) : conn.usage?.summary_text ? (
                          <div className="font-mono text-[10.5px] text-[#9AA2B1]">
                            {conn.usage.summary_text}
                          </div>
                        ) : (
                          <div className="text-[10.5px] text-[#687080]">
                            Connected · live token usage tracked per turn below
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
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
