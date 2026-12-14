import { useCallback, useEffect, useState } from "react";
import { Clock, Play, Plus, Power, Server, Trash2, UserCircle2 } from "lucide-react";
import {
  profileSetExecutionBackend,
  profileStatus,
  profileUse,
  scheduleAdd,
  scheduleList,
  scheduleRemove,
  scheduleRunNow,
  scheduleSetEnabled,
} from "../lib/tauri";
import { formatSchedulePlainEnglish } from "./SparkyAutomationsPanel";
import type {
  ExecutionBackendConfig,
  ProfileStatusSummary,
  ScheduleTarget,
  ScheduledJob,
} from "../lib/types";

const JOB_SCHEDULE_PRESETS = [
  { cron: "0 9 * * 1-5", label: "Weekdays at 9:00 AM" },
  { cron: "0 8 * * *", label: "Every morning at 8:00 AM" },
  { cron: "0 * * * *", label: "Every hour" },
  { cron: "0 18 * * *", label: "Every evening at 6:00 PM" },
  { cron: "0 9 * * 1", label: "Every Monday at 9:00 AM" },
] as const;

export function AutomationsAndProfilesPanel() {
  const [profile, setProfile] = useState<ProfileStatusSummary | null>(null);
  const [newProfile, setNewProfile] = useState("");
  const [jobs, setJobs] = useState<ScheduledJob[]>([]);
  const [jobName, setJobName] = useState("");
  const [jobCron, setJobCron] = useState("0 9 * * 1-5");
  const [customCronMode, setCustomCronMode] = useState(false);
  const [jobPrompt, setJobPrompt] = useState("");
  const [jobTarget, setJobTarget] = useState<ScheduleTarget>("thread");
  const [backendKind, setBackendKind] = useState<"local" | "container" | "ssh">("local");
  const [containerImage, setContainerImage] = useState("alpine:3.20");
  const [sshHost, setSshHost] = useState("");
  const [sshWorkspace, setSshWorkspace] = useState("/workspace");
  const [error, setError] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    try {
      const [p, j] = await Promise.all([profileStatus(), scheduleList()]);
      setProfile(p);
      setBackendKind(p.execution_backend.kind);
      if (p.execution_backend.kind === "container") {
        setContainerImage(p.execution_backend.image);
      } else if (p.execution_backend.kind === "ssh") {
        setSshHost(p.execution_backend.host);
        setSshWorkspace(p.execution_backend.remote_workspace);
      }
      setJobs(j);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleSaveBackend = async () => {
    setError(null);
    const config: ExecutionBackendConfig =
      backendKind === "container"
        ? { kind: "container", runtime: "docker", image: containerImage.trim() || "alpine:3.20", allow_network: false }
        : backendKind === "ssh"
          ? { kind: "ssh", host: sshHost.trim(), remote_workspace: sshWorkspace.trim() || "/workspace" }
          : { kind: "local" };
    try {
      const updated = await profileSetExecutionBackend(config);
      setProfile(updated);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleAddJob = async () => {
    if (!jobName.trim() || !jobCron.trim() || !jobPrompt.trim()) return;
    setError(null);
    try {
      await scheduleAdd({
        name: jobName.trim(),
        cron: jobCron.trim(),
        prompt: jobPrompt.trim(),
        target: jobTarget,
      });
      setJobName("");
      setJobPrompt("");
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
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-widest text-[#9AA2B1]">
            <UserCircle2 className="h-3.5 w-3.5 text-indigo-400" />
            Isolated Profile Switcher
          </div>
          {profile && (
            <span className="rounded-full bg-indigo-500/20 px-2.5 py-0.5 font-mono text-[11px] font-semibold text-indigo-300">
              active: {profile.active}
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2 rounded-xl border border-[#2D313A] bg-[#16181d] p-3.5">
          {(profile?.profiles ?? ["default"]).map((name) => (
            <button
              key={name}
              type="button"
              onClick={() => void profileUse(name).then(setProfile)}
              className={`rounded-lg border px-3 py-1 font-mono text-[12px] transition ${
                profile?.active === name
                  ? "border-indigo-400/60 bg-indigo-500/20 text-white"
                  : "border-[#2D313A] bg-[#0f1116] text-slate-400 hover:text-white"
              }`}
            >
              {name}
            </button>
          ))}
          <input
            type="text"
            value={newProfile}
            onChange={(e) => setNewProfile(e.target.value)}
            placeholder="New profile name…"
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1 text-[12px] text-white"
          />
          <button
            type="button"
            disabled={!newProfile.trim()}
            onClick={() => {
              const name = newProfile.trim();
              if (!name) return;
              setNewProfile("");
              void profileUse(name).then(setProfile);
            }}
            className="inline-flex items-center gap-1 rounded-lg bg-indigo-500 px-3 py-1 text-[12px] font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
          >
            <Plus className="h-3.5 w-3.5" />
            Switch / Create
          </button>
        </div>
      </section>

      <section className="space-y-3">
        <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-widest text-[#9AA2B1]">
          <Server className="h-3.5 w-3.5 text-sky-400" />
          Execution Backend
        </div>
        <div className="flex flex-wrap items-center gap-2 rounded-xl border border-[#2D313A] bg-[#16181d] p-3.5">
          <select
            value={backendKind}
            onChange={(e) => setBackendKind(e.target.value as "local" | "container" | "ssh")}
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          >
            <option value="local">Local Workspace</option>
            <option value="container">Hardened Container (Docker/Podman)</option>
            <option value="ssh">Remote SSH Host</option>
          </select>
          {backendKind === "container" && (
            <input
              type="text"
              value={containerImage}
              onChange={(e) => setContainerImage(e.target.value)}
              placeholder="Container image"
              className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 font-mono text-[12px] text-white"
            />
          )}
          {backendKind === "ssh" && (
            <>
              <input
                type="text"
                value={sshHost}
                onChange={(e) => setSshHost(e.target.value)}
                placeholder="SSH host"
                className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 font-mono text-[12px] text-white"
              />
              <input
                type="text"
                value={sshWorkspace}
                onChange={(e) => setSshWorkspace(e.target.value)}
                placeholder="Remote workspace path"
                className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 font-mono text-[12px] text-white"
              />
            </>
          )}
          <button
            type="button"
            onClick={() => void handleSaveBackend()}
            className="rounded-lg bg-sky-500 px-3 py-1.5 text-[12px] font-semibold text-slate-950 hover:bg-sky-400"
          >
            Save Backend
          </button>
        </div>
      </section>

      <section className="space-y-3">
        <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-widest text-[#9AA2B1]">
          <Clock className="h-3.5 w-3.5 text-emerald-400" />
          Local Cron Automations ({jobs.length})
        </div>
        <div className="grid grid-cols-1 gap-2 rounded-xl border border-[#2D313A] bg-[#16181d] p-3.5 sm:grid-cols-5">
          <input
            type="text"
            value={jobName}
            onChange={(e) => setJobName(e.target.value)}
            placeholder="Job name"
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          />
          {customCronMode ? (
            <div className="flex items-center gap-1">
              <input
                type="text"
                value={jobCron}
                onChange={(e) => setJobCron(e.target.value)}
                placeholder="Custom cron"
                className="min-w-0 flex-1 rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 font-mono text-[12px] text-white"
              />
              <button
                type="button"
                onClick={() => {
                  setCustomCronMode(false);
                  setJobCron("0 9 * * 1-5");
                }}
                className="rounded-lg border border-[#2D313A] px-2 py-1.5 text-[11px] text-slate-300"
              >
                Presets
              </button>
            </div>
          ) : (
            <select
              value={jobCron}
              onChange={(e) => {
                if (e.target.value === "__custom__") {
                  setCustomCronMode(true);
                } else {
                  setJobCron(e.target.value);
                }
              }}
              aria-label="Job schedule frequency"
              className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
            >
              {JOB_SCHEDULE_PRESETS.map((p) => (
                <option key={p.cron} value={p.cron}>
                  {p.label}
                </option>
              ))}
              <option value="__custom__">Custom schedule (advanced)…</option>
            </select>
          )}
          <input
            type="text"
            value={jobPrompt}
            onChange={(e) => setJobPrompt(e.target.value)}
            placeholder="Prompt to execute"
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          />
          <select
            value={jobTarget}
            onChange={(e) => setJobTarget(e.target.value as ScheduleTarget)}
            className="rounded-lg border border-[#2D313A] bg-[#0f1116] px-2.5 py-1.5 text-[12px] text-white"
          >
            <option value="thread">Unread Thread</option>
            <option value="auto_kanban">Auto Kanban</option>
          </select>
          <button
            type="button"
            disabled={!jobName.trim() || !jobPrompt.trim()}
            onClick={() => void handleAddJob()}
            className="rounded-lg bg-emerald-500 px-3 py-1.5 text-[12px] font-semibold text-slate-950 hover:bg-emerald-400 disabled:opacity-40"
          >
            Add Schedule
          </button>
        </div>

        {jobs.length > 0 && (
          <div className="divide-y divide-[#2D313A] rounded-xl border border-[#2D313A] bg-[#16181d]">
            {jobs.map((job) => (
              <div key={job.id} className="flex items-center justify-between gap-3 px-4 py-2.5">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="font-semibold text-[12.5px] text-white">{job.name}</span>
                    <span className="rounded bg-white/[0.08] px-1.5 py-0.5 text-[10.5px] font-medium text-indigo-300">
                      {formatSchedulePlainEnglish(job.cron)}
                    </span>
                    <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                      {job.target}
                    </span>
                  </div>
                  <p className="truncate text-[11.5px] text-slate-400">{job.prompt}</p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => void scheduleRunNow(job.id).then(loadAll)}
                    className="inline-flex items-center gap-1 rounded border border-[#2D313A] px-2 py-1 text-[11px] text-slate-200 hover:bg-white/[0.08]"
                  >
                    <Play className="h-3 w-3" />
                    Run
                  </button>
                  <button
                    type="button"
                    onClick={() => void scheduleSetEnabled(job.id, !job.enabled).then(loadAll)}
                    className={`inline-flex items-center gap-1 rounded border px-2 py-1 text-[11px] ${
                      job.enabled
                        ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                        : "border-[#2D313A] text-slate-400"
                    }`}
                  >
                    <Power className="h-3 w-3" />
                    {job.enabled ? "On" : "Off"}
                  </button>
                  <button
                    type="button"
                    onClick={() => void scheduleRemove(job.id).then(loadAll)}
                    aria-label={`Remove ${job.name}`}
                    className="rounded border border-rose-500/30 p-1 text-rose-300 hover:bg-rose-500/15"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
