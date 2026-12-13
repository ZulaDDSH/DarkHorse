import { Play } from "lucide-react";
import type { StudioSnapshot } from "../../lib/types";
import { rolePillClass, statusDotClass } from "./SwarmShared";

interface SwarmOverviewProps {
  snapshot: StudioSnapshot;
  objective: string;
  onObjectiveChange: (value: string) => void;
  onDispatch: () => void;
}

export function SwarmOverview({ snapshot, objective, onObjectiveChange, onDispatch }: SwarmOverviewProps) {
  const tasks = snapshot.tasks;
  const runningTasks = tasks.filter((t) => t.status === "running");
  const doneTasks = tasks.filter((t) => t.status === "done");
  const waitingTasks = tasks.filter((t) => t.status === "waiting");
  const progressPct = tasks.length > 0 ? Math.round((doneTasks.length / tasks.length) * 100) : 0;

  return (
    <>
      <section className="studio-card p-5">
        <div className="text-[11px] font-semibold uppercase tracking-widest text-[#687080]">
          GOAL
        </div>
        <h1 className="mt-1 text-xl font-semibold tracking-tight text-[#ECEEF2]">
          {snapshot.goal.title}
        </h1>
        <p className="mt-1 text-[13px] text-[#9AA2B1]">{snapshot.goal.subtitle}</p>
        <div className="mt-4 flex gap-2">
          <input
            type="text"
            value={objective}
            onChange={(e) => onObjectiveChange(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") onDispatch();
            }}
            placeholder="Dispatch a swarm objective..."
            className="flex-1 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 text-[14px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080]"
          />
          <button
            type="button"
            disabled={!objective.trim()}
            onClick={onDispatch}
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3.5 py-2 text-[13px] font-semibold text-[#141518] transition hover:bg-white disabled:opacity-40"
          >
            <Play className="h-3.5 w-3.5" /> Run Swarm
          </button>
        </div>
      </section>

      <section className="studio-card p-4">
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-[14px] font-semibold text-[#ECEEF2]">
            Running {runningTasks.length}
          </h2>
          <span className="text-[13px] text-[#687080]">Active tasks</span>
        </div>
        {runningTasks.length === 0 ? (
          <div className="rounded-lg border border-dashed border-[#2D313A] p-5 text-center text-[13px] text-[#687080]">
            No active tasks running right now.
          </div>
        ) : (
          <div className="space-y-2">
            {runningTasks.map((task) => (
              <div
                key={task.id}
                className="flex items-center justify-between gap-3 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3.5 py-2.5"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <span className="spinner-ring" aria-hidden="true" />
                  <div className="min-w-0">
                    <div className="truncate text-[14px] font-medium text-[#ECEEF2]">
                      {task.title}
                    </div>
                    <div className="truncate text-[13px] text-[#9AA2B1]">
                      {task.current_action}
                    </div>
                  </div>
                </div>
                <span
                  className={`shrink-0 rounded-full border px-2.5 py-0.5 text-[12px] font-medium ${rolePillClass(task.role)}`}
                >
                  {task.agent}
                </span>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="studio-card p-4">
        <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2 text-[13px]">
          <strong className="text-[#ECEEF2]">
            {doneTasks.length} of {tasks.length} tasks done
          </strong>
          <div className="flex items-center gap-2">
            <span className="rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 text-[12px] text-amber-300">
              {waitingTasks.length} waiting
            </span>
            <span className="rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 text-[12px] text-[#9AA2B1]">
              {snapshot.threads.length} threads
            </span>
          </div>
        </div>
        <div className="h-2 w-full overflow-hidden rounded-full border border-[#2D313A] bg-[#141518]">
          <div
            className="h-full rounded-full bg-emerald-400 transition-all duration-300"
            style={{ width: `${progressPct}%` }}
          />
        </div>
      </section>

      <section className="studio-card p-4">
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-[14px] font-semibold text-[#ECEEF2]">Threads</h2>
          <span className="text-[13px] text-[#687080]">Grouped by outcome</span>
        </div>
        {snapshot.threads.length === 0 ? (
          <div className="rounded-lg border border-dashed border-[#2D313A] p-5 text-center text-[13px] text-[#687080]">
            No threads yet.
          </div>
        ) : (
          <div className="grid w-full grid-cols-1 gap-2.5 xl:grid-cols-2">
            {snapshot.threads.map((th) => {
              const tid = th.summary.thread_id;
              const nested = tasks.filter((t) => t.thread_id === tid);
              const nestedDone = nested.filter((t) => t.status === "done").length;
              const pct =
                nested.length > 0
                  ? Math.round((nestedDone / nested.length) * 100)
                  : th.status_label === "Done"
                    ? 100
                    : 25;
              return (
                <details
                  key={tid}
                  open
                  className="overflow-hidden rounded-lg border border-[#2D313A] bg-[#191B1F]"
                >
                  <summary className="flex cursor-pointer list-none items-center justify-between gap-3 px-3.5 py-2.5 hover:bg-[#262A32]">
                    <div>
                      <div className="text-[14px] font-semibold text-[#ECEEF2]">
                        {th.summary.title || "Untitled"}
                      </div>
                      <div className="text-[12px] text-[#9AA2B1]">
                        {nested.length} tasks · {th.summary.turn_count} turns
                      </div>
                    </div>
                    <div className="flex items-center gap-3">
                      <span className="rounded-full border border-[#2D313A] bg-[#202329] px-2.5 py-0.5 text-[12px] text-[#9AA2B1]">
                        {th.status_label}
                      </span>
                      <div className="h-1.5 w-24 overflow-hidden rounded-full bg-[#141518]">
                        <div
                          className="h-full rounded-full bg-emerald-400"
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                    </div>
                  </summary>
                  <div className="space-y-1.5 border-t border-[#2D313A] p-3">
                    {nested.length === 0 ? (
                      <div className="text-[13px] text-[#687080]">
                        No nested tasks recorded yet.
                      </div>
                    ) : (
                      nested.map((t) => (
                        <div
                          key={t.id}
                          className="flex items-center justify-between gap-2 rounded-md border border-[#2D313A] bg-[#202329] px-3 py-2"
                        >
                          <div className="flex min-w-0 items-center gap-2.5">
                            {t.status === "running" ? (
                              <span className="spinner-ring h-3.5 w-3.5" />
                            ) : (
                              <span
                                className={`h-2.5 w-2.5 shrink-0 rounded-full ${statusDotClass(t.status)}`}
                              />
                            )}
                            <div className="min-w-0">
                              <div className="truncate text-[13px] font-medium text-[#ECEEF2]">
                                {t.title}
                              </div>
                              <div className="truncate text-[12px] text-[#9AA2B1]">
                                {t.current_action}
                              </div>
                            </div>
                          </div>
                          <span
                            className={`shrink-0 rounded-full border px-2 py-0.5 text-[11px] font-medium ${rolePillClass(t.role)}`}
                          >
                            {t.agent}
                          </span>
                        </div>
                      ))
                    )}
                  </div>
                </details>
              );
            })}
          </div>
        )}
      </section>

      <section className="studio-card p-4">
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-[14px] font-semibold text-[#ECEEF2]">The team</h2>
          <span className="text-[13px] text-[#687080]">Active roster</span>
        </div>
        {snapshot.members.length === 0 ? (
          <div className="rounded-lg border border-dashed border-[#2D313A] p-5 text-center text-[13px] text-[#687080]">
            No active agents registered yet.
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
            {snapshot.members.map((m) => (
              <div
                key={m.id}
                className="rounded-lg border border-[#2D313A] bg-[#191B1F] p-3.5"
              >
                <div className="flex items-center justify-between gap-2">
                  <strong className="text-[13px] font-semibold text-[#ECEEF2]">{m.name}</strong>
                  <span
                    className={`rounded-full border px-2 py-0.5 text-[11px] font-medium ${rolePillClass(m.role)}`}
                  >
                    {m.role}
                  </span>
                </div>
                <div className="mt-1 font-mono text-[12px] text-[#9AA2B1]">
                  {m.state} · {m.model}
                </div>
                <div className="mt-1.5 truncate text-[13px] text-[#9AA2B1]">
                  {m.current_action}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </>
  );
}
