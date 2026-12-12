import { ShieldAlert, ShieldCheck } from "lucide-react";
import type { ApprovalDecision, PendingApproval } from "../lib/types";

interface ApprovalsViewProps {
  approvals: PendingApproval[];
  onRespond: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
}

export function ApprovalsView({ approvals, onRespond }: ApprovalsViewProps) {
  return (
    <div className="h-full overflow-y-auto px-6 py-6">
      <div className="mx-auto max-w-3xl space-y-4">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-base font-semibold text-white">Approval Interrupt Inbox</h2>
            <p className="text-xs text-slate-400">
              Every file write, shell command, network request, or MCP tool call requiring approval
              pauses here until you respond via <span className="font-mono">approval/respond</span>.
            </p>
          </div>
          <span className="rounded-full border border-white/[0.08] bg-[#141720] px-3 py-1 font-mono text-xs text-slate-300">
            {approvals.length} pending
          </span>
        </div>

        {approvals.length === 0 ? (
          <div className="studio-card flex flex-col items-center justify-center p-10 text-center">
            <ShieldCheck className="h-8 w-8 text-emerald-400/70" />
            <p className="mt-2 text-sm font-medium text-slate-200">No pending approvals</p>
            <p className="mt-1 text-xs text-slate-500">
              When an agent requests elevated permissions, a floating modal and inbox item appear
              automatically.
            </p>
          </div>
        ) : (
          approvals.map((item) => (
            <div
              key={item.request.id}
              className="rounded-xl border border-amber-500/35 bg-[#141720] p-4"
            >
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <ShieldAlert className="h-4 w-4 text-amber-400" />
                  <strong className="text-sm text-white">{item.request.summary}</strong>
                </div>
                <span className="rounded-full border border-amber-500/30 bg-amber-500/15 px-2.5 py-0.5 font-mono text-[11px] text-amber-300">
                  {item.request.kind}
                </span>
              </div>

              <div className="mt-1 font-mono text-[11px] text-slate-500">
                thread: {item.thread_id} · turn: {item.turn_id}
              </div>

              <pre className="mt-3 max-h-56 overflow-auto rounded-lg border border-white/[0.07] bg-[#0b0c10] p-3 font-mono text-xs text-slate-300">
                {JSON.stringify(item.request.details, null, 2)}
              </pre>

              <div className="mt-3 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => void onRespond(item.request.id, { decision: "approve_once" })}
                  className="rounded-lg bg-emerald-500 px-3 py-1.5 text-xs font-semibold text-[#0b0c10] transition hover:bg-emerald-400"
                >
                  Approve Once
                </button>
                <button
                  type="button"
                  onClick={() =>
                    void onRespond(item.request.id, { decision: "approve_for_session" })
                  }
                  className="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-xs font-medium text-amber-300 transition hover:bg-amber-500/25"
                >
                  Approve for Session
                </button>
                <button
                  type="button"
                  onClick={() =>
                    void onRespond(item.request.id, {
                      decision: "deny",
                      reason: "Denied by operator in DarkHorse Studio",
                    })
                  }
                  className="rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/25"
                >
                  Deny
                </button>
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
