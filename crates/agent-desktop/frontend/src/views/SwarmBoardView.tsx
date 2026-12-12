import { useState } from "react";
import { Play, Search } from "lucide-react";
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
    return "border-indigo-500/35 bg-indigo-500/15 text-indigo-300";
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
      return "bg-indigo-400";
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

  const tasks = snapshot.tasks;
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
    { id: "implementer", label: "Implementer", role: "implementer", x: 300, y: 168, color: "#818cf8" },
    { id: "verifier", label: "Verifier", role: "verifier", x: 540, y: 168, color: "#34d399" },
    { id: "harness", label: "Agent Harness", role: "harness", x: 300, y: 290, color: "#fbbf24" },
  ];

  const handleDispatchSwarm = async () => {
    const trimmed = objective.trim();
    if (!trimmed) return;
    await onRunSwarm(trimmed);
    setObjective("");
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center justify-between border-b border-white/[0.07] px-6 py-2.5">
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
              type="button"
              onClick={() => setSubTab(id)}
              className={`rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                subTab === id
                  ? "border border-white/[0.1] bg-[#1b1f2b] text-white"
                  : "text-slate-400 hover:bg-[#141720] hover:text-slate-200"
              }`}
            >
              {label}
            </button>
          ))}
        </div>
        <span className="font-mono text-[11px] text-slate-500">
          {doneTasks.length}/{tasks.length} tasks done
        </span>
      </div>

      <div className="flex-1 overflow-y-auto px-6 py-5">
        <div className="w-full space-y-4">
          {subTab === "overview" && (
            <>
              <section className="rounded-xl border border-white/[0.1] bg-gradient-to-b from-[#171b26] to-[#141720] p-5">
                <div className="text-[10.5px] font-bold uppercase tracking-widest text-slate-500">
                  GOAL
                </div>
                <h1 className="mt-1 text-xl font-semibold tracking-tight text-white">
                  {snapshot.goal.title}
                </h1>
                <p className="mt-1 text-xs text-slate-400">{snapshot.goal.subtitle}</p>
                <div className="mt-4 flex gap-2">
                  <input
                    type="text"
                    value={objective}
                    onChange={(e) => setObjective(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void handleDispatchSwarm();
                    }}
                    placeholder="Dispatch a swarm objective (calls swarm/run via agent-harness)..."
                    className="flex-1 rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 text-xs text-white outline-none focus:border-indigo-500"
                  />
                  <button
                    type="button"
                    disabled={!objective.trim()}
                    onClick={() => void handleDispatchSwarm()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-40"
                  >
                    <Play className="h-3.5 w-3.5" /> Run Swarm
                  </button>
                </div>
              </section>

              <section className="studio-card p-4">
                <div className="mb-3 flex items-center justify-between">
                  <h2 className="text-sm font-semibold text-white">
                    Running {runningTasks.length}
                  </h2>
                  <span className="text-xs text-slate-500">Live active tasks</span>
                </div>
                {runningTasks.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-white/[0.08] p-5 text-center text-xs text-slate-500">
                    No active tasks running right now.
                  </div>
                ) : (
                  <div className="space-y-2">
                    {runningTasks.map((task) => (
                      <div
                        key={task.id}
                        className="flex items-center justify-between gap-3 rounded-lg border border-white/[0.07] bg-[#101218] px-3.5 py-2.5"
                      >
                        <div className="flex min-w-0 items-center gap-3">
                          <span className="spinner-ring" aria-hidden="true" />
                          <div className="min-w-0">
                            <div className="truncate text-[13px] font-medium text-white">
                              {task.title}
                            </div>
                            <div className="truncate text-xs text-slate-400">
                              {task.current_action}
                            </div>
                          </div>
                        </div>
                        <span
                          className={`shrink-0 rounded-full border px-2.5 py-0.5 text-[11px] font-semibold ${rolePillClass(task.role)}`}
                        >
                          {task.agent}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </section>

              <section className="studio-card p-4">
                <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
                  <strong className="text-slate-100">
                    {doneTasks.length} of {tasks.length} tasks done
                  </strong>
                  <div className="flex items-center gap-2">
                    <span className="rounded-full border border-white/[0.08] bg-[#101218] px-2.5 py-0.5 text-[11px] text-amber-300">
                      {waitingTasks.length} waiting
                    </span>
                    <span className="rounded-full border border-white/[0.08] bg-[#101218] px-2.5 py-0.5 text-[11px] text-slate-300">
                      {snapshot.threads.length} open threads
                    </span>
                  </div>
                </div>
                <div className="h-2 w-full overflow-hidden rounded-full border border-white/[0.06] bg-[#0b0c10]">
                  <div
                    className="h-full rounded-full bg-gradient-to-r from-indigo-500 to-emerald-400 transition-all duration-300"
                    style={{ width: `${progressPct}%` }}
                  />
                </div>
              </section>

              <section className="studio-card p-4">
                <div className="mb-3 flex items-center justify-between">
                  <h2 className="text-sm font-semibold text-white">Threads</h2>
                  <span className="text-xs text-slate-500">Grouped by outcome</span>
                </div>
                {snapshot.threads.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-white/[0.08] p-5 text-center text-xs text-slate-500">
                    No threads yet. Start a thread in Chat or connect agent-harness.
                  </div>
                ) : (
                  <div className="space-y-2.5">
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
                          className="overflow-hidden rounded-lg border border-white/[0.07] bg-[#101218]"
                        >
                          <summary className="flex cursor-pointer list-none items-center justify-between gap-3 px-3.5 py-2.5 hover:bg-[#1b1f2b]">
                            <div>
                              <div className="text-[13px] font-semibold text-white">
                                {th.summary.title || tid}
                              </div>
                              <div className="text-[11.5px] text-slate-400">
                                {nested.length} tasks · {th.summary.turn_count} turns
                              </div>
                            </div>
                            <div className="flex items-center gap-3">
                              <span className="rounded-full border border-white/[0.08] bg-[#141720] px-2.5 py-0.5 text-[11px] font-medium text-slate-300">
                                {th.status_label}
                              </span>
                              <div className="h-1.5 w-24 overflow-hidden rounded-full bg-[#0b0c10]">
                                <div
                                  className="h-full rounded-full bg-indigo-400"
                                  style={{ width: `${pct}%` }}
                                />
                              </div>
                            </div>
                          </summary>
                          <div className="space-y-1.5 border-t border-white/[0.06] p-3">
                            {nested.length === 0 ? (
                              <div className="text-xs text-slate-500">
                                No nested tasks recorded for this thread yet.
                              </div>
                            ) : (
                              nested.map((t) => (
                                <div
                                  key={t.id}
                                  className="flex items-center justify-between gap-2 rounded-md border border-white/[0.06] bg-[#141720] px-3 py-2"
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
                                      <div className="truncate text-xs font-medium text-white">
                                        {t.title}
                                      </div>
                                      <div className="truncate text-[11px] text-slate-400">
                                        {t.current_action}
                                      </div>
                                    </div>
                                  </div>
                                  <span
                                    className={`shrink-0 rounded-full border px-2 py-0.5 text-[10.5px] font-semibold ${rolePillClass(t.role)}`}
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
                  <h2 className="text-sm font-semibold text-white">The team</h2>
                  <span className="text-xs text-slate-500">Active roster</span>
                </div>
                {snapshot.members.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-white/[0.08] p-5 text-center text-xs text-slate-500">
                    No active agents registered yet.
                  </div>
                ) : (
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
                    {snapshot.members.map((m) => (
                      <div
                        key={m.id}
                        className="rounded-lg border border-white/[0.07] bg-[#101218] p-3.5"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <strong className="text-xs font-semibold text-white">{m.name}</strong>
                          <span
                            className={`rounded-full border px-2 py-0.5 text-[10.5px] font-semibold ${rolePillClass(m.role)}`}
                          >
                            {m.role}
                          </span>
                        </div>
                        <div className="mt-1 font-mono text-[11px] text-slate-400">
                          {m.state} · {m.model}
                        </div>
                        <div className="mt-1.5 truncate text-xs text-slate-400">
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
                  className="rounded-lg border border-white/[0.08] bg-[#0b0c10] px-2.5 py-1.5 text-xs text-slate-200 outline-none"
                >
                  <option value="">All agents</option>
                  {uniqueAgents.map((a) => (
                    <option key={a} value={a}>
                      {a}
                    </option>
                  ))}
                </select>
                <div className="relative flex-1">
                  <Search className="pointer-events-none absolute top-2 left-2.5 h-3.5 w-3.5 text-slate-500" />
                  <input
                    type="text"
                    value={boardQuery}
                    onChange={(e) => setBoardQuery(e.target.value)}
                    placeholder="Filter messages by text or @mention..."
                    className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] py-1.5 pr-3 pl-8 text-xs text-white outline-none focus:border-indigo-500"
                  />
                </div>
              </div>

              {filteredBoard.length === 0 ? (
                <div className="rounded-lg border border-dashed border-white/[0.08] p-8 text-center text-xs text-slate-500">
                  No board messages match the current filter.
                </div>
              ) : (
                <div className="divide-y divide-white/[0.06]">
                  {filteredBoard.map((msg) => (
                    <div
                      key={msg.seq}
                      className="grid grid-cols-[54px_76px_120px_1fr] items-start gap-2.5 py-2.5 text-xs"
                    >
                      <span className="font-mono text-slate-500">#{msg.seq}</span>
                      <span className="font-mono text-slate-500">
                        {new Date(msg.timestamp).toLocaleTimeString([], { hour12: false })}
                      </span>
                      <span
                        className={`w-fit rounded-full border px-2 py-0.5 text-[10.5px] font-semibold ${rolePillClass(msg.role)}`}
                      >
                        {msg.agent}
                      </span>
                      <div className="text-slate-200">{renderWithMentions(msg.text)}</div>
                    </div>
                  ))}
                </div>
              )}
            </section>
          )}

          {subTab === "members" && (
            <section className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
              {snapshot.members.length === 0 ? (
                <div className="studio-card col-span-full p-8 text-center text-xs text-slate-500">
                  Team members appear here automatically as harness turns and swarm agents run.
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
                        <strong className="text-sm font-semibold text-white">{m.name}</strong>
                        <span
                          className={`rounded-full border px-2.5 py-0.5 text-[11px] font-semibold ${rolePillClass(m.role)}`}
                        >
                          {m.role}
                        </span>
                      </div>
                      <div className="mt-1.5 font-mono text-xs text-slate-400">
                        {m.model} · <span className="text-slate-200">{m.state}</span>
                      </div>
                      <div className="mt-3 space-y-2 text-[11px] text-slate-400">
                        <div>
                          <div className="mb-1 flex justify-between font-mono">
                            <span>Steps</span>
                            <span>
                              {m.steps_used} / {m.steps_budget}
                            </span>
                          </div>
                          <div className="h-1.5 overflow-hidden rounded-full bg-[#0b0c10]">
                            <div
                              className="h-full rounded-full bg-indigo-500"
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
                          <div className="h-1.5 overflow-hidden rounded-full bg-[#0b0c10]">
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
                <h2 className="text-sm font-semibold text-white">
                  {dagNodes.length > 0 ? "Live Session Task DAG" : "Swarm Dependency Topology"}
                </h2>
                <span className="text-xs text-slate-500">Click any node to inspect</span>
              </div>
              <div className="grid grid-cols-1 gap-4 lg:grid-cols-[1fr_260px]">
                <svg
                  viewBox="0 0 740 360"
                  className="h-[360px] w-full rounded-lg border border-white/[0.07] bg-[#0b0c10]"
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
                                  stroke="#4f46e5"
                                  strokeWidth={1.8}
                                />
                              );
                            }),
                          )}
                          {positioned.map(({ node, x, y }) => {
                            const selected = selectedGraphId === node.id;
                            const stroke =
                              node.status === "succeeded"
                                ? "#34d399"
                                : node.status === "running"
                                  ? "#818cf8"
                                  : node.status === "failed"
                                    ? "#fb7185"
                                    : "#334155";
                            return (
                              <g
                                key={node.id}
                                transform={`translate(${x},${y})`}
                                className="cursor-pointer"
                                onClick={() => setSelectedGraphId(node.id)}
                              >
                                <rect
                                  width={150}
                                  height={52}
                                  rx={10}
                                  fill="#141720"
                                  stroke={selected ? "#818cf8" : stroke}
                                  strokeWidth={selected ? 2.2 : 1.3}
                                />
                                <text x={12} y={22} fill="#e8eaf0" fontSize={12} fontWeight={600}>
                                  {node.title.slice(0, 18)}
                                </text>
                                <text x={12} y={39} fill="#94a3b8" fontSize={10.5}>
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
                            stroke="#2e3448"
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
                            className="cursor-pointer"
                            onClick={() => setSelectedGraphId(n.id)}
                          >
                            <rect
                              width={140}
                              height={52}
                              rx={10}
                              fill="#141720"
                              stroke={selected ? n.color : "#232632"}
                              strokeWidth={selected ? 2.2 : 1.2}
                            />
                            <circle cx={16} cy={26} r={5} fill={n.color} />
                            <text x={28} y={23} fill="#e8eaf0" fontSize={12.5} fontWeight={600}>
                              {n.label}
                            </text>
                            <text x={28} y={39} fill="#8c95a6" fontSize={11}>
                              {stateLabel}
                            </text>
                          </g>
                        );
                      })}
                    </>
                  )}
                </svg>

                <div className="rounded-lg border border-white/[0.07] bg-[#101218] p-3.5 text-xs">
                  <div className="text-[10px] font-bold uppercase tracking-widest text-slate-500">
                    NODE INSPECTOR
                  </div>
                  <div className="mt-1.5 text-sm font-semibold text-white">{selectedGraphId}</div>
                  {(() => {
                    const dagHit = dagNodes.find((n) => n.id === selectedGraphId);
                    if (dagHit) {
                      return (
                        <div className="mt-2 space-y-1.5 text-slate-300">
                          <div>Role: {dagHit.role}</div>
                          <div>Status: {dagHit.status}</div>
                          <div>Budget: {dagHit.token_budget.toLocaleString()} tokens</div>
                          <p className="pt-1 text-slate-400">{dagHit.objective}</p>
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
                        <div className="mt-2 space-y-1 text-slate-300">
                          <div>State: {memberHit.state}</div>
                          <div className="font-mono text-[11px] text-slate-400">
                            {memberHit.model}
                          </div>
                          <p className="pt-1 text-slate-400">{memberHit.current_action}</p>
                        </div>
                      );
                    }
                    return (
                      <p className="mt-2 text-slate-400">
                        No live activity recorded for this node yet.
                      </p>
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
