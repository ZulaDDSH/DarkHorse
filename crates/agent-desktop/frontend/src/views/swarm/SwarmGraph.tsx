import type { SessionView, StudioSnapshot } from "../../lib/types";

interface SwarmGraphProps {
  snapshot: StudioSnapshot;
  activeSession: SessionView | null;
  selectedGraphId: string;
  onSelectGraphId: (id: string) => void;
}

const DEFAULT_GRAPH_NODES = [
  { id: "coordinator", label: "Coordinator", role: "coordinator", x: 300, y: 26, color: "#c084fc" },
  { id: "explorer", label: "Explorer", role: "explorer", x: 60, y: 168, color: "#38bdf8" },
  { id: "implementer", label: "Implementer", role: "implementer", x: 300, y: 168, color: "#9aa2b1" },
  { id: "verifier", label: "Verifier", role: "verifier", x: 540, y: 168, color: "#34d399" },
  { id: "harness", label: "Agent Harness", role: "harness", x: 300, y: 290, color: "#fbbf24" },
];

export function SwarmGraph({ snapshot, activeSession, selectedGraphId, onSelectGraphId }: SwarmGraphProps) {
  const dagNodes = activeSession?.session.task_dag.nodes ?? [];

  return (
    <section className="studio-card w-full p-4">
      <div className="mb-3 flex items-center justify-between">
        <h2 className="text-[14px] font-semibold text-[#ECEEF2]">
          {dagNodes.length > 0 ? "Session Task Graph" : "Swarm Topology"}
        </h2>
        <span className="text-[13px] text-[#687080]">Click any node to inspect</span>
      </div>
      <div className="grid w-full grid-cols-1 gap-4 lg:grid-cols-[1fr_260px]">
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
                        className="cursor-pointer"
                        onClick={() => onSelectGraphId(node.id)}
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
                const na = DEFAULT_GRAPH_NODES.find((n) => n.id === a)!;
                const nb = DEFAULT_GRAPH_NODES.find((n) => n.id === b)!;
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
              {DEFAULT_GRAPH_NODES.map((n) => {
                const member = snapshot.members.find(
                  (m) =>
                    m.role.toLowerCase().includes(n.id) || m.name.toLowerCase().includes(n.id),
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
                    onClick={() => onSelectGraphId(n.id)}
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
          <div className="mt-1.5 text-[14px] font-semibold text-[#ECEEF2]">{selectedGraphId}</div>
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
                  <div className="font-mono text-[12px] text-[#687080]">{memberHit.model}</div>
                  <p className="pt-1">{memberHit.current_action}</p>
                </div>
              );
            }
            return <p className="mt-2 text-[#687080]">No live activity recorded yet.</p>;
          })()}
        </div>
      </div>
    </section>
  );
}
