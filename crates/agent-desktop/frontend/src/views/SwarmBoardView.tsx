import { useEffect, useMemo, useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Filter,
  Pause,
  Play,
  Search,
  SkipBack,
} from "lucide-react";
import { renderWithMentions } from "../components/MarkdownBlock";
import {
  SparkyAvatar,
  sparkyVariantForAgent,
  type SparkyMood,
  type SparkyVariant,
} from "../components/SparkyAvatar";
import { KanbanBoard } from "./swarm/KanbanBoard";
import type {
  BoardMessage,
  SessionView,
  StudioSnapshot,
  SwarmTaskItem,
  TaskStatus,
  TeamMember,
} from "../lib/types";

interface SwarmBoardViewProps {
  snapshot: StudioSnapshot;
  activeSession: SessionView | null;
  onRunSwarm: (objective: string) => Promise<void>;
}

type SwarmSubTab = "kanban" | "overview" | "board" | "members" | "graph";
type GraphMode = "hive" | "mentions";

interface WorkstreamGroup {
  id: string;
  title: string;
  subtitle: string;
  tasks: SwarmTaskItem[];
  doneCount: number;
  runningCount: number;
  waitingCount: number;
  failedCount: number;
  agents: string[];
}

function formatBoardClock(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

function extractRecipient(text: string): string | null {
  const match = text.match(/@([a-zA-Z0-9_-]+)/);
  return match ? match[1] : null;
}

function moodForMemberState(state: string): SparkyMood {
  const s = state.toLowerCase();
  if (s.includes("work") || s.includes("run") || s.includes("mov")) return "monitoring";
  if (s.includes("wait") || s.includes("approv")) return "approval";
  if (s.includes("err") || s.includes("fail")) return "alert";
  if (s.includes("done") || s.includes("complete")) return "done";
  return "idle";
}

function isRetiredState(state: string): boolean {
  const s = state.toLowerCase();
  return s === "retired" || s === "killed" || s === "stopped";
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
      return "bg-sky-400";
  }
}

function hexPoints(cx: number, cy: number, r: number): string {
  const pts: string[] = [];
  for (let i = 0; i < 6; i++) {
    const angle = (Math.PI / 180) * (60 * i);
    pts.push(`${(cx + r * Math.cos(angle)).toFixed(1)},${(cy + r * Math.sin(angle)).toFixed(1)}`);
  }
  return pts.join(" ");
}

function getSurroundingHexPositions(count: number): Array<{ x: number; y: number }> {
  if (count <= 3) {
    return [
      { x: 256, y: 205 },
      { x: 744, y: 205 },
      { x: 500, y: 526 },
    ];
  }
  if (count === 4) {
    return [
      { x: 256, y: 196 },
      { x: 744, y: 196 },
      { x: 256, y: 444 },
      { x: 744, y: 444 },
    ];
  }
  return [
    { x: 258, y: 208 },
    { x: 742, y: 208 },
    { x: 258, y: 432 },
    { x: 742, y: 432 },
    { x: 500, y: 110 },
    { x: 500, y: 530 },
  ];
}

function badgeTintForVariant(variant: SparkyVariant): string {
  switch (variant) {
    case "coordinator":
      return "from-amber-500/25 to-orange-950/60 border-amber-400/35";
    case "violet":
      return "from-violet-500/25 to-violet-950/60 border-violet-400/35";
    case "crimson":
      return "from-rose-500/25 to-rose-950/60 border-rose-400/35";
    case "cobalt":
      return "from-blue-500/25 to-blue-950/60 border-blue-400/35";
    case "cyan":
      return "from-cyan-500/25 to-teal-950/60 border-cyan-400/35";
    case "emerald":
      return "from-emerald-500/25 to-emerald-950/60 border-emerald-400/35";
    case "retired":
      return "from-slate-700/20 to-slate-900/60 border-white/[0.08]";
    default:
      return "from-slate-600/25 to-slate-900/60 border-white/[0.1]";
  }
}

export function SwarmBoardView({
  snapshot,
  activeSession,
  onRunSwarm,
}: SwarmBoardViewProps) {
  const [subTab, setSubTab] = useState<SwarmSubTab>("kanban");
  const [objective, setObjective] = useState("");
  const [agentFilter, setAgentFilter] = useState("");
  const [boardQuery, setBoardQuery] = useState("");
  const [memberQuery, setMemberQuery] = useState("");
  const [tasksExpanded, setTasksExpanded] = useState(false);
  const [retiredExpanded, setRetiredExpanded] = useState(false);
  const [dispatchState, setDispatchState] = useState<"idle" | "running" | "error">("idle");
  const [dispatchError, setDispatchError] = useState<string | null>(null);

  const [graphMode, setGraphMode] = useState<GraphMode>("hive");
  const [playbackLive, setPlaybackLive] = useState(true);
  const [timelineIdx, setTimelineIdx] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [playbackSpeed, setPlaybackSpeed] = useState<1 | 2 | 4>(1);
  const [selectedPodId, setSelectedPodId] = useState<string>("coordinator");
  const [hoveredPodId, setHoveredPodId] = useState<string | null>(null);

  const displayGoalTitle =
    snapshot.goal.title && snapshot.goal.title.trim() !== "DarkHorse Studio"
      ? snapshot.goal.title
      : "DarkHorse";

  const tasks = snapshot.tasks;
  const boardMessages = snapshot.board_messages;
  const members = snapshot.members;

  const doneTasks = tasks.filter((t) => t.status === "done");
  const runningTasks = tasks.filter((t) => t.status === "running");
  const isLiveRunning =
    runningTasks.length > 0 ||
    members.some((m) => m.state.toLowerCase().includes("work") || m.state.toLowerCase().includes("run"));

  const freebuffConnected = snapshot.connectors.some(
    (c) =>
      c.connected &&
      c.provider.kind === "custom" &&
      c.provider.name.toLowerCase().includes("freebuff"),
  );
  const hasHeadlessSwarmProvider = snapshot.connectors.some(
    (c) =>
      c.connected &&
      (c.provider.kind === "anthropic" ||
        c.provider.kind === "open_ai" ||
        c.provider.kind === "open_ai_compatible" ||
        (c.provider.kind === "custom" && c.provider.name.toLowerCase() === "opencode")),
  );

  const maxTimeline = Math.max(0, boardMessages.length - 1);
  const effectiveIdx = playbackLive ? maxTimeline : Math.min(timelineIdx, maxTimeline);

  useEffect(() => {
    if (!playing || boardMessages.length === 0) return;
    const intervalMs = Math.round(900 / playbackSpeed);
    const timer = window.setInterval(() => {
      setPlaybackLive(false);
      setTimelineIdx((prev) => {
        if (prev >= maxTimeline) {
          setPlaying(false);
          setPlaybackLive(true);
          return maxTimeline;
        }
        return prev + 1;
      });
    }, intervalMs);
    return () => window.clearInterval(timer);
  }, [boardMessages.length, maxTimeline, playbackSpeed, playing]);

  const { coordinatorMember, activeTeam, retiredTeam } = useMemo(() => {
    let coord: TeamMember | null = null;
    const active: TeamMember[] = [];
    const retired: TeamMember[] = [];
    for (const m of members) {
      const lower = `${m.name} ${m.role}`.toLowerCase();
      if (!coord && (lower.includes("coord") || lower.includes("master"))) {
        coord = m;
      } else if (isRetiredState(m.state)) {
        retired.push(m);
      } else {
        active.push(m);
      }
    }
    return { coordinatorMember: coord, activeTeam: active, retiredTeam: retired };
  }, [members]);

  const latestMsgByAgent = useMemo(() => {
    const map = new Map<string, BoardMessage>();
    for (const msg of boardMessages) {
      map.set(msg.agent.toLowerCase(), msg);
    }
    return map;
  }, [boardMessages]);

  const workstreams = useMemo<WorkstreamGroup[]>(() => {
    if (tasks.length === 0) {
      if (activeTeam.length === 0 && retiredTeam.length === 0) {
        return [
          {
            id: "explorer",
            title: "Codebase Explorer",
            subtitle: "Maps architecture, files, and dependencies before changes.",
            tasks: [],
            doneCount: 0,
            runningCount: 0,
            waitingCount: 0,
            failedCount: 0,
            agents: ["explorer"],
          },
          {
            id: "implementer",
            title: "Implementer",
            subtitle: "Applies focused changes inside isolated git worktrees.",
            tasks: [],
            doneCount: 0,
            runningCount: 0,
            waitingCount: 0,
            failedCount: 0,
            agents: ["implementer"],
          },
          {
            id: "verifier",
            title: "Verifier & Tests",
            subtitle: "Runs build, clippy, and test gates before merge.",
            tasks: [],
            doneCount: 0,
            runningCount: 0,
            waitingCount: 0,
            failedCount: 0,
            agents: ["verifier"],
          },
        ];
      }
      const byRole = new Map<string, WorkstreamGroup>();
      for (const m of [...activeTeam, ...retiredTeam]) {
        const key = m.role || "Worker";
        const g = byRole.get(key) ?? {
          id: key.toLowerCase(),
          title: key,
          subtitle: m.current_action || "Assigned workstream",
          tasks: [],
          doneCount: 0,
          runningCount: m.state.toLowerCase().includes("work") ? 1 : 0,
          waitingCount: 0,
          failedCount: 0,
          agents: [],
        };
        if (!g.agents.includes(m.name)) g.agents.push(m.name);
        byRole.set(key, g);
      }
      return Array.from(byRole.values()).slice(0, 6);
    }

    const groups = new Map<string, WorkstreamGroup>();
    for (const task of tasks) {
      const key = task.role?.trim() || "Other";
      const existing = groups.get(key) ?? {
        id: key.toLowerCase().replace(/\s+/g, "-"),
        title: key,
        subtitle: task.current_action || task.title,
        tasks: [],
        doneCount: 0,
        runningCount: 0,
        waitingCount: 0,
        failedCount: 0,
        agents: [],
      };
      existing.tasks.push(task);
      if (task.status === "done") existing.doneCount += 1;
      else if (task.status === "running") existing.runningCount += 1;
      else if (task.status === "waiting") existing.waitingCount += 1;
      else if (task.status === "failed") existing.failedCount += 1;
      if (task.agent && !existing.agents.includes(task.agent)) {
        existing.agents.push(task.agent);
      }
      groups.set(key, existing);
    }
    return Array.from(groups.values()).slice(0, 6);
  }, [activeTeam, retiredTeam, tasks]);

  const uniqueAgents = useMemo(() => {
    const set = new Set<string>();
    for (const m of members) set.add(m.name);
    for (const msg of boardMessages) set.add(msg.agent);
    return Array.from(set);
  }, [boardMessages, members]);

  const filteredBoard = useMemo(
    () =>
      boardMessages.filter(
        (m) =>
          (!agentFilter || m.agent === agentFilter) &&
          (!boardQuery.trim() ||
            m.text.toLowerCase().includes(boardQuery.toLowerCase()) ||
            m.agent.toLowerCase().includes(boardQuery.toLowerCase())),
      ),
    [agentFilter, boardMessages, boardQuery],
  );

  const filteredActiveTeam = useMemo(() => {
    const q = memberQuery.trim().toLowerCase();
    if (!q) return activeTeam;
    return activeTeam.filter(
      (m) =>
        m.name.toLowerCase().includes(q) ||
        m.role.toLowerCase().includes(q) ||
        m.model.toLowerCase().includes(q) ||
        m.current_action.toLowerCase().includes(q),
    );
  }, [activeTeam, memberQuery]);

  const filteredRetiredTeam = useMemo(() => {
    const q = memberQuery.trim().toLowerCase();
    if (!q) return retiredTeam;
    return retiredTeam.filter(
      (m) =>
        m.name.toLowerCase().includes(q) ||
        m.role.toLowerCase().includes(q) ||
        m.current_action.toLowerCase().includes(q),
    );
  }, [memberQuery, retiredTeam]);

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

  const activeScrubMsg: BoardMessage | null =
    boardMessages.length > 0 ? boardMessages[effectiveIdx] ?? null : null;
  const activeScrubRecipient = activeScrubMsg ? extractRecipient(activeScrubMsg.text) : null;

  const scrubbedMessages = useMemo(
    () => (boardMessages.length > 0 ? boardMessages.slice(0, effectiveIdx + 1) : []),
    [boardMessages, effectiveIdx],
  );

  const HIVE_W = 1000;
  const HIVE_H = 640;
  const HEX_CENTER = { x: 500, y: 320 };
  const COORD_HEX_RADIUS = 112;
  const POD_HEX_RADIUS = 104;
  const visibleWorkstreams = workstreams.slice(0, 6);
  const surroundingPositions = getSurroundingHexPositions(visibleWorkstreams.length);

  const mentionGraph = useMemo(() => {
    const names =
      uniqueAgents.length > 0
        ? uniqueAgents.slice(0, 8)
        : ["coordinator", "explorer", "implementer", "verifier"];
    const coordIdx = names.findIndex(
      (n) => n.toLowerCase().includes("coord") || n.toLowerCase().includes("master"),
    );
    const ordered =
      coordIdx >= 0
        ? [names[coordIdx], ...names.filter((_, i) => i !== coordIdx)]
        : names;
    const cx = 500;
    const cy = 280;
    const orbitRx = 310;
    const orbitRy = 185;

    const nodes = ordered.map((agentName, idx) => {
      if (idx === 0 && coordIdx >= 0) {
        return { name: agentName, x: cx, y: cy, isCenter: true };
      }
      const ringCount = coordIdx >= 0 ? Math.max(1, ordered.length - 1) : ordered.length;
      const ringIdx = coordIdx >= 0 ? idx - 1 : idx;
      const angle = (Math.PI * 2 * ringIdx) / ringCount - Math.PI / 2;
      return {
        name: agentName,
        x: Math.round(cx + orbitRx * Math.cos(angle)),
        y: Math.round(cy + orbitRy * Math.sin(angle)),
        isCenter: false,
      };
    });

    const nodeByLower = new Map(nodes.map((n) => [n.name.toLowerCase(), n]));
    const edgeMap = new Map<string, { from: string; to: string; count: number }>();

    for (const msg of scrubbedMessages) {
      const fromLower = msg.agent.toLowerCase();
      const recipient = extractRecipient(msg.text);
      if (!recipient) continue;
      const toLower = recipient.toLowerCase();
      if (fromLower === toLower) continue;
      if (!nodeByLower.has(fromLower) || !nodeByLower.has(toLower)) continue;
      const key = `${fromLower}->${toLower}`;
      const existing = edgeMap.get(key);
      if (existing) {
        existing.count += 1;
      } else {
        edgeMap.set(key, { from: fromLower, to: toLower, count: 1 });
      }
    }

    return { nodes, nodeByLower, edges: Array.from(edgeMap.values()) };
  }, [scrubbedMessages, uniqueAgents]);

  const coordLatestMsg =
    latestMsgByAgent.get("coordinator") ??
    (coordinatorMember ? latestMsgByAgent.get(coordinatorMember.name.toLowerCase()) : undefined);

  const inspectedPodId = hoveredPodId ?? selectedPodId;
  const inspectedWorkstream = visibleWorkstreams.find((ws) => ws.id === inspectedPodId) ?? null;
  const inspectedLatestMsg = useMemo(() => {
    if (!inspectedWorkstream) return coordLatestMsg ?? boardMessages[boardMessages.length - 1];
    for (let i = scrubbedMessages.length - 1; i >= 0; i--) {
      const m = scrubbedMessages[i];
      if (
        inspectedWorkstream.agents.some((a) => a.toLowerCase() === m.agent.toLowerCase()) ||
        inspectedWorkstream.agents.some((a) =>
          m.text.toLowerCase().includes(`@${a.toLowerCase()}`),
        )
      ) {
        return m;
      }
    }
    for (const a of inspectedWorkstream.agents) {
      const msg = latestMsgByAgent.get(a.toLowerCase());
      if (msg) return msg;
    }
    return undefined;
  }, [boardMessages, coordLatestMsg, inspectedWorkstream, latestMsgByAgent, scrubbedMessages]);

  return (
    <div className="flex h-full w-full flex-col bg-[#0b0c10] text-[#ECEEF2]">
      <div className="shrink-0 border-b border-white/[0.07] bg-[#0e1015] px-6 pt-4">
        <div className="flex items-center justify-between gap-4">
          <h1 className="truncate text-[16px] font-semibold tracking-tight text-white">
            {displayGoalTitle}
          </h1>
          <div className="flex items-center gap-2 text-[12px]">
            <span
              className={`h-2 w-2 rounded-full ${
                isLiveRunning ? "animate-pulse bg-emerald-400" : "bg-emerald-500/70"
              }`}
            />
            <span className="font-medium text-emerald-300">
              {isLiveRunning ? "Live" : "Ready"}
            </span>
          </div>
        </div>

        <div className="mt-3 flex items-center gap-6" role="tablist" aria-label="Swarm views">
          {(
            [
              ["kanban", "Kanban", null],
              ["overview", "Overview", null],
              ["board", "Feed", boardMessages.length],
              ["members", "Members", members.length],
              ["graph", "Graph", null],
            ] as [SwarmSubTab, string, number | null][]
          ).map(([id, label, count]) => {
            const active = subTab === id;
            return (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => setSubTab(id)}
                className={`relative flex items-center gap-1.5 pb-2.5 text-[13px] font-medium transition ${
                  active ? "text-white" : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <span>{label}</span>
                {count !== null && (
                  <span className="font-mono text-[12px] text-slate-500">{count}</span>
                )}
                {active && (
                  <span className="absolute right-0 bottom-0 left-0 h-[2px] rounded-full bg-white" />
                )}
              </button>
            );
          })}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <div className="w-full space-y-5">
          {subTab === "kanban" && (
            <KanbanBoard projectId={activeSession?.session.project_id} />
          )}
          {subTab === "overview" && (
            <>
              <section className="rounded-xl border border-white/[0.08] bg-[#14161c] p-5">
                <div className="text-[10.5px] font-semibold uppercase tracking-widest text-slate-500">
                  GOAL
                </div>
                <h2 className="mt-1 text-[17px] font-semibold tracking-tight text-white">
                  {displayGoalTitle}
                </h2>
                <p className="mt-1 text-[13px] text-slate-400">{snapshot.goal.subtitle}</p>
                {activeSession && (
                  <div className="mt-1.5 font-mono text-[11px] text-slate-500">
                    Session {activeSession.session.id} · {activeSession.threads.length} thread
                    {activeSession.threads.length === 1 ? "" : "s"}
                  </div>
                )}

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
                    placeholder="Dispatch a multi-agent swarm objective (or run /swarm <goal> in chat)…"
                    aria-label="Swarm objective"
                    className="min-w-0 flex-1 rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-2 text-[13px] text-white outline-none placeholder:text-slate-500 focus:border-indigo-400/60 disabled:opacity-50"
                  />
                  <button
                    type="button"
                    disabled={!objective.trim() || dispatchState === "running"}
                    onClick={() => void handleDispatchSwarm()}
                    className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-white px-3.5 py-2 text-[13px] font-semibold text-[#0b0c10] transition hover:bg-slate-200 disabled:opacity-40"
                  >
                    <Play className="h-3.5 w-3.5" />
                    <span>{dispatchState === "running" ? "Starting…" : "Run Swarm"}</span>
                  </button>
                </div>

                {dispatchState === "error" && dispatchError && (
                  <div
                    role="alert"
                    className="mt-2.5 rounded-lg border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-[12px] text-rose-200"
                  >
                    Swarm dispatch failed: {dispatchError}
                  </div>
                )}

                {freebuffConnected && (
                  <div className="mt-2.5 rounded-lg border border-amber-500/25 bg-amber-500/[0.06] px-3 py-1.5 text-[11.5px] text-amber-200/90">
                    <strong>Note on Freebuff:</strong> Freebuff CLI only supports interactive
                    terminal sessions (ad-supported 1h blocks, no headless API).{" "}
                    {hasHeadlessSwarmProvider
                      ? "DarkHorse Swarm automatically dispatches parallel Sparky workers on your connected Claude, OpenAI, OpenCode, or Local provider instead."
                      : "Connect Claude, OpenAI, OpenCode, or a Local model in Connectors to run parallel Swarm workers."}
                  </div>
                )}
              </section>

              <section className="overflow-hidden rounded-xl border border-white/[0.08] bg-[#14161c]">
                <button
                  type="button"
                  onClick={() => setTasksExpanded((prev) => !prev)}
                  className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition hover:bg-white/[0.02]"
                >
                  <div className="flex items-center gap-2.5">
                    <CheckCircle2
                      className={`h-4 w-4 ${
                        tasks.length > 0 && doneTasks.length === tasks.length
                          ? "text-emerald-400"
                          : "text-slate-500"
                      }`}
                    />
                    <span className="text-[13px] font-medium text-white">
                      {doneTasks.length} of {tasks.length} tasks done
                    </span>
                    {runningTasks.length > 0 && (
                      <span className="rounded-full bg-sky-500/15 px-2 py-0.5 text-[11px] font-medium text-sky-300">
                        {runningTasks.length} running
                      </span>
                    )}
                  </div>
                  <ChevronDown
                    className={`h-4 w-4 text-slate-400 transition ${
                      tasksExpanded ? "rotate-180" : ""
                    }`}
                  />
                </button>
                {tasksExpanded && (
                  <div className="divide-y divide-white/[0.06] border-t border-white/[0.07]">
                    {tasks.length === 0 ? (
                      <div className="px-4 py-4 text-center text-[12px] text-slate-500">
                        No swarm tasks queued yet. Enter an objective above or use{" "}
                        <span className="font-mono text-slate-300">/swarm &lt;goal&gt;</span>.
                      </div>
                    ) : (
                      tasks.map((task) => (
                        <div
                          key={task.id}
                          className="flex items-center justify-between gap-3 px-4 py-2.5 text-[12.5px]"
                        >
                          <div className="flex min-w-0 items-center gap-2.5">
                            <span
                              className={`h-2 w-2 shrink-0 rounded-full ${statusDotClass(task.status)}`}
                            />
                            <div className="min-w-0">
                              <div className="truncate font-medium text-white">{task.title}</div>
                              <div className="truncate text-[11.5px] text-slate-400">
                                {task.current_action}
                              </div>
                            </div>
                          </div>
                          <span className="shrink-0 font-mono text-[11px] text-slate-400">
                            @{task.agent}
                          </span>
                        </div>
                      ))
                    )}
                  </div>
                )}
              </section>

              <section className="space-y-2.5">
                <h2 className="text-[12.5px] font-semibold text-slate-300">Threads</h2>
                <div className="space-y-2">
                  {workstreams.map((ws) => {
                    const total = ws.tasks.length;
                    const allDone = total > 0 && ws.doneCount === total;
                    const pct = total > 0 ? Math.round((ws.doneCount / total) * 100) : 0;
                    const stateLabel =
                      ws.failedCount > 0
                        ? "Attention"
                        : ws.runningCount > 0
                          ? "Running"
                          : allDone
                            ? "Done"
                            : "Ready";
                    return (
                      <button
                        key={ws.id}
                        type="button"
                        onClick={() => setSubTab("graph")}
                        className="flex w-full items-center justify-between gap-4 rounded-xl border border-white/[0.08] bg-[#14161c] px-4 py-3 text-left transition hover:border-white/[0.16] hover:bg-[#181b23]"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <span
                              className={`h-2 w-2 shrink-0 rounded-full ${
                                ws.failedCount > 0
                                  ? "bg-rose-400"
                                  : ws.runningCount > 0
                                    ? "animate-pulse bg-sky-400"
                                    : allDone
                                      ? "bg-emerald-400"
                                      : "bg-slate-500"
                              }`}
                            />
                            <span className="truncate text-[13.5px] font-semibold text-white">
                              {ws.title}
                            </span>
                            <span className="text-[11.5px] text-slate-400">{stateLabel}</span>
                          </div>
                          <p className="mt-1 truncate pl-4 text-[12px] text-slate-400">
                            {ws.subtitle}
                          </p>
                        </div>
                        <div className="flex shrink-0 items-center gap-2.5">
                          <div className="h-1.5 w-14 overflow-hidden rounded-full bg-white/[0.08]">
                            <div
                              className={`h-full rounded-full transition-all ${
                                allDone ? "bg-emerald-400" : "bg-sky-400"
                              }`}
                              style={{ width: `${pct}%` }}
                            />
                          </div>
                          <span className="font-mono text-[11.5px] text-slate-400">
                            {ws.doneCount}/{total}
                          </span>
                          <ChevronRight className="h-3.5 w-3.5 text-slate-500" />
                        </div>
                      </button>
                    );
                  })}
                </div>
              </section>

              <section className="space-y-3">
                <h2 className="text-[12.5px] font-semibold text-slate-300">The team</h2>

                <button
                  type="button"
                  onClick={() => {
                    setAgentFilter("coordinator");
                    setSubTab("board");
                  }}
                  className="flex w-full items-center gap-3.5 rounded-xl border border-white/[0.08] bg-[#14161c] p-3.5 text-left transition hover:border-amber-400/35 hover:bg-[#181b23]"
                >
                  <div className="flex h-14 w-14 shrink-0 items-center justify-center rounded-xl border border-amber-400/35 bg-gradient-to-br from-amber-500/20 to-orange-950/60">
                    <SparkyAvatar
                      variant="coordinator"
                      mood={isLiveRunning ? "monitoring" : "idle"}
                      className="h-13 w-13"
                      enableGlow
                    />
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span className="text-[14px] font-semibold text-white">Coordinator</span>
                      {coordinatorMember?.model && (
                        <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10.5px] text-slate-400">
                          {coordinatorMember.model}
                        </span>
                      )}
                    </div>
                    <p className="mt-0.5 truncate text-[12.5px] text-slate-400">
                      {coordLatestMsg?.text ||
                        coordinatorMember?.current_action ||
                        "Orchestrating tasks, worktrees, and worker Sparkys across the board."}
                    </p>
                  </div>
                </button>

                <div className="flex flex-wrap items-start gap-3">
                  <button
                    type="button"
                    onClick={() => {
                      setAgentFilter("");
                      setSubTab("board");
                    }}
                    className="group flex flex-col items-center gap-1.5"
                  >
                    <div className="grid h-14 w-14 grid-cols-2 grid-rows-2 place-items-center rounded-xl border-2 border-white/80 bg-[#14161c] p-1 transition group-hover:scale-105">
                      <SparkyAvatar variant="violet" className="h-5 w-5" />
                      <SparkyAvatar variant="crimson" className="h-5 w-5" />
                      <SparkyAvatar variant="cobalt" className="h-5 w-5" />
                      <SparkyAvatar variant="cyan" className="h-5 w-5" />
                    </div>
                    <span className="text-[11px] font-medium text-white">All</span>
                  </button>

                  {(activeTeam.length > 0
                    ? activeTeam
                    : [
                        { id: "exp", name: "explorer", role: "Explorer", model: "", state: "idle", current_action: "", steps_used: 0, steps_budget: 0, tokens_used: 0, tokens_budget: 0 },
                        { id: "imp", name: "implementer", role: "Implementer", model: "", state: "idle", current_action: "", steps_used: 0, steps_budget: 0, tokens_used: 0, tokens_budget: 0 },
                        { id: "ver", name: "verifier", role: "Verifier", model: "", state: "idle", current_action: "", steps_used: 0, steps_budget: 0, tokens_used: 0, tokens_budget: 0 },
                      ]
                  ).map((member) => {
                    const variant = sparkyVariantForAgent(member.name, member.role, member.state);
                    const mood = moodForMemberState(member.state);
                    return (
                      <button
                        key={member.id}
                        type="button"
                        onClick={() => {
                          setAgentFilter(member.name);
                          setSubTab("board");
                        }}
                        title={`@${member.name} · ${member.role} (${member.state})`}
                        className="group flex flex-col items-center gap-1.5"
                      >
                        <div
                          className={`relative flex h-14 w-14 items-center justify-center rounded-xl border bg-gradient-to-br transition group-hover:scale-105 ${badgeTintForVariant(variant)}`}
                        >
                          <SparkyAvatar variant={variant} mood={mood} className="h-12 w-12" />
                          {mood === "monitoring" && (
                            <span className="absolute top-1 right-1 h-2 w-2 animate-pulse rounded-full bg-emerald-400" />
                          )}
                        </div>
                        <span className="max-w-[64px] truncate text-[11px] text-slate-400 group-hover:text-white">
                          @{member.name}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </section>
            </>
          )}

          {subTab === "board" && (
            <section className="space-y-3">
              <div className="flex flex-wrap items-center gap-2">
                <div className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-white/[0.08] bg-[#14161c] px-3 py-2">
                  <Search className="h-4 w-4 shrink-0 text-slate-500" />
                  <input
                    type="text"
                    value={boardQuery}
                    onChange={(e) => setBoardQuery(e.target.value)}
                    placeholder="Search board posts, @mentions, or files…"
                    className="w-full bg-transparent text-[13px] text-white outline-none placeholder:text-slate-500"
                  />
                </div>
                <div className="flex items-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#14161c] px-2.5 py-1.5">
                  <Filter className="h-3.5 w-3.5 text-slate-500" />
                  <select
                    value={agentFilter}
                    onChange={(e) => setAgentFilter(e.target.value)}
                    aria-label="Filter by member"
                    className="bg-transparent text-[12.5px] text-slate-200 outline-none"
                  >
                    <option value="" className="bg-[#14161c]">
                      All members
                    </option>
                    {uniqueAgents.map((a) => (
                      <option key={a} value={a} className="bg-[#14161c]">
                        @{a}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {filteredBoard.length === 0 ? (
                <div className="rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] p-10 text-center text-[13px] text-slate-500">
                  No board messages yet. Run a swarm objective to see Sparky workers coordinate live here.
                </div>
              ) : (
                <div className="space-y-1.5">
                  {filteredBoard.map((msg) => {
                    const recipient = extractRecipient(msg.text);
                    const variant = sparkyVariantForAgent(msg.agent, msg.role);
                    return (
                      <div
                        key={msg.seq}
                        className="flex items-start gap-3 rounded-xl border border-transparent px-3.5 py-3 transition hover:border-white/[0.08] hover:bg-[#14161c]"
                      >
                        <div
                          className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border bg-gradient-to-br ${badgeTintForVariant(variant)}`}
                        >
                          <SparkyAvatar variant={variant} className="h-7 w-7" />
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center justify-between gap-2">
                            <div className="flex items-center gap-1.5 text-[12.5px]">
                              <span className="font-semibold text-white">@{msg.agent}</span>
                              {recipient && (
                                <>
                                  <span className="text-slate-500">→</span>
                                  <span className="font-medium text-slate-300">@{recipient}</span>
                                </>
                              )}
                            </div>
                            <span className="shrink-0 font-mono text-[11px] text-slate-500">
                              #{msg.seq} · {formatBoardClock(msg.timestamp)}
                            </span>
                          </div>
                          <div className="mt-1 whitespace-pre-wrap text-[13px] leading-relaxed text-slate-300">
                            {renderWithMentions(msg.text)}
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          )}

          {subTab === "members" && (
            <section className="space-y-4">
              <div className="flex items-center gap-2 rounded-lg border border-white/[0.08] bg-[#14161c] px-3 py-2">
                <Search className="h-4 w-4 shrink-0 text-slate-500" />
                <input
                  type="text"
                  value={memberQuery}
                  onChange={(e) => setMemberQuery(e.target.value)}
                  placeholder="Search members…"
                  className="w-full bg-transparent text-[13px] text-white outline-none placeholder:text-slate-500"
                />
              </div>

              <div className="flex items-start gap-3.5 rounded-xl border border-white/[0.08] bg-[#14161c] p-3.5">
                <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl border border-amber-400/35 bg-gradient-to-br from-amber-500/20 to-orange-950/60">
                  <SparkyAvatar
                    variant="coordinator"
                    mood={isLiveRunning ? "monitoring" : "idle"}
                    className="h-11 w-11"
                    enableGlow
                  />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className="text-[13.5px] font-semibold text-white">
                        @{coordinatorMember?.name || "coordinator"}
                      </span>
                      <span className="text-[12px] text-slate-400">Coordinator</span>
                    </div>
                    <span className="font-mono text-[11.5px] text-slate-500">
                      {coordinatorMember?.model || "default"}
                      {coordLatestMsg ? ` · #${coordLatestMsg.seq}` : ""}
                    </span>
                  </div>
                  <p className="mt-1 text-[12.5px] text-slate-400">
                    {coordLatestMsg?.text ||
                      coordinatorMember?.current_action ||
                      "Coordinating swarm workers and verifying completion."}
                  </p>
                </div>
              </div>

              <div className="space-y-2">
                <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                  TEAM {filteredActiveTeam.length}
                </div>
                {filteredActiveTeam.length === 0 ? (
                  <div className="rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] p-6 text-center text-[12.5px] text-slate-500">
                    No active worker Sparkys yet. Dispatch a swarm objective to spawn workers.
                  </div>
                ) : (
                  <div className="space-y-2">
                    {filteredActiveTeam.map((m) => {
                      const variant = sparkyVariantForAgent(m.name, m.role, m.state);
                      const mood = moodForMemberState(m.state);
                      const lastMsg = latestMsgByAgent.get(m.name.toLowerCase());
                      return (
                        <div
                          key={m.id}
                          className="flex items-start gap-3.5 rounded-xl border border-white/[0.08] bg-[#14161c] p-3.5 transition hover:border-white/[0.15]"
                        >
                          <div
                            className={`flex h-12 w-12 shrink-0 items-center justify-center rounded-xl border bg-gradient-to-br ${badgeTintForVariant(variant)}`}
                          >
                            <SparkyAvatar variant={variant} mood={mood} className="h-11 w-11" />
                          </div>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center justify-between gap-2">
                              <div className="flex min-w-0 items-center gap-2">
                                <span className="truncate text-[13.5px] font-semibold text-white">
                                  @{m.name}
                                </span>
                                <span className="truncate text-[12px] text-slate-400">
                                  {m.role}
                                </span>
                              </div>
                              {m.model && (
                                <span className="shrink-0 font-mono text-[11.5px] text-slate-500">
                                  {m.model}
                                  {lastMsg ? ` · #${lastMsg.seq}` : ""}
                                </span>
                              )}
                            </div>
                            <p className="mt-1 line-clamp-2 text-[12.5px] text-slate-400">
                              {lastMsg?.text || m.current_action || "Idle"}
                            </p>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              {filteredRetiredTeam.length > 0 && (
                <div className="border-t border-white/[0.07] pt-3">
                  <button
                    type="button"
                    onClick={() => setRetiredExpanded((prev) => !prev)}
                    className="flex w-full items-center justify-between py-1 text-[11px] font-semibold uppercase tracking-wider text-slate-500 hover:text-slate-300"
                  >
                    <span>RETIRED {filteredRetiredTeam.length}</span>
                    <ChevronDown
                      className={`h-4 w-4 transition ${retiredExpanded ? "rotate-180" : ""}`}
                    />
                  </button>
                  {retiredExpanded && (
                    <div className="mt-2 space-y-2">
                      {filteredRetiredTeam.map((m) => (
                        <div
                          key={m.id}
                          className="flex items-center gap-3 rounded-xl border border-white/[0.06] bg-[#11131a] p-3 opacity-75"
                        >
                          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg border border-white/[0.08] bg-[#14161c]">
                            <SparkyAvatar variant="retired" mood="idle" className="h-9 w-9" />
                          </div>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-[13px] font-medium text-slate-300">
                                @{m.name}
                              </span>
                              <span className="font-mono text-[11px] text-slate-500">
                                {m.state}
                              </span>
                            </div>
                            <div className="truncate text-[12px] text-slate-500">
                              {m.current_action || m.role}
                            </div>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </section>
          )}

          {subTab === "graph" && (
            <section className="space-y-4">
              <div className="space-y-2 rounded-xl border border-white/[0.08] bg-[#14161c] p-3.5">
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      setPlaying(false);
                      setPlaybackLive(false);
                      setTimelineIdx(0);
                    }}
                    disabled={boardMessages.length === 0}
                    title="Jump to start"
                    className="rounded p-1 text-slate-400 transition hover:bg-white/[0.06] hover:text-white disabled:opacity-35"
                  >
                    <SkipBack className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setPlaying(false);
                      setPlaybackLive(false);
                      setTimelineIdx(Math.max(0, effectiveIdx - 1));
                    }}
                    disabled={boardMessages.length === 0 || effectiveIdx <= 0}
                    title="Previous post"
                    className="rounded p-1 text-slate-400 transition hover:bg-white/[0.06] hover:text-white disabled:opacity-35"
                  >
                    <ChevronLeft className="h-4 w-4" />
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      if (!playing && effectiveIdx >= maxTimeline) {
                        setPlaybackLive(false);
                        setTimelineIdx(0);
                      }
                      setPlaying((prev) => !prev);
                    }}
                    disabled={boardMessages.length === 0}
                    title={playing ? "Pause replay" : "Play timeline"}
                    className="flex h-7 w-7 items-center justify-center rounded-md bg-[#262A32] text-white transition hover:bg-[#323742] disabled:opacity-35"
                  >
                    {playing ? <Pause className="h-3.5 w-3.5" /> : <Play className="h-3.5 w-3.5" />}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setPlaying(false);
                      setPlaybackLive(false);
                      setTimelineIdx(Math.min(maxTimeline, effectiveIdx + 1));
                    }}
                    disabled={boardMessages.length === 0 || effectiveIdx >= maxTimeline}
                    title="Next post"
                    className="rounded p-1 text-slate-400 transition hover:bg-white/[0.06] hover:text-white disabled:opacity-35"
                  >
                    <ChevronRight className="h-4 w-4" />
                  </button>

                  <input
                    type="range"
                    min={0}
                    max={maxTimeline}
                    value={effectiveIdx}
                    disabled={boardMessages.length === 0}
                    onChange={(e) => {
                      setPlaying(false);
                      setPlaybackLive(Number(e.target.value) >= maxTimeline);
                      setTimelineIdx(Number(e.target.value));
                    }}
                    aria-label="Swarm timeline scrubber"
                    className="mx-2 flex-1 accent-white"
                  />

                  <button
                    type="button"
                    onClick={() => {
                      setPlaying(false);
                      setPlaybackLive(true);
                      setTimelineIdx(maxTimeline);
                    }}
                    className={`inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-[12px] font-medium transition ${
                      playbackLive ? "text-emerald-300" : "text-slate-400 hover:text-white"
                    }`}
                  >
                    <span
                      className={`h-2 w-2 rounded-full ${
                        playbackLive ? "bg-emerald-400" : "bg-slate-600"
                      }`}
                    />
                    <span>Live</span>
                  </button>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-[12px] text-slate-400">
                  <span>
                    <strong className="text-white">{boardMessages.length}</strong> posts
                    {activeScrubMsg
                      ? ` · #${activeScrubMsg.seq} @${activeScrubMsg.agent}${activeScrubRecipient ? ` → @${activeScrubRecipient}` : ""}`
                      : ""}
                  </span>
                  <div className="flex items-center gap-2">
                    <div className="flex rounded-lg border border-white/[0.08] bg-[#0b0c10] p-0.5 text-[11.5px]">
                      <button
                        type="button"
                        onClick={() => setGraphMode("hive")}
                        className={`rounded-md px-2.5 py-1 font-medium transition ${
                          graphMode === "hive"
                            ? "bg-[#262A32] text-white"
                            : "text-slate-400 hover:text-white"
                        }`}
                      >
                        Hive
                      </button>
                      <button
                        type="button"
                        onClick={() => setGraphMode("mentions")}
                        className={`rounded-md px-2.5 py-1 font-medium transition ${
                          graphMode === "mentions"
                            ? "bg-[#262A32] text-white"
                            : "text-slate-400 hover:text-white"
                        }`}
                      >
                        Mentions
                      </button>
                    </div>
                    <select
                      value={playbackSpeed}
                      onChange={(e) => setPlaybackSpeed(Number(e.target.value) as 1 | 2 | 4)}
                      aria-label="Replay speed"
                      className="rounded-md border border-white/[0.08] bg-[#0b0c10] px-2 py-1 font-mono text-[11.5px] text-slate-300 outline-none"
                    >
                      <option value={1}>1x</option>
                      <option value={2}>2x</option>
                      <option value={4}>4x</option>
                    </select>
                  </div>
                </div>
              </div>

              <div className="relative overflow-hidden rounded-2xl border border-white/[0.09] bg-[#07090e] shadow-[0_18px_50px_rgba(0,0,0,0.55)]">
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0"
                  style={{
                    backgroundImage:
                      "radial-gradient(circle at 50% 48%, rgba(56, 189, 248, 0.08), rgba(7, 9, 14, 0) 58%), linear-gradient(rgba(148, 163, 184, 0.045) 1px, transparent 1px), linear-gradient(90deg, rgba(148, 163, 184, 0.045) 1px, transparent 1px)",
                    backgroundSize: "100% 100%, 28px 28px, 28px 28px",
                  }}
                />
                <span className="pointer-events-none absolute top-3 left-3 h-3 w-3 border-t border-l border-cyan-400/35" />
                <span className="pointer-events-none absolute top-3 right-3 h-3 w-3 border-t border-r border-cyan-400/35" />
                <span className="pointer-events-none absolute bottom-3 left-3 h-3 w-3 border-b border-l border-cyan-400/35" />
                <span className="pointer-events-none absolute right-3 bottom-3 h-3 w-3 border-r border-b border-cyan-400/35" />

                <div className="relative p-4 sm:p-5">
                  {graphMode === "hive" ? (
                    <div className="relative mx-auto aspect-[1000/640] w-full max-w-[1060px]">
                      <svg
                        viewBox={`0 0 ${HIVE_W} ${HIVE_H}`}
                        className="block h-full w-full select-none"
                        role="img"
                        aria-label="Sparky Swarm Hive Graph"
                      >
                        <defs>
                          <filter id="dh-glow-amber" x="-30%" y="-30%" width="160%" height="160%">
                            <feGaussianBlur stdDeviation="4.5" result="blur" />
                            <feMerge>
                              <feMergeNode in="blur" />
                              <feMergeNode in="SourceGraphic" />
                            </feMerge>
                          </filter>
                          <filter id="dh-glow-cyan" x="-35%" y="-35%" width="170%" height="170%">
                            <feGaussianBlur stdDeviation="4" result="blur" />
                            <feMerge>
                              <feMergeNode in="blur" />
                              <feMergeNode in="SourceGraphic" />
                            </feMerge>
                          </filter>
                          <filter id="dh-glow-emerald" x="-30%" y="-30%" width="160%" height="160%">
                            <feGaussianBlur stdDeviation="3.5" result="blur" />
                            <feMerge>
                              <feMergeNode in="blur" />
                              <feMergeNode in="SourceGraphic" />
                            </feMerge>
                          </filter>
                          <filter id="dh-glow-rose" x="-30%" y="-30%" width="160%" height="160%">
                            <feGaussianBlur stdDeviation="3.5" result="blur" />
                            <feMerge>
                              <feMergeNode in="blur" />
                              <feMergeNode in="SourceGraphic" />
                            </feMerge>
                          </filter>
                          <linearGradient id="dh-hex-coord" x1="0%" y1="0%" x2="100%" y2="100%">
                            <stop offset="0%" stopColor="#1e1912" />
                            <stop offset="55%" stopColor="#12151f" />
                            <stop offset="100%" stopColor="#0d1017" />
                          </linearGradient>
                          <linearGradient id="dh-hex-pod" x1="0%" y1="0%" x2="100%" y2="100%">
                            <stop offset="0%" stopColor="#171b26" />
                            <stop offset="100%" stopColor="#0d1017" />
                          </linearGradient>
                          <linearGradient id="dh-hex-pod-active" x1="0%" y1="0%" x2="100%" y2="100%">
                            <stop offset="0%" stopColor="#1a2436" />
                            <stop offset="100%" stopColor="#0f1420" />
                          </linearGradient>
                        </defs>

                        {visibleWorkstreams.map((ws, idx) => {
                          const pos = surroundingPositions[idx];
                          if (!pos) return null;
                          const allDone = ws.tasks.length > 0 && ws.doneCount === ws.tasks.length;
                          const agentSet = new Set(ws.agents.map((a) => a.toLowerCase()));
                          const senderInPod = Boolean(
                            activeScrubMsg && agentSet.has(activeScrubMsg.agent.toLowerCase()),
                          );
                          const recipientInPod = Boolean(
                            activeScrubRecipient && agentSet.has(activeScrubRecipient.toLowerCase()),
                          );
                          const isMsgPulse = senderInPod || recipientInPod;
                          const isWaiting = ws.waitingCount > 0;
                          const isRunning = ws.runningCount > 0;
                          const isHighlighted = inspectedPodId === ws.id;

                          const strokeColor = isMsgPulse
                            ? "#38BDF8"
                            : ws.failedCount > 0
                              ? "#FB7185"
                              : isWaiting
                                ? "#F59E0B"
                                : allDone
                                  ? "#34D399"
                                  : isRunning
                                    ? "#38BDF8"
                                    : isHighlighted
                                      ? "rgba(148, 163, 184, 0.5)"
                                      : "rgba(148, 163, 184, 0.2)";

                          const pulsePath = senderInPod
                            ? `M ${pos.x} ${pos.y} L ${HEX_CENTER.x} ${HEX_CENTER.y}`
                            : `M ${HEX_CENTER.x} ${HEX_CENTER.y} L ${pos.x} ${pos.y}`;

                          return (
                            <g key={`edge-${ws.id}`}>
                              <line
                                x1={HEX_CENTER.x}
                                y1={HEX_CENTER.y}
                                x2={pos.x}
                                y2={pos.y}
                                stroke="rgba(15, 23, 42, 0.9)"
                                strokeWidth={6}
                                strokeLinecap="round"
                              />
                              <line
                                x1={HEX_CENTER.x}
                                y1={HEX_CENTER.y}
                                x2={pos.x}
                                y2={pos.y}
                                stroke={strokeColor}
                                strokeWidth={isMsgPulse ? 2.6 : isHighlighted || isRunning ? 2 : 1.5}
                                strokeDasharray={isWaiting ? "7 5" : undefined}
                                filter={isMsgPulse || isRunning ? "url(#dh-glow-cyan)" : undefined}
                                strokeLinecap="round"
                              />
                              {isMsgPulse ? (
                                <>
                                  <circle
                                    r="5"
                                    fill="#7DD3FC"
                                    filter="url(#dh-glow-cyan)"
                                  >
                                    <animateMotion
                                      dur="1.35s"
                                      repeatCount="indefinite"
                                      path={pulsePath}
                                    />
                                  </circle>
                                  <circle r="2.2" fill="#FFFFFF">
                                    <animateMotion
                                      dur="1.35s"
                                      repeatCount="indefinite"
                                      path={pulsePath}
                                    />
                                  </circle>
                                </>
                              ) : isRunning ? (
                                <circle r="3" fill="#38BDF8" opacity="0.85">
                                  <animateMotion
                                    dur="2.4s"
                                    repeatCount="indefinite"
                                    path={pulsePath}
                                  />
                                </circle>
                              ) : null}
                            </g>
                          );
                        })}

                        {(() => {
                          const allSwarmDone = tasks.length > 0 && doneTasks.length === tasks.length;
                          const coordSelected = inspectedPodId === "coordinator";
                          const coordStroke = allSwarmDone ? "#34D399" : "#FBBF24";
                          return (
                            <g
                              className="cursor-pointer"
                              onClick={() => setSelectedPodId("coordinator")}
                              onMouseEnter={() => setHoveredPodId("coordinator")}
                              onMouseLeave={() => setHoveredPodId(null)}
                            >
                              <polygon
                                points={hexPoints(HEX_CENTER.x, HEX_CENTER.y, COORD_HEX_RADIUS + 5)}
                                fill="none"
                                stroke={coordStroke}
                                strokeOpacity={coordSelected ? 0.35 : 0.14}
                                strokeWidth="1.5"
                              />
                              <polygon
                                points={hexPoints(HEX_CENTER.x, HEX_CENTER.y, COORD_HEX_RADIUS)}
                                fill="url(#dh-hex-coord)"
                                stroke={coordStroke}
                                strokeWidth={coordSelected ? 2.8 : 2.1}
                                filter={allSwarmDone ? "url(#dh-glow-emerald)" : "url(#dh-glow-amber)"}
                              />
                              <polygon
                                points={hexPoints(HEX_CENTER.x, HEX_CENTER.y, COORD_HEX_RADIUS - 7)}
                                fill="none"
                                stroke="rgba(255,255,255,0.07)"
                                strokeWidth="1"
                              />
                            </g>
                          );
                        })()}

                        {visibleWorkstreams.map((ws, idx) => {
                          const pos = surroundingPositions[idx];
                          if (!pos) return null;
                          const allDone = ws.tasks.length > 0 && ws.doneCount === ws.tasks.length;
                          const agentSet = new Set(ws.agents.map((a) => a.toLowerCase()));
                          const isMsgPulse = Boolean(
                            activeScrubMsg &&
                              (agentSet.has(activeScrubMsg.agent.toLowerCase()) ||
                                (activeScrubRecipient &&
                                  agentSet.has(activeScrubRecipient.toLowerCase()))),
                          );
                          const isSelected = inspectedPodId === ws.id;
                          const borderStroke =
                            ws.failedCount > 0
                              ? "#FB7185"
                              : isMsgPulse || ws.runningCount > 0
                                ? "#38BDF8"
                                : ws.waitingCount > 0
                                  ? "#F59E0B"
                                  : allDone
                                    ? "#34D399"
                                    : isSelected
                                      ? "#94A3B8"
                                      : "#334155";
                          const glowFilter =
                            ws.failedCount > 0
                              ? "url(#dh-glow-rose)"
                              : isMsgPulse || ws.runningCount > 0
                                ? "url(#dh-glow-cyan)"
                                : allDone
                                  ? "url(#dh-glow-emerald)"
                                  : undefined;

                          return (
                            <g
                              key={`hex-${ws.id}`}
                              className="cursor-pointer"
                              onClick={() => setSelectedPodId(ws.id)}
                              onMouseEnter={() => setHoveredPodId(ws.id)}
                              onMouseLeave={() => setHoveredPodId(null)}
                            >
                              {isSelected && (
                                <polygon
                                  points={hexPoints(pos.x, pos.y, POD_HEX_RADIUS + 5)}
                                  fill="none"
                                  stroke={borderStroke}
                                  strokeOpacity="0.35"
                                  strokeWidth="1.5"
                                />
                              )}
                              <polygon
                                points={hexPoints(pos.x, pos.y, POD_HEX_RADIUS)}
                                fill={isSelected || isMsgPulse ? "url(#dh-hex-pod-active)" : "url(#dh-hex-pod)"}
                                stroke={borderStroke}
                                strokeWidth={isSelected || isMsgPulse ? 2.5 : 1.8}
                                filter={glowFilter}
                              />
                              <polygon
                                points={hexPoints(pos.x, pos.y, POD_HEX_RADIUS - 7)}
                                fill="none"
                                stroke="rgba(255,255,255,0.06)"
                                strokeWidth="1"
                              />
                            </g>
                          );
                        })}
                      </svg>

                      <button
                        type="button"
                        onClick={() => setSelectedPodId("coordinator")}
                        onMouseEnter={() => setHoveredPodId("coordinator")}
                        onMouseLeave={() => setHoveredPodId(null)}
                        style={{
                          left: `${(HEX_CENTER.x / HIVE_W) * 100}%`,
                          top: `${(HEX_CENTER.y / HIVE_H) * 100}%`,
                          width: "16.5%",
                        }}
                        className="absolute flex -translate-x-1/2 -translate-y-1/2 flex-col items-center text-center focus:outline-none"
                      >
                        <SparkyAvatar
                          variant="coordinator"
                          mood={
                            tasks.length > 0 && doneTasks.length === tasks.length
                              ? "done"
                              : isLiveRunning
                                ? "monitoring"
                                : "idle"
                          }
                          className="h-14 w-14 sm:h-16 sm:w-16"
                          enableGlow
                        />
                        <div className="mt-1 w-full truncate text-[12px] font-semibold tracking-tight text-amber-100">
                          Coordinator
                        </div>
                        <div className="mt-0.5 rounded-full border border-amber-400/25 bg-amber-500/10 px-2 py-0.5 font-mono text-[10px] text-amber-200/90">
                          {doneTasks.length}/{tasks.length} done
                        </div>
                      </button>

                      {visibleWorkstreams.map((ws, idx) => {
                        const pos = surroundingPositions[idx];
                        if (!pos) return null;
                        const total = ws.tasks.length;
                        const allDone = total > 0 && ws.doneCount === total;
                        const pct = total > 0 ? Math.round((ws.doneCount / total) * 100) : 0;
                        const visibleAgents = ws.agents.slice(0, 3);
                        const avatarSizeClass =
                          visibleAgents.length <= 1
                            ? "h-11 w-11"
                            : visibleAgents.length === 2
                              ? "h-9 w-9"
                              : "h-8 w-8";

                        return (
                          <div
                            key={`pod-${ws.id}`}
                            onClick={() => setSelectedPodId(ws.id)}
                            onMouseEnter={() => setHoveredPodId(ws.id)}
                            onMouseLeave={() => setHoveredPodId(null)}
                            style={{
                              left: `${(pos.x / HIVE_W) * 100}%`,
                              top: `${(pos.y / HIVE_H) * 100}%`,
                              width: "14.8%",
                            }}
                            className="absolute flex -translate-x-1/2 -translate-y-1/2 cursor-pointer flex-col items-center px-1 text-center"
                          >
                            <div className="flex w-full items-center justify-center gap-1">
                              <span
                                className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                                  ws.failedCount > 0
                                    ? "bg-rose-400"
                                    : ws.runningCount > 0
                                      ? "animate-pulse bg-sky-400"
                                      : ws.waitingCount > 0
                                        ? "bg-amber-400"
                                        : allDone
                                          ? "bg-emerald-400"
                                          : "bg-slate-500"
                                }`}
                              />
                              <span
                                title={ws.title}
                                className="truncate text-[11px] font-semibold leading-tight text-white"
                              >
                                {ws.title}
                              </span>
                            </div>

                            <div className="mt-1 flex items-center justify-center gap-1.5">
                              <div className="h-1 w-10 overflow-hidden rounded-full bg-white/[0.08]">
                                <div
                                  className={`h-full rounded-full transition-all ${
                                    ws.failedCount > 0
                                      ? "bg-rose-400"
                                      : allDone
                                        ? "bg-emerald-400"
                                        : "bg-sky-400"
                                  }`}
                                  style={{ width: `${pct}%` }}
                                />
                              </div>
                              <span className="font-mono text-[10px] text-slate-400">
                                {ws.doneCount}/{total}
                              </span>
                            </div>

                            <div className="mt-1.5 flex items-center justify-center gap-1">
                              {visibleAgents.map((agentName) => {
                                const mem = members.find((m) => m.name === agentName);
                                const variant = sparkyVariantForAgent(
                                  agentName,
                                  mem?.role ?? ws.title,
                                  mem?.state,
                                );
                                const mood = moodForMemberState(mem?.state ?? "idle");
                                return (
                                  <button
                                    key={agentName}
                                    type="button"
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      setAgentFilter(agentName);
                                      setSubTab("board");
                                    }}
                                    title={`@${agentName} — click to filter Board`}
                                    className="group flex flex-col items-center"
                                  >
                                    <div className="relative">
                                      <SparkyAvatar
                                        variant={variant}
                                        mood={mood}
                                        className={`${avatarSizeClass} transition group-hover:scale-110`}
                                      />
                                      {variant !== "retired" && (
                                        <span
                                          className={`absolute top-0 right-0 h-2 w-2 rounded-full ring-1 ring-[#0d1017] ${
                                            mood === "monitoring"
                                              ? "animate-pulse bg-emerald-400"
                                              : mood === "approval"
                                                ? "bg-amber-400"
                                                : mood === "alert"
                                                  ? "bg-rose-400"
                                                  : "bg-sky-400"
                                          }`}
                                        />
                                      )}
                                    </div>
                                    <span className="mt-0.5 max-w-[46px] truncate font-mono text-[9px] text-slate-400 group-hover:text-white">
                                      {agentName}
                                    </span>
                                  </button>
                                );
                              })}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <div className="relative mx-auto aspect-[1000/560] w-full max-w-[1060px]">
                      <svg
                        viewBox="0 0 1000 560"
                        className="block h-full w-full select-none"
                        role="img"
                        aria-label="Sparky Swarm Mentions Network"
                      >
                        <defs>
                          <filter id="dh-mention-glow" x="-35%" y="-35%" width="170%" height="170%">
                            <feGaussianBlur stdDeviation="3.5" result="blur" />
                            <feMerge>
                              <feMergeNode in="blur" />
                              <feMergeNode in="SourceGraphic" />
                            </feMerge>
                          </filter>
                        </defs>

                        <ellipse
                          cx="500"
                          cy="280"
                          rx="310"
                          ry="185"
                          fill="none"
                          stroke="rgba(148, 163, 184, 0.1)"
                          strokeDasharray="4 6"
                          strokeWidth="1"
                        />

                        {mentionGraph.edges.map((edge) => {
                          const fromNode = mentionGraph.nodeByLower.get(edge.from);
                          const toNode = mentionGraph.nodeByLower.get(edge.to);
                          if (!fromNode || !toNode) return null;
                          const isActivePulse = Boolean(
                            activeScrubMsg &&
                              activeScrubRecipient &&
                              activeScrubMsg.agent.toLowerCase() === edge.from &&
                              activeScrubRecipient.toLowerCase() === edge.to,
                          );
                          const midX = (fromNode.x + toNode.x) / 2;
                          const midY = (fromNode.y + toNode.y) / 2;
                          const dx = toNode.x - fromNode.x;
                          const dy = toNode.y - fromNode.y;
                          const norm = Math.hypot(dx, dy) || 1;
                          const curveOffset = 26;
                          const ctrlX = midX - (dy / norm) * curveOffset;
                          const ctrlY = midY + (dx / norm) * curveOffset;
                          const pathD = `M ${fromNode.x} ${fromNode.y} Q ${ctrlX.toFixed(1)} ${ctrlY.toFixed(1)} ${toNode.x} ${toNode.y}`;

                          return (
                            <g key={`${edge.from}->${edge.to}`}>
                              <path
                                d={pathD}
                                fill="none"
                                stroke={isActivePulse ? "#38BDF8" : "rgba(96, 165, 250, 0.32)"}
                                strokeWidth={
                                  isActivePulse ? 2.6 : Math.min(3, 1.2 + edge.count * 0.45)
                                }
                                filter={isActivePulse ? "url(#dh-mention-glow)" : undefined}
                              />
                              {isActivePulse && (
                                <circle
                                  r="4.5"
                                  fill="#7DD3FC"
                                  filter="url(#dh-mention-glow)"
                                >
                                  <animateMotion
                                    dur="1.25s"
                                    repeatCount="indefinite"
                                    path={pathD}
                                  />
                                </circle>
                              )}
                            </g>
                          );
                        })}

                        {mentionGraph.nodes.map((node) => {
                          const isPulsed = Boolean(
                            activeScrubMsg &&
                              (activeScrubMsg.agent.toLowerCase() === node.name.toLowerCase() ||
                                activeScrubRecipient?.toLowerCase() === node.name.toLowerCase()),
                          );
                          return (
                            <polygon
                              key={`mhex-${node.name}`}
                              points={hexPoints(node.x, node.y, node.isCenter ? 76 : 66)}
                              fill="#10141e"
                              stroke={
                                node.isCenter
                                  ? "#FBBF24"
                                  : isPulsed
                                    ? "#38BDF8"
                                    : "rgba(148, 163, 184, 0.28)"
                              }
                              strokeWidth={isPulsed || node.isCenter ? 2.2 : 1.4}
                              filter={isPulsed ? "url(#dh-mention-glow)" : undefined}
                            />
                          );
                        })}
                      </svg>

                      {mentionGraph.nodes.map((node) => {
                        const mem = members.find(
                          (m) => m.name.toLowerCase() === node.name.toLowerCase(),
                        );
                        const variant = sparkyVariantForAgent(node.name, mem?.role, mem?.state);
                        const sentCount = scrubbedMessages.filter(
                          (m) => m.agent.toLowerCase() === node.name.toLowerCase(),
                        ).length;
                        const mentionedCount = scrubbedMessages.filter((m) =>
                          m.text.toLowerCase().includes(`@${node.name.toLowerCase()}`),
                        ).length;
                        return (
                          <button
                            key={`mnode-${node.name}`}
                            type="button"
                            onClick={() => {
                              setAgentFilter(node.name);
                              setSubTab("board");
                            }}
                            style={{
                              left: `${(node.x / 1000) * 100}%`,
                              top: `${(node.y / 560) * 100}%`,
                            }}
                            className="group absolute flex w-28 -translate-x-1/2 -translate-y-1/2 flex-col items-center text-center transition hover:scale-105"
                            title={`@${node.name} · ${sentCount} sent · ${mentionedCount} @mentions`}
                          >
                            <SparkyAvatar
                              variant={variant}
                              mood={moodForMemberState(mem?.state ?? "idle")}
                              className={node.isCenter ? "h-12 w-12" : "h-10 w-10"}
                              enableGlow={node.isCenter}
                            />
                            <span className="mt-0.5 max-w-full truncate text-[11px] font-semibold text-white">
                              @{node.name}
                            </span>
                            <span className="font-mono text-[9.5px] text-slate-400">
                              {sentCount}↑ · {mentionedCount}@
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>

                <div className="relative border-t border-white/[0.08] bg-[#0d1018]/95 px-4 py-3.5 sm:px-5">
                  {inspectedWorkstream ? (
                    <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
                      <div className="space-y-2 lg:col-span-6">
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex min-w-0 items-center gap-2">
                            <span className="text-[10px] font-semibold uppercase tracking-widest text-cyan-400/90">
                              Pod
                            </span>
                            <span className="truncate text-[13.5px] font-semibold text-white">
                              {inspectedWorkstream.title}
                            </span>
                            <span className="rounded-full border border-white/[0.08] bg-white/[0.04] px-2 py-0.5 font-mono text-[10.5px] text-slate-300">
                              {inspectedWorkstream.doneCount}/{inspectedWorkstream.tasks.length} done
                            </span>
                          </div>
                          {inspectedWorkstream.agents[0] && (
                            <button
                              type="button"
                              onClick={() => {
                                setAgentFilter(inspectedWorkstream.agents[0]);
                                setSubTab("board");
                              }}
                              className="shrink-0 rounded-md border border-white/[0.1] bg-white/[0.04] px-2 py-1 text-[11px] font-medium text-slate-200 transition hover:border-cyan-400/40 hover:text-white"
                            >
                              View in Board →
                            </button>
                          )}
                        </div>
                        {inspectedWorkstream.tasks.length > 0 ? (
                          <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
                            {inspectedWorkstream.tasks.slice(0, 4).map((t) => (
                              <div
                                key={t.id}
                                className="flex items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-[#121621] px-2.5 py-1.5 text-[11.5px]"
                              >
                                <div className="flex min-w-0 items-center gap-1.5">
                                  <span
                                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${statusDotClass(t.status)}`}
                                  />
                                  <span className="truncate text-slate-200">{t.title}</span>
                                </div>
                                <span className="shrink-0 font-mono text-[10px] text-slate-500">
                                  @{t.agent}
                                </span>
                              </div>
                            ))}
                          </div>
                        ) : (
                          <p className="text-[12px] text-slate-400">{inspectedWorkstream.subtitle}</p>
                        )}
                      </div>

                      <div className="flex flex-col justify-between rounded-lg border border-white/[0.06] bg-[#111520] px-3 py-2.5 lg:col-span-6">
                        <div className="flex items-center justify-between gap-2 text-[11px]">
                          <span className="font-semibold uppercase tracking-wider text-slate-500">
                            Latest Message
                          </span>
                          {inspectedLatestMsg && (
                            <span className="font-mono text-slate-400">
                              @{inspectedLatestMsg.agent} · #{inspectedLatestMsg.seq} ·{" "}
                              {formatBoardClock(inspectedLatestMsg.timestamp)}
                            </span>
                          )}
                        </div>
                        <div className="mt-1 line-clamp-2 text-[12px] leading-relaxed text-slate-300">
                          {inspectedLatestMsg
                            ? renderWithMentions(inspectedLatestMsg.text)
                            : "No board posts recorded for this pod yet."}
                        </div>
                      </div>
                    </div>
                  ) : (
                    <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
                      <div className="flex items-center gap-3 lg:col-span-6">
                        <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg border border-amber-400/35 bg-gradient-to-br from-amber-500/20 to-orange-950/60">
                          <SparkyAvatar variant="coordinator" className="h-9 w-9" enableGlow />
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <span className="text-[13px] font-semibold text-amber-100">
                              Coordinator
                            </span>
                            <span className="rounded-full border border-amber-400/25 bg-amber-500/10 px-2 py-0.5 font-mono text-[10.5px] text-amber-200">
                              {doneTasks.length}/{tasks.length} tasks done
                            </span>
                          </div>
                          <p className="mt-0.5 truncate text-[12px] text-slate-400">
                            {coordinatorMember?.current_action ||
                              "Hover or click any hexagon pod to inspect its tasks and latest messages."}
                          </p>
                        </div>
                      </div>
                      <div className="flex flex-col justify-between rounded-lg border border-white/[0.06] bg-[#111520] px-3 py-2 lg:col-span-6">
                        <div className="flex items-center justify-between gap-2 text-[11px]">
                          <span className="font-semibold uppercase tracking-wider text-slate-500">
                            Latest Coordinator Post
                          </span>
                          {inspectedLatestMsg && (
                            <span className="font-mono text-slate-400">
                              @{inspectedLatestMsg.agent} · #{inspectedLatestMsg.seq} ·{" "}
                              {formatBoardClock(inspectedLatestMsg.timestamp)}
                            </span>
                          )}
                        </div>
                        <div className="mt-1 line-clamp-2 text-[12px] leading-relaxed text-slate-300">
                          {inspectedLatestMsg
                            ? renderWithMentions(inspectedLatestMsg.text)
                            : "Dispatch a swarm objective to see live coordination traffic."}
                        </div>
                      </div>
                    </div>
                  )}
                </div>

                <div className="relative flex flex-wrap items-center justify-between gap-4 border-t border-white/[0.06] bg-[#0a0c12] px-4 py-2.5 text-[11.5px] text-slate-400 sm:px-5">
                  <div className="flex flex-wrap items-center gap-5">
                    <span className="inline-flex items-center gap-2">
                      <span className="h-[2px] w-4 rounded-full bg-emerald-400 shadow-[0_0_8px_#34D399]" />
                      Tasks done
                    </span>
                    <span className="inline-flex items-center gap-2">
                      <span className="h-[2px] w-4 rounded-full bg-sky-400 shadow-[0_0_8px_#38BDF8]" />
                      Active / Message pulse
                    </span>
                    <span className="inline-flex items-center gap-2">
                      <span className="h-[2px] w-4 border-t-2 border-dashed border-amber-400" />
                      Waiting on
                    </span>
                    <span className="inline-flex items-center gap-2">
                      <span className="h-[2px] w-4 rounded-full bg-rose-400" />
                      Attention
                    </span>
                  </div>
                  <span className="font-mono text-[10.5px] text-slate-500">
                    Click any pod to pin · Click any Sparky to filter Board
                  </span>
                </div>
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
