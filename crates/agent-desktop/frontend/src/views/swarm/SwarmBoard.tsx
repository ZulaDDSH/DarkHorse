import { Search } from "lucide-react";
import { renderWithMentions } from "../../components/MarkdownBlock";
import type { StudioSnapshot } from "../../lib/types";
import { rolePillClass } from "./SwarmShared";

interface SwarmBoardProps {
  snapshot: StudioSnapshot;
  agentFilter: string;
  onAgentFilterChange: (value: string) => void;
  boardQuery: string;
  onBoardQueryChange: (value: string) => void;
}

export function SwarmBoard({
  snapshot,
  agentFilter,
  onAgentFilterChange,
  boardQuery,
  onBoardQueryChange,
}: SwarmBoardProps) {
  const uniqueAgents = Array.from(new Set(snapshot.board_messages.map((m) => m.agent)));
  const filteredBoard = snapshot.board_messages.filter(
    (m) =>
      (!agentFilter || m.agent === agentFilter) &&
      (!boardQuery.trim() ||
        m.text.toLowerCase().includes(boardQuery.toLowerCase()) ||
        m.agent.toLowerCase().includes(boardQuery.toLowerCase())),
  );

  return (
    <section className="studio-card p-4">
      <div className="mb-3 flex flex-wrap items-center gap-2.5">
        <select
          value={agentFilter}
          onChange={(e) => onAgentFilterChange(e.target.value)}
          className="rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[13px] text-[#ECEEF2] outline-none"
        >
          <option value="">All agents</option>
          {uniqueAgents.map((a) => (
            <option key={a} value={a}>
              {a}
            </option>
          ))}
        </select>
        <div className="relative flex-1">
          <Search className="pointer-events-none absolute top-2 left-2.5 h-3.5 w-3.5 text-[#687080]" />
          <input
            type="text"
            value={boardQuery}
            onChange={(e) => onBoardQueryChange(e.target.value)}
            placeholder="Filter messages..."
            className="w-full rounded-lg border border-[#2D313A] bg-[#141518] py-1.5 pr-3 pl-8 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080]"
          />
        </div>
      </div>

      {filteredBoard.length === 0 ? (
        <div className="rounded-lg border border-dashed border-[#2D313A] p-8 text-center text-[13px] text-[#687080]">
          No board messages yet.
        </div>
      ) : (
        <div className="w-full divide-y divide-[#2D313A]">
          {filteredBoard.map((msg) => (
            <div
              key={msg.seq}
              className="grid grid-cols-[54px_76px_120px_1fr] items-start gap-2.5 py-2.5 text-[13px]"
            >
              <span className="font-mono text-[#687080]">#{msg.seq}</span>
              <span className="font-mono text-[#687080]">
                {new Date(msg.timestamp).toLocaleTimeString([], { hour12: false })}
              </span>
              <span
                className={`w-fit rounded-full border px-2 py-0.5 text-[11px] font-medium ${rolePillClass(msg.role)}`}
              >
                {msg.agent}
              </span>
              <div className="text-[#ECEEF2]">{renderWithMentions(msg.text)}</div>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
