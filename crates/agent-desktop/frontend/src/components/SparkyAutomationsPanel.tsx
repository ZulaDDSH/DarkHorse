import { useCallback, useEffect, useState } from "react";
import { Clock, Play, Plus, Power, RefreshCw, Sparkles, Trash2 } from "lucide-react";
import {
  scheduleAdd,
  scheduleList,
  scheduleRemove,
  scheduleRunNow,
  scheduleSetEnabled,
} from "../lib/tauri";
import type { ScheduleTarget, ScheduledJob } from "../lib/types";

interface SparkyAutomationsPanelProps {
  onSendSparkyPrompt: (prompt: string) => Promise<void>;
  hasRealModels: boolean;
}

const SCHEDULE_PRESETS = [
  { cron: "0 9 * * 1-5", label: "Weekdays at 9:00 AM" },
  { cron: "0 8 * * *", label: "Every morning at 8:00 AM" },
  { cron: "0 * * * *", label: "Every hour" },
  { cron: "0 18 * * *", label: "Every evening at 6:00 PM" },
  { cron: "0 9 * * 1", label: "Every Monday at 9:00 AM" },
] as const;

export function formatSchedulePlainEnglish(rawCron: string): string {
  const trimmed = rawCron.trim();
  const match = SCHEDULE_PRESETS.find((p) => p.cron === trimmed);
  if (match) return match.label;
  return trimmed;
}

export function SparkyAutomationsPanel({
  onSendSparkyPrompt,
  hasRealModels,
}: SparkyAutomationsPanelProps) {
  const [jobs, setJobs] = useState<ScheduledJob[]>([]);
  const [loading, setLoading] = useState(false);
  const [runningId, setRunningId] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [cron, setCron] = useState("0 9 * * 1-5");
  const [customCronMode, setCustomCronMode] = useState(false);
  const [prompt, setPrompt] = useState("");
  const [target, setTarget] = useState<ScheduleTarget>("thread");
  const [error, setError] = useState<string | null>(null);

  const loadJobs = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await scheduleList();
      setJobs(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadJobs();
  }, [loadJobs]);

  const handleAdd = async () => {
    if (!name.trim() || !cron.trim() || !prompt.trim()) return;
    setError(null);
    try {
      await scheduleAdd({
        name: name.trim(),
        cron: cron.trim(),
        prompt: prompt.trim(),
        target,
      });
      setName("");
      setPrompt("");
      await loadJobs();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleRunViaSparky = async (job: ScheduledJob) => {
    setRunningId(job.id);
    setError(null);
    try {
      const result = await scheduleRunNow(job.id);
      if (hasRealModels && result.output.trim()) {
        await onSendSparkyPrompt(
          `[Scheduled Automation Result: ${job.name} (${job.cron})]\nSummarize this completed scheduled run for the user without re-running it:\n\n${result.output}`,
        );
      }
      await loadJobs();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRunningId(null);
    }
  };

  return (
    <section className="flex min-h-0 flex-col overflow-hidden rounded-2xl border border-white/[0.09] bg-[#0c101b]/80 backdrop-blur-md">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/[0.08] px-4 py-3">
        <div className="flex items-center gap-2">
          <Sparkles className="h-4 w-4 text-sky-400" />
          <h2 className="text-[13.5px] font-semibold text-white">Sparky Scheduled Automations</h2>
          <span className="rounded-full bg-sky-500/20 px-2 py-0.5 font-mono text-[10.5px] text-sky-200">
            {jobs.length}
          </span>
        </div>
        <button
          type="button"
          onClick={() => void loadJobs()}
          className="inline-flex items-center gap-1 rounded-lg border border-white/[0.1] px-2.5 py-1 text-[11.5px] text-slate-300 hover:bg-white/[0.06] hover:text-white"
        >
          <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
          Refresh
        </button>
      </div>

      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4">
        <p className="text-[12px] text-slate-400">
          Pick a simple schedule and tell Sparky what to check or build automatically — no cron
          syntax required.
        </p>

        {error && (
          <div className="rounded-lg border border-rose-500/40 bg-rose-950/40 px-3 py-2 text-[12px] text-rose-200">
            {error}
          </div>
        )}

        <div className="grid grid-cols-1 gap-2 rounded-xl border border-white/[0.08] bg-[#090c14]/90 p-3 sm:grid-cols-5">
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Automation name"
            className="rounded-lg border border-white/[0.1] bg-[#0f1320] px-2.5 py-1.5 text-[12px] text-white outline-none focus:border-sky-400/60"
          />
          {customCronMode ? (
            <div className="flex items-center gap-1">
              <input
                type="text"
                value={cron}
                onChange={(e) => setCron(e.target.value)}
                placeholder="Custom cron (e.g. 0 9 * * 1-5)"
                className="min-w-0 flex-1 rounded-lg border border-white/[0.1] bg-[#0f1320] px-2.5 py-1.5 font-mono text-[12px] text-white outline-none focus:border-sky-400/60"
              />
              <button
                type="button"
                onClick={() => {
                  setCustomCronMode(false);
                  setCron("0 9 * * 1-5");
                }}
                className="rounded-lg border border-white/[0.1] px-2 py-1.5 text-[11px] text-slate-300 hover:text-white"
              >
                Presets
              </button>
            </div>
          ) : (
            <select
              value={cron}
              onChange={(e) => {
                if (e.target.value === "__custom__") {
                  setCustomCronMode(true);
                } else {
                  setCron(e.target.value);
                }
              }}
              aria-label="Schedule frequency"
              className="rounded-lg border border-white/[0.1] bg-[#0f1320] px-2.5 py-1.5 text-[12px] text-white outline-none"
            >
              {SCHEDULE_PRESETS.map((preset) => (
                <option key={preset.cron} value={preset.cron}>
                  {preset.label}
                </option>
              ))}
              <option value="__custom__">Custom schedule (advanced)…</option>
            </select>
          )}
          <input
            type="text"
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder="What should Sparky run?"
            className="rounded-lg border border-white/[0.1] bg-[#0f1320] px-2.5 py-1.5 text-[12px] text-white outline-none focus:border-sky-400/60"
          />
          <select
            value={target}
            onChange={(e) => setTarget(e.target.value as ScheduleTarget)}
            className="rounded-lg border border-white/[0.1] bg-[#0f1320] px-2.5 py-1.5 text-[12px] text-white outline-none"
          >
            <option value="thread">Sparky Briefing Thread</option>
            <option value="auto_kanban">Auto Kanban Card</option>
          </select>
          <button
            type="button"
            disabled={!name.trim() || !prompt.trim()}
            onClick={() => void handleAdd()}
            className="inline-flex items-center justify-center gap-1 rounded-lg bg-sky-500 px-3 py-1.5 text-[12px] font-semibold text-slate-950 transition hover:bg-sky-400 disabled:opacity-40"
          >
            <Plus className="h-3.5 w-3.5" />
            Add to Sparky
          </button>
        </div>

        {jobs.length === 0 ? (
          <div className="rounded-xl border border-dashed border-white/[0.1] p-6 text-center text-[12.5px] text-slate-400">
            No scheduled Sparky automations yet. Add one above or via{" "}
            <code className="text-sky-300">darkhorse schedule add</code>.
          </div>
        ) : (
          <div className="divide-y divide-white/[0.06] rounded-xl border border-white/[0.08] bg-[#090c14]/90">
            {jobs.map((job) => (
              <div
                key={job.id}
                className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <Clock className="h-3.5 w-3.5 text-sky-400" />
                    <span className="text-[13px] font-semibold text-white">{job.name}</span>
                    <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-[10.5px] font-medium text-sky-200">
                      {formatSchedulePlainEnglish(job.cron)}
                    </span>
                    <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                      {job.target === "auto_kanban" ? "Auto Kanban" : "Sparky Thread"}
                    </span>
                  </div>
                  <p className="mt-0.5 truncate text-[12px] text-slate-400">{job.prompt}</p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <button
                    type="button"
                    disabled={runningId === job.id}
                    onClick={() => void handleRunViaSparky(job)}
                    className="inline-flex items-center gap-1 rounded-lg bg-sky-500/20 px-2.5 py-1 text-[11.5px] font-medium text-sky-200 hover:bg-sky-500/30 disabled:opacity-40"
                  >
                    <Play className="h-3 w-3" />
                    {runningId === job.id ? "Running…" : "Run via Sparky"}
                  </button>
                  <button
                    type="button"
                    onClick={() => void scheduleSetEnabled(job.id, !job.enabled).then(loadJobs)}
                    className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] ${
                      job.enabled
                        ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                        : "border-white/[0.1] text-slate-400"
                    }`}
                  >
                    <Power className="h-3 w-3" />
                    {job.enabled ? "On" : "Off"}
                  </button>
                  <button
                    type="button"
                    onClick={() => void scheduleRemove(job.id).then(loadJobs)}
                    aria-label={`Remove ${job.name}`}
                    className="rounded-lg border border-rose-500/30 p-1 text-rose-300 hover:bg-rose-500/15"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}
