import { ShieldAlert, ShieldCheck } from "lucide-react";
import type { ApprovalDecision, PendingApproval } from "../lib/types";

interface ApprovalsViewProps {
  approvals: PendingApproval[];
  onRespond: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
}

export function ApprovalsView({ approvals, onRespond }: ApprovalsViewProps) {
  return (
    <div className="h-full w-full overflow-y-auto px-6 py-6">
      <div className="w-full space-y-4">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-base font-semibold text-[#ECEEF2]">Approvals</h2>
            <p className="text-[13px] text-[#9AA2B1]">
              File writes, shell commands, network calls, and external tool actions requiring
              confirmation pause here until you approve or deny them.
            </p>
          </div>
          <span className="rounded-full border border-[#2D313A] bg-[#202329] px-3 py-1 font-mono text-[12px] text-[#ECEEF2]">
            {approvals.length} pending
          </span>
        </div>

        {approvals.length === 0 ? (
          <div className="studio-card flex flex-col items-center justify-center p-10 text-center">
            <ShieldCheck className="h-8 w-8 text-emerald-400/70" />
            <p className="mt-2 text-[14px] font-medium text-[#ECEEF2]">No pending approvals</p>
            <p className="mt-1 text-[13px] text-[#687080]">
              Approval prompts appear here automatically whenever an action needs review.
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
            {approvals.map((item) => (
              <div
                key={item.request.id}
                className="rounded-xl border border-amber-500/35 bg-[#202329] p-4"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <ShieldAlert className="h-4 w-4 text-amber-400" />
                    <strong className="text-[14px] text-[#ECEEF2]">{item.request.summary}</strong>
                  </div>
                  <span className="rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 font-mono text-[11px] text-amber-300">
                    {item.request.kind}
                  </span>
                </div>

                <pre className="mt-3 max-h-56 overflow-auto rounded-lg border border-[#2D313A] bg-[#141518] p-3 font-mono text-[12px] text-[#9AA2B1]">
                  {JSON.stringify(item.request.details, null, 2)}
                </pre>

                <div className="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void onRespond(item.request.id, { decision: "approve_once" })}
                    className="rounded-lg bg-emerald-500 px-3 py-1.5 text-[13px] font-semibold text-[#141518] transition hover:bg-emerald-400"
                  >
                    Approve Once
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void onRespond(item.request.id, { decision: "approve_for_session" })
                    }
                    className="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-[13px] font-medium text-amber-300 transition hover:bg-amber-500/25"
                  >
                    Approve for Session
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void onRespond(item.request.id, {
                        decision: "deny",
                        reason: "Denied by operator",
                      })
                    }
                    className="rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-[13px] font-medium text-rose-300 transition hover:bg-rose-500/25"
                  >
                    Deny
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
