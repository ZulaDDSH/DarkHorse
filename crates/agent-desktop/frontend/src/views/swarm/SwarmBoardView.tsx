import { useState } from "react";
import type { SessionView, StudioSnapshot } from "../../lib/types";
import type { SwarmSubTab } from "./SwarmShared";
import { SwarmBoard } from "./SwarmBoard";
import { SwarmGraph } from "./SwarmGraph";
import { SwarmMembers } from "./SwarmMembers";
import { SwarmOverview } from "./SwarmOverview";

interface SwarmBoardViewProps {
  snapshot: StudioSnapshot;
  activeSession: SessionView | null;
  onRunSwarm: (objective: string) => Promise<void>;
}

export function SwarmBoardView({ snapshot, activeSession, onRunSwarm }: SwarmBoardViewProps) {
  const [subTab, setSubTab] = useState<SwarmSubTab>("overview");
  const [objective, setObjective] = useState("");
  const [agentFilter, setAgentFilter] = useState("");
  const [boardQuery, setBoardQuery] = useState("");
  const [selectedGraphId, setSelectedGraphId] = useState("coordinator");

  const tasks = snapshot.tasks;
  const doneTasks = tasks.filter((t) => t.status === "done");

  const handleDispatchSwarm = async () => {
    const trimmed = objective.trim();
    if (!trimmed) return;
    await onRunSwarm(trimmed);
    setObjective("");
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
              type="button"
              onClick={() => setSubTab(id)}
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

      <div className="flex-1 overflow-y-auto px-6 py-5">
        <div className="w-full space-y-4">
          {subTab === "overview" && (
            <SwarmOverview
              snapshot={snapshot}
              objective={objective}
              onObjectiveChange={setObjective}
              onDispatch={() => void handleDispatchSwarm()}
            />
          )}
          {subTab === "board" && (
            <SwarmBoard
              snapshot={snapshot}
              agentFilter={agentFilter}
              onAgentFilterChange={setAgentFilter}
              boardQuery={boardQuery}
              onBoardQueryChange={setBoardQuery}
            />
          )}
          {subTab === "members" && <SwarmMembers snapshot={snapshot} />}
          {subTab === "graph" && (
            <SwarmGraph
              snapshot={snapshot}
              activeSession={activeSession}
              selectedGraphId={selectedGraphId}
              onSelectGraphId={setSelectedGraphId}
            />
          )}
        </div>
      </div>
    </div>
  );
}
