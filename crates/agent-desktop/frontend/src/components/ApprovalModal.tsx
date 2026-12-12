import { useState } from "react";
import { ShieldAlert, X } from "lucide-react";
import type { ApprovalDecision, PendingApproval } from "../lib/types";

interface ApprovalModalProps {
  approval: PendingApproval | null;
  onRespond: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
  onDismiss: () => void;
}

export function ApprovalModal({ approval, onRespond, onDismiss }: ApprovalModalProps) {
  const [reason, setReason] = useState("");
  const [submitting, setSubmitting] = useState(false);

  if (!approval) return null;

  const handle = async (decision: ApprovalDecision) => {
    setSubmitting(true);
    try {
      await onRespond(approval.request.id, decision);
      setReason("");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label="Approval Interrupt"
    >
      <div className="w-full max-w-lg overflow-hidden rounded-xl border border-amber-500/40 bg-[#141720] shadow-2xl">
        <div className="flex items-center justify-between border-b border-white/[0.07] bg-amber-500/10 px-4 py-3">
          <div className="flex items-center gap-2 text-amber-300">
            <ShieldAlert className="h-4 w-4" />
            <span className="text-sm font-semibold">Approval Required</span>
            <span className="rounded-full border border-amber-500/30 bg-amber-500/15 px-2 py-0.5 font-mono text-[10.5px]">
              {approval.request.kind}
            </span>
          </div>
          <button
            type="button"
            onClick={onDismiss}
            className="rounded p-1 text-slate-400 transition hover:bg-white/[0.08] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-3 p-4">
          <p className="text-sm font-medium text-white">{approval.request.summary}</p>
          <pre className="max-h-52 overflow-auto rounded-lg border border-white/[0.07] bg-[#0b0c10] p-3 font-mono text-xs text-slate-300">
            {JSON.stringify(approval.request.details, null, 2)}
          </pre>
          <input
            type="text"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            placeholder="Optional denial reason..."
            className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 text-xs text-slate-200 outline-none focus:border-indigo-500"
          />
        </div>

        <div className="flex flex-wrap items-center justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
          <button
            type="button"
            disabled={submitting}
            onClick={() =>
              handle({
                decision: "deny",
                reason: reason.trim() || "Denied by operator in DarkHorse Studio",
              })
            }
            className="rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/25 disabled:opacity-50"
          >
            Deny
          </button>
          <button
            type="button"
            disabled={submitting}
            onClick={() => handle({ decision: "approve_for_session" })}
            className="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-xs font-medium text-amber-300 transition hover:bg-amber-500/25 disabled:opacity-50"
          >
            Approve for Session
          </button>
          <button
            type="button"
            disabled={submitting}
            onClick={() => handle({ decision: "approve_once" })}
            className="rounded-lg bg-emerald-500 px-3.5 py-1.5 text-xs font-semibold text-[#0b0c10] transition hover:bg-emerald-400 disabled:opacity-50"
          >
            Approve Once
          </button>
        </div>
      </div>
    </div>
  );
}
