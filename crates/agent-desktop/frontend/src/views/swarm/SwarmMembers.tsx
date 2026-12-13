import type { StudioSnapshot } from "../../lib/types";
import { rolePillClass } from "./SwarmShared";

export function SwarmMembers({ snapshot }: { snapshot: StudioSnapshot }) {
  return (
    <section className="grid w-full grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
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
                <strong className="text-[14px] font-semibold text-[#ECEEF2]">{m.name}</strong>
                <span
                  className={`rounded-full border px-2.5 py-0.5 text-[11px] font-medium ${rolePillClass(m.role)}`}
                >
                  {m.role}
                </span>
              </div>
              <div className="mt-1.5 font-mono text-[12px] text-[#9AA2B1]">
                {m.model} · <span className="text-[#ECEEF2]">{m.state}</span>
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
  );
}
