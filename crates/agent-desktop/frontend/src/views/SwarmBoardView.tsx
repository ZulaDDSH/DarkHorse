import { useState } from "react";
import { ChevronDown, Play, Search } from "lucide-react";
import { renderWithMentions } from "../components/MarkdownBlock";
import type { SessionView, StudioSnapshot, TaskStatus } from "../lib/types";

interface SwarmBoardViewProps {
  snapshot: StudioSnapshot;
  activeSession: SessionView | null;
  onRunSwarm: (objective: string) => Promise<void>;
}

type SwarmSubTab = "overview" | "board" | "members" | "graph";

function rolePillClass(role: string): string {
  const r = role.toLowerCase();
  if (r.includes("explor") || r.includes("scout")) {
    return "border-sky-500/35 bg-sky-500/15 text-sky-300";
  }
  if (r.includes("impl") || r.includes("coder") || r.includes("dev")) {
    return "border-[#4B5565] bg-[#262A32] text-[#ECEEF2]";
  }
  if (r.includes("verif") || r.includes("test")) {
    return "border-emerald-500/35 bg-emerald-500/15 text-emerald-300";
  }
  if (r.includes("coord") || r.includes("master")) {
    return "border-violet-500/35 bg-violet-500/15 text-violet-300";
  }
  return "border-amber-500/35 bg-amber-500/15 text-amber-300";
}

function statusDotClass(status: TaskStatus): string {
  switch (status) {
    case "done":
      return "bg-emerald-400";
    case "waiting":
      return "bg-amber-400";
    case "failed":
      return "bg-rose-400";
    default:
      return "bg-[#9AA2B1]";
  }
}

export function SwarmBoardView({
  snapshot,
  activeSession,
  onRunSwarm,
}: SwarmBoardViewProps) {
  const [subTab, setSubTab] = useState<SwarmSubTab>("overview");
  const [objective, setObjective] = useState("");
  const [agentFilter, setAgentFilter] = useState("");
  const [boardQuery, setBoardQuery] = useState("");
  const [selectedGraphId, setSelectedGraphId] = useState("coordinator");
  const tabIds: SwarmSubTab[] = ["overview", "board", "members", "graph"];
  const selectTab = (next: SwarmSubTab, focusEvent?: React.KeyboardEvent) => {
    const index = tabIds.indexOf(next);
    const target = focusEvent
      ? tabIds[(index + (focusEvent.key === "ArrowRight" ? 1 : tabIds.length - 1)) % tabIds.length]
      : next;
    setSubTab(target);
    if (focusEvent) document.getElementById(`swarm-tab-${target}`)?.focus();
  };

  const [dispatchState, setDispatchState] = useState<"idle" | "running" | "error">("idle");
  const [dispatchError, setDispatchError] = useState<string | null>(null);
  const sessionThreads = activeSession?.threads ?? [];
  const sessionThreadIds = new Set(sessionThreads.map((t) => t.id));
  const tasks = activeSession
    ? snapshot.tasks.filter((t) => sessionThreadIds.has(t.thread_id))
    : snapshot.tasks;
  const visibleThreads = activeSession
    ? snapshot.threads.filter((th) => sessionThreadIds.has(th.summary.thread_id))
    : snapshot.threads;
  const runningTasks = tasks.filter((t) => t.status === "running");
  const doneTasks = tasks.filter((t) => t.status === "done");
  const waitingTasks = tasks.filter((t) => t.status === "waiting");
  const progressPct =
    tasks.length > 0 ? Math.round((doneTasks.length / tasks.length) * 100) : 0;

  const uniqueAgents = Array.from(new Set(snapshot.board_messages.map((m) => m.agent)));
  const filteredBoard = snapshot.board_messages.filter(
    (m) =>
      (!agentFilter || m.agent === agentFilter) &&
      (!boardQuery.trim() ||
        m.text.toLowerCase().includes(boardQuery.toLowerCase()) ||
        m.agent.toLowerCase().includes(boardQuery.toLowerCase())),
  );

  const dagNodes = activeSession?.session.task_dag.nodes ?? [];
  const defaultGraphNodes = [
    { id: "coordinator", label: "Coordinator", role: "coordinator", x: 300, y: 26, color: "#c084fc" },
    { id: "explorer", label: "Explorer", role: "explorer", x: 60, y: 168, color: "#38bdf8" },
    { id: "implementer", label: "Implementer", role: "implementer", x: 300, y: 168, color: "#9aa2b1" },
    { id: "verifier", label: "Verifier", role: "verifier", x: 540, y: 168, color: "#34d399" },
    { id: "harness", label: "Agent Harness", role: "harness", x: 300, y: 290, color: "#fbbf24" },
  ];

  const handleDispatchSwarm = async () => {
    const trimmed = objective.trim();
    if (!trimmed || dispatchState === "running") return;
    setDispatchState("running");
    setDispatchError(null);
    try {
      await onRunSwarm(trimmed);
      setObjective("");
      setDispatchState("idle");
    } catch (err) {
      setDispatchState("error");
      setDispatchError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="flex h-full w-full flex-col">
      <div className="flex items-center justify-between border-b border-[#2D313A] px-6 py-2.5">
        <div className="flex items-center gap-1">
          {(
            [
              ["overview", "Overview"],
              ["board", `Board (${snapshot.board_messages.length})`],
              ["members", `Members (${snapshot.members.length})`],
              ["graph", "Graph"],
            ] as [SwarmSubTab, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              id={`swarm-tab-${id}`}
              type="button"
              role="tab"
              aria-selected={subTab === id}
              tabIndex={subTab === id ? 0 : -1}
              onClick={() => selectTab(id)}
              onKeyDown={(e) => {
                if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
                  e.preventDefault();
                  selectTab(id, e);
                }
              }}
              className={`rounded-lg px-3 py-1.5 text-[13px] font-medium transition ${
                subTab === id
                  ? "border border-[#2D313A] bg-[#262A32] text-[#ECEEF2]"
                  : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
              }`}
            >
              {label}
            </button>
          ))}
        </div>
        <span className="font-mono text-[12px] text-[#687080]">
          {doneTasks.length}/{tasks.length} tasks done
        </span>
      </div>

      <div role="tabpanel" aria-labelledby={`swarm-tab-${subTab}`} className="flex-1 overflow-y-auto px-6 py-5">
        <div className="w-full space-y-4">
          {subTab === "overview" && (
            <>
              <section className="studio-card p-5">
                <div className="text-[11px] font-semibold uppercase tracking-widest text-[#687080]">
                  GOAL
                </div>
                <h1 className="mt-1 text-xl font-semibold tracking-tight text-[#ECEEF2]">
                  {snapshot.goal.title}
                </h1>
                <p className="mt-1 text-[13px] text-[#9AA2B1]">{snapshot.goal.subtitle}</p>
                <div className="mt-4 flex flex-wrap gap-2">
                  <input
                    type="text"
                    value={objective}
                    onChange={(e) => {
                      setObjective(e.target.value);
                      setDispatchError(null);
                      setDispatchState("idle");
                    }}
                    disabled={dispatchState === "running"}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void handleDispatchSwarm();
                    }}
                    placeholder="Dispatch a swarm objective..."
                    aria-label="Swarm objective"
                    className="min-w-0 flex-1 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 text-[14px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080] disabled:opacity-50"
                  />
                  <button
                    type="button"
                    disabled={!objective.trim() || dispatchState === "running"}
                    onClick={() => void handleDispatchSwarm()}
                    className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3.5 py-2 text-[13px] font-semibold text-[#141518] transition hover:bg-white disabled:opacity-40"
                  >
                    <Play className="h-3.5 w-3.5" /> {dispatchState === "running" ? "Starting…" : "Run Swarm"}
                  </button>
                </div>
                {dispatchState === "error" && dispatchError && (
                  <div role="alert" className="mt-2 rounded-lg border border-rose-500/35 bg-rose-500/10 p-2.5 text-[13px] text-rose-200">
                    Swarm dispatch failed: {dispatchError}
                  </div>
                )}
                <div className="mt-2 text-[12px] text-[#687080]">
                  {activeSession
                    ? `${activeSession.session.id} · ${sessionThreads.length} threads · ${snapshot.workspace ?? "default workspace"}`
                    : snapshot.workspace
                      ? `No session selected · ${snapshot.workspace}`
                      : "No session or workspace selected — the bridge will use its configured workspace."}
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
                          <span className="spinner-ring shrink-0" aria-hidden="true" />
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
                {visibleThreads.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-[#2D313A] p-5 text-center text-[13px] text-[#687080]">
                    No threads yet.
                  </div>
                ) : (
                  <div className="space-y-2.5">
                    {visibleThreads.map((th) => {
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
                          <summary className="flex cursor-pointer flex-wrap items-center justify-between gap-3 px-3.5 py-2.5 marker:hidden hover:bg-[#262A32]">
                            <div className="flex min-w-0 flex-1 items-center gap-2">
                              <ChevronDown className="h-4 w-4 shrink-0 text-[#687080]" />
                              <div className="min-w-0">
                                <div className="truncate text-[14px] font-semibold text-[#ECEEF2]" title={th.summary.title || "Untitled"}>
                                  {th.summary.title || "Untitled"}
                                </div>
                                <div className="truncate text-[12px] text-[#9AA2B1]">
                                  {nested.length} tasks · {th.summary.turn_count} turns
                                </div>
                              </div>
                            </div>
                            <div className="flex shrink-0 items-center gap-3">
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
                                      <span className="spinner-ring h-3.5 w-3.5 shrink-0" />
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
                          <strong className="min-w-0 truncate text-[13px] font-semibold text-[#ECEEF2]" title={m.name}>
                            {m.name}
                          </strong>
                          <span
                            className={`shrink-0 rounded-full border px-2 py-0.5 text-[11px] font-medium ${rolePillClass(m.role)}`}
                          >
                            {m.role}
                          </span>
                        </div>
                        <div className="mt-1 truncate font-mono text-[12px] text-[#9AA2B1]" title={`${m.state} · ${m.model}`}>
                          {m.state} · {m.model}
                        </div>
                        <div className="mt-1.5 truncate text-[13px] text-[#9AA2B1]" title={m.current_action || undefined}>
                          {m.current_action}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </section>
            </>
          )}

          {subTab === "board" && (
            <section className="studio-card p-4">
              <div className="mb-3 flex flex-wrap items-center gap-2.5">
                <select
                  value={agentFilter}
                  onChange={(e) => setAgentFilter(e.target.value)}
                  className="rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[13px] text-[#ECEEF2] outline-none"
                >
                  <option value="">All agents</option>
                  {uniqueAgents.map((a) => (
                    <option key={a} value={a}>
                      {a}
                    </option>
                  ))}
                </select>
                <div className="relative min-w-0 flex-1">
                  <Search className="pointer-events-none absolute top-2 left-2.5 h-3.5 w-3.5 text-[#687080]" />
                  <input
                    type="text"
                    value={boardQuery}
                    onChange={(e) => setBoardQuery(e.target.value)}
                    placeholder="Filter messages..."
                    className="w-full rounded-lg border border-[#2D313A] bg-[#141518] py-1.5 pr-3 pl-8 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080]"
                  />
                </div>
              </div>

              {filteredBoard.length === 0 ? (
                <div className="rounded-lg border border-dashed border-[#2D313A] p-8 text-center text-[13px] text-[#687080]">
                  {snapshot.board_messages.length === 0
                    ? "No board messages yet. Live swarm progress appears here."
                    : "No board messages match this filter."}
                </div>
              ) : (
                <div className="divide-y divide-[#2D313A]">
                  {filteredBoard.map((msg) => (
                    <div
                      key={msg.seq}
                      className="grid grid-cols-[minmax(0,54px)_minmax(0,76px)_minmax(0,1fr)] items-start gap-x-2.5 gap-y-1.5 py-2.5 text-[13px] sm:grid-cols-[54px_76px_120px_minmax(0,1fr)]"
                    >
                      <span className="truncate font-mono text-[#687080]">#{msg.seq}</span>
                      <span className="truncate font-mono text-[#687080]">
                        {new Date(msg.timestamp).toLocaleTimeString([], { hour12: false })}
                      </span>
                      <span
                        className={`w-fit max-w-full truncate rounded-full border px-2 py-0.5 text-[11px] font-medium ${rolePillClass(msg.role)}`}
                        title={msg.agent}
                      >
                        {msg.agent}
                      </span>
                      <div className="col-span-3 min-w-0 break-words text-[#ECEEF2] sm:col-span-1">{renderWithMentions(msg.text)}</div>
                    </div>
                  ))}
                </div>
              )}
            </section>
          )}

          {subTab === "members" && (
            <section className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
              {snapshot.members.length === 0 ? (
                <div className="studio-card col-span-full p-8 text-center text-[13px] text-[#687080]">
                  No team members active yet.
                </div>
              ) : (
                snapshot.members.map((m) => {
                  const stepPct =
                    m.steps_budget > 0
                      ? Math.min(100, Math.round((m.steps_used / m.steps_budget) * 100))
                      : 0;
                  const tokPct =
                    m.tokens_budget > 0
                      ? Math.min(100, Math.round((m.tokens_used / m.tokens_budget) * 100))
                      : 0;
                  return (
                    <div key={m.id} className="studio-card p-4">
                      <div className="flex items-center justify-between gap-2">
                        <strong className="min-w-0 truncate text-[14px] font-semibold text-[#ECEEF2]" title={m.name}>
                          {m.name}
                        </strong>
                        <span
                          className={`shrink-0 rounded-full border px-2.5 py-0.5 text-[11px] font-medium ${rolePillClass(m.role)}`}
                        >
                          {m.role}
                        </span>
                      </div>
                      <div className="mt-1.5 truncate font-mono text-[12px] text-[#9AA2B1]" title={`${m.model} · ${m.state}`}>
                        {m.model} · <span className="break-all text-[#ECEEF2]">{m.state}</span>
                      </div>
                      <div className="mt-1 truncate text-[13px] text-[#9AA2B1]" title={m.current_action || undefined}>
                        {m.current_action}
                      </div>
                      <div className="mt-3 space-y-2 text-[12px] text-[#9AA2B1]">
                        <div>
                          <div className="mb-1 flex justify-between font-mono">
                            <span>Steps</span>
                            <span>
                              {m.steps_used} / {m.steps_budget}
                            </span>
                          </div>
                          <div className="h-1.5 overflow-hidden rounded-full bg-[#141518]">
                            <div
                              className="h-full rounded-full bg-[#ECEEF2]"
                              style={{ width: `${stepPct}%` }}
                            />
                          </div>
                        </div>
                        <div>
                          <div className="mb-1 flex justify-between font-mono">
                            <span>Tokens</span>
                            <span>
                              {m.tokens_used.toLocaleString()} / {m.tokens_budget.toLocaleString()}
                            </span>
                          </div>
                          <div className="h-1.5 overflow-hidden rounded-full bg-[#141518]">
                            <div
                              className="h-full rounded-full bg-emerald-400"
                              style={{ width: `${tokPct}%` }}
                            />
                          </div>
                        </div>
                      </div>
                    </div>
                  );
                })
              )}
            </section>
          )}

          {subTab === "graph" && (
            <section className="studio-card p-4">
              <div className="mb-3 flex items-center justify-between">
                <h2 className="min-w-0 text-[14px] font-semibold text-[#ECEEF2]">
                  {dagNodes.length > 0 ? "Session Task Graph" : "Swarm Topology"}
                </h2>
                <span className="shrink-0 text-[13px] text-[#687080]">Click any node to inspect</span>
              </div>
              <div className="grid grid-cols-1 gap-4 lg:grid-cols-[1fr_260px]">
                <svg
                  viewBox="0 0 740 360"
                  className="h-[360px] w-full rounded-lg border border-[#2D313A] bg-[#141518]"
                  role="img"
                  aria-label="Swarm dependency graph"
                >
                  {dagNodes.length > 0 ? (
                    (() => {
                      const positioned = dagNodes.map((n, idx) => ({
                        node: n,
                        x: 40 + (idx % 4) * 175,
                        y: 45 + Math.floor(idx / 4) * 110,
                      }));
                      const byId = Object.fromEntries(positioned.map((p) => [p.node.id, p]));
                      return (
                        <>
                          {positioned.flatMap((p) =>
                            p.node.depends_on.map((depId) => {
                              const from = byId[depId];
                              if (!from) return null;
                              return (
                                <line
                                  key={`${depId}-${p.node.id}`}
                                  x1={from.x + 75}
                                  y1={from.y + 26}
                                  x2={p.x + 75}
                                  y2={p.y + 26}
                                  stroke="#4B5565"
                                  strokeWidth={1.6}
                                />
                              );
                            }),
                          )}
                          {positioned.map(({ node, x, y }) => {
                            const selected = selectedGraphId === node.id;
                            const stroke =
                              node.status === "succeeded"
                                ? "#34d399"
                                : node.status === "failed"
                                  ? "#fb7185"
                                  : "#2D313A";
                            return (
                              <g
                                key={node.id}
                                transform={`translate(${x},${y})`}
                                className="cursor-pointer outline-none focus:outline-none [&:focus-visible]:[outline:2px_solid_#ECEEF2] [&:focus-visible]:[outline-offset:2px]"
                                role="button"
                                tabIndex={0}
                                aria-label={`${node.title}, ${node.role}, ${node.status}`}
                                onClick={() => setSelectedGraphId(node.id)}
                                onKeyDown={(e) => {
                                  if (e.key === "Enter" || e.key === " ") {
                                    e.preventDefault();
                                    setSelectedGraphId(node.id);
                                  }
                                }}
                              >
                                <rect
                                  width={150}
                                  height={52}
                                  rx={10}
                                  fill="#202329"
                                  stroke={selected ? "#ECEEF2" : stroke}
                                  strokeWidth={selected ? 2 : 1.2}
                                />
                                <text x={12} y={22} fill="#ECEEF2" fontSize={12} fontWeight={600}>
                                  {node.title.slice(0, 18)}
                                </text>
                                <text x={12} y={39} fill="#9AA2B1" fontSize={11}>
                                  {node.role} · {node.status}
                                </text>
                              </g>
                            );
                          })}
                        </>
                      );
                    })()
                  ) : (
                    <>
                      {[
                        ["coordinator", "explorer"],
                        ["coordinator", "implementer"],
                        ["coordinator", "verifier"],
                        ["explorer", "implementer"],
                        ["implementer", "verifier"],
                        ["implementer", "harness"],
                      ].map(([a, b]) => {
                        const na = defaultGraphNodes.find((n) => n.id === a)!;
                        const nb = defaultGraphNodes.find((n) => n.id === b)!;
                        return (
                          <line
                            key={`${a}-${b}`}
                            x1={na.x + 70}
                            y1={na.y + 26}
                            x2={nb.x + 70}
                            y2={nb.y + 26}
                            stroke="#2D313A"
                            strokeWidth={1.6}
                          />
                        );
                      })}
                      {defaultGraphNodes.map((n) => {
                        const member = snapshot.members.find(
                          (m) =>
                            m.role.toLowerCase().includes(n.id) ||
                            m.name.toLowerCase().includes(n.id),
                        );
                        const stateLabel = member
                          ? member.state
                          : n.id === "harness" && snapshot.harness_connected
                            ? "connected"
                            : "idle";
                        const selected = selectedGraphId === n.id;
                        return (
                          <g
                            key={n.id}
                            transform={`translate(${n.x},${n.y})`}
                            className="cursor-pointer outline-none focus:outline-none [&:focus-visible]:[outline:2px_solid_#ECEEF2] [&:focus-visible]:[outline-offset:2px]"
                            role="button"
                            tabIndex={0}
                            aria-label={`${n.label}, ${stateLabel}`}
                            onClick={() => setSelectedGraphId(n.id)}
                            onKeyDown={(e) => {
                              if (e.key === "Enter" || e.key === " ") {
                                e.preventDefault();
                                setSelectedGraphId(n.id);
                              }
                            }}
                          >
                            <rect
                              width={140}
                              height={52}
                              rx={10}
                              fill="#202329"
                              stroke={selected ? "#ECEEF2" : "#2D313A"}
                              strokeWidth={selected ? 2 : 1.2}
                            />
                            <circle cx={16} cy={26} r={5} fill={n.color} />
                            <text x={28} y={23} fill="#ECEEF2" fontSize={12.5} fontWeight={600}>
                              {n.label}
                            </text>
                            <text x={28} y={39} fill="#9AA2B1" fontSize={11}>
                              {stateLabel}
                            </text>
                          </g>
                        );
                      })}
                    </>
                  )}
                </svg>

                <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] p-3.5 text-[13px]">
                  <div className="text-[11px] font-semibold uppercase tracking-widest text-[#687080]">
                    NODE
                  </div>
                  <div className="mt-1.5 text-[14px] font-semibold text-[#ECEEF2]">
                    {selectedGraphId}
                  </div>
                  {(() => {
                    const dagHit = dagNodes.find((n) => n.id === selectedGraphId);
                    if (dagHit) {
                      return (
                        <div className="mt-2 space-y-1.5 text-[#9AA2B1]">
                          <div>Role: {dagHit.role}</div>
                          <div>Status: {dagHit.status}</div>
                          <div>Budget: {dagHit.token_budget.toLocaleString()} tokens</div>
                          <p className="pt-1 text-[#687080]">{dagHit.objective}</p>
                        </div>
                      );
                    }
                    const memberHit = snapshot.members.find(
                      (m) =>
                        m.name.toLowerCase().includes(selectedGraphId) ||
                        m.role.toLowerCase().includes(selectedGraphId),
                    );
                    if (memberHit) {
                      return (
                        <div className="mt-2 space-y-1 text-[#9AA2B1]">
                          <div>State: {memberHit.state}</div>
                          <div className="font-mono text-[12px] text-[#687080]">
                            {memberHit.model}
                          </div>
                          <p className="pt-1">{memberHit.current_action}</p>
                        </div>
                      );
                    }
                    return (
                      <p className="mt-2 text-[#687080]">No live activity recorded yet.</p>
                    );
                  })()}
                </div>
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
