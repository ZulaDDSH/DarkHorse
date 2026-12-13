import { useCallback, useEffect, useState } from "react";
import { Bell, Gauge, RefreshCw, RotateCcw, ShieldAlert } from "lucide-react";
import {
  budgetAcknowledge,
  budgetReset,
  budgetSetLimit,
  budgetStatus,
  getNotificationPrefs,
  setNotificationPrefs,
} from "../lib/tauri";
import type {
  BudgetEnforcementMode,
  NotificationPreferences,
  ProviderQuotaSnapshot,
} from "../lib/types";

function formatUsd(microUsd: number): string {
  return `$${(microUsd / 1_000_000).toFixed(4)}`;
}

export function QuotasAndNotificationsPanel() {
  const [quotas, setQuotas] = useState<ProviderQuotaSnapshot[]>([]);
  const [prefs, setPrefs] = useState<NotificationPreferences>({
    enabled: true,
    on_approval_needed: true,
    on_card_in_testing: true,
    on_quota_or_stall: true,
  });
  const [provider, setProvider] = useState("anthropic");
  const [maxTokens, setMaxTokens] = useState("");
  const [maxUsd, setMaxUsd] = useState("");
  const [warnPct, setWarnPct] = useState("80");
  const [mode, setMode] = useState<BudgetEnforcementMode>("notify");
  const [error, setError] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    try {
      const [q, p] = await Promise.all([budgetStatus(), getNotificationPrefs()]);
      setQuotas(q);
      setPrefs(p);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const updatePref = async (key: keyof NotificationPreferences) => {
    const next = { ...prefs, [key]: !prefs[key] };
    setPrefs(next);
    try {
      await setNotificationPrefs(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSaveLimit = async () => {
    setError(null);
    try {
      await budgetSetLimit({
        provider: provider.trim() || "anthropic",
        max_tokens: maxTokens.trim() ? Number(maxTokens) : null,
        max_usd: maxUsd.trim() ? Number(maxUsd) : null,
        warn_pct: Math.min(100, Math.max(1, Number(warnPct) || 80)),
        mode,
      });
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="mt-6 space-y-6 border-t border-[#2D313A] pt-6">
      {error && (
        <div className="rounded-lg border border-rose-500/40 bg-rose-950/40 px-3 py-2 text-[12px] text-rose-200">
          {error}
        </div>
      )}

      <section className="space-y-3">
        <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-widest text-[#9AA2B1]">
          <Bell className="h-3.5 w-3.5 text-indigo-400" />
          Native Desktop Notifications
        </div>
        <div className="divide-y divide-[#2D313A] rounded-xl border border-[#2D313A] bg-[#16181d] px-4">
          {(
            [
              ["enabled", "Enable Desktop Notifications", "Show native OS notifications for DarkHorse events."],
              ["on_approval_needed", "Tool Approval Needed", "Alert when a tool pauses waiting for human approval."],
              ["on_card_in_testing", "Kanban Card Ready for Testing", "Alert when an agent moves a card into In Testing."],
              ["on_quota_or_stall", "Quota Warning & Worker Alerts", "Alert when a provider hits its quota threshold/pause or a worker stalls."],
            ] as [keyof NotificationPreferences, string, string][]
          ).map(([key, title, desc]) => (
            <div key={key} className="flex items-center justify-between gap-4 py-3">
              <div>
                <div className="text-[13px] font-medium text-[#ECEEF2]">{title}</div>
                <div className="text-[12px] text-[#687080]">{desc}</div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={prefs[key]}
                aria-label={title}
                onClick={() => void updatePref(key)}
                className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition ${
                  prefs[key]
                    ? "border-indigo-400/50 bg-indigo-500"
                    : "border-[#2D313A] bg-[#141518]"
                }`}
              >
                <span
                  className={`inline-block h-3.5 w-3.5 transform rounded-full bg-white transition ${
                    prefs[key] ? "translate-x-4" : "translate-x-0.5"
                  }`}
                />
              </button>
            </div>
          ))}
        </div>
      </section>

      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-widest text-[#9AA2B1]">
            <Gauge className="h-3.5 w-3.5 text-emerald-400" />
            Per-Provider Daily Quota Budgets
          </div>
          <button
            type="button"
            onClick={() => void loadAll()}
            className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] px-2 py-1 text-[11px] text-[#9AA2B1] hover:text-white"
          >
            <RefreshCw className="h-3 w-3" />
            Refresh
          </button>
        </div>

        <div className="grid grid-cols-1 gap-2 rounded-xl border border-[#2D313A] bg-[#16181d] p-3.5 sm:grid-cols-6">
          <input
            type="text"
            value={provider}
            onChange={(e) => setProvider(e.target.value)}
            placeholder="Provider (e.g. anthropic)"
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          />
          <input
            type="number"
            value={maxTokens}
            onChange={(e) => setMaxTokens(e.target.value)}
            placeholder="Max tokens/day"
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          />
          <input
            type="number"
            step="0.5"
            value={maxUsd}
            onChange={(e) => setMaxUsd(e.target.value)}
            placeholder="Max USD/day"
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          />
          <input
            type="number"
            value={warnPct}
            onChange={(e) => setWarnPct(e.target.value)}
            placeholder="Warn %"
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          />
          <select
            value={mode}
            onChange={(e) => setMode(e.target.value as BudgetEnforcementMode)}
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          >
            <option value="notify">Notify</option>
            <option value="pause">Pause Auto/Swarm</option>
            <option value="stop">Stop Calls</option>
          </select>
          <button
            type="button"
            onClick={() => void handleSaveLimit()}
            className="rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-semibold text-white hover:bg-indigo-400"
          >
            Save Limit
          </button>
        </div>

        {quotas.length > 0 && (
          <div className="space-y-2">
            {quotas.map((q) => (
              <div
                key={q.provider}
                className="rounded-xl border border-[#2D313A] bg-[#16181d] p-3.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-[12.5px] font-semibold text-white">
                      {q.provider}
                    </span>
                    <span className="rounded bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px] uppercase text-slate-300">
                      {q.mode}
                    </span>
                    {q.paused && !q.paused_acknowledged && (
                      <span className="inline-flex items-center gap-1 rounded bg-amber-500/20 px-1.5 py-0.5 text-[10.5px] font-semibold text-amber-300">
                        <ShieldAlert className="h-3 w-3" />
                        Paused
                      </span>
                    )}
                  </div>
                  <div className="flex items-center gap-2">
                    {q.paused && !q.paused_acknowledged && (
                      <button
                        type="button"
                        onClick={() => void budgetAcknowledge(q.provider).then(loadAll)}
                        className="rounded bg-amber-500/20 px-2 py-0.5 text-[11px] font-medium text-amber-200 hover:bg-amber-500/30"
                      >
                        Resume Dispatch
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void budgetReset(q.provider).then(loadAll)}
                      className="inline-flex items-center gap-1 rounded border border-[#2D313A] px-2 py-0.5 text-[11px] text-slate-300 hover:text-white"
                    >
                      <RotateCcw className="h-3 w-3" />
                      Reset Today
                    </button>
                  </div>
                </div>
                <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-[#0c0e13]">
                  <div
                    className={`h-full rounded-full transition-all ${
                      q.pct_used >= 100
                        ? "bg-rose-500"
                        : q.pct_used >= q.warn_pct
                          ? "bg-amber-400"
                          : "bg-emerald-400"
                    }`}
                    style={{ width: `${Math.min(100, q.pct_used)}%` }}
                  />
                </div>
                <div className="mt-1.5 flex flex-wrap items-center justify-between font-mono text-[11px] text-[#9AA2B1]">
                  <span>
                    Tokens: {q.used_tokens.toLocaleString()}
                    {q.max_tokens != null ? ` / ${q.max_tokens.toLocaleString()}` : ""}
                  </span>
                  <span>
                    Spend: {formatUsd(q.used_micro_usd)}
                    {q.max_usd != null ? ` / $${q.max_usd.toFixed(2)}` : ""} ({q.pct_used}%)
                  </span>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
