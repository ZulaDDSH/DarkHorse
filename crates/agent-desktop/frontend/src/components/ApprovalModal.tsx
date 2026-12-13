import { useEffect, useState } from "react";
import { AlertTriangle, ShieldAlert, X } from "lucide-react";
import type { ApprovalDecision, PendingApproval } from "../lib/types";

interface ApprovalModalProps {
  approval: PendingApproval | null;
  onRespond: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
  onDismiss: () => void;
}

function detailEntries(details: unknown): [string, string][] {
  if (details === null || details === undefined) return [];
  if (typeof details === "string") return details.trim() ? [["Detail", details]] : [];
  if (typeof details !== "object") return [["Detail", String(details)]];
  if (Array.isArray(details)) {
    return details.map((value, index) => [String(index), typeof value === "string" ? value : JSON.stringify(value)]);
  }
  return Object.entries(details as Record<string, unknown>).map(([key, value]) => [
    key,
    typeof value === "string" ? value : JSON.stringify(value),
  ]);
}

export function ApprovalModal({ approval, onRespond, onDismiss }: ApprovalModalProps) {
  const [reason, setReason] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [showRaw, setShowRaw] = useState(false);

  const approvalId = approval?.request.id ?? null;
  const summary = approval?.request.summary ?? "";
  const kind = approval?.request.kind ?? "";
  const details = approval?.request.details;
  const createdAt = approval?.request.created_at ?? "";

  useEffect(() => {
    setReason("");
    setSubmitError(null);
    setShowRaw(false);
    setSubmitting(false);
  }, [approvalId]);

  useEffect(() => {
    if (!approval) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onDismiss();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [approval, onDismiss]);

  if (!approval) return null;

  const handle = async (decision: ApprovalDecision) => {
    if (submitting) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      await onRespond(approval.request.id, decision);
      setReason("");
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const entries = detailEntries(details);
  const rawDetails = (() => {
    try {
      return JSON.stringify(details, null, 2) ?? "";
    } catch {
      return String(details ?? "");
    }
  })();

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      role="dialog"
      aria-modal="true"
      aria-label="Approval Required"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onDismiss();
      }}
    >
      <div className="max-h-[calc(100vh-2rem)] w-full max-w-lg overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]">
        <div className="flex items-center justify-between gap-2 border-b border-[#2D313A] bg-[#191B1F] px-4 py-3">
          <div className="flex min-w-0 flex-wrap items-center gap-2 text-amber-300">
            <ShieldAlert className="h-4 w-4 shrink-0" />
            <span className="text-sm font-semibold text-[#ECEEF2]">Approval Required</span>
            <span className="max-w-full truncate rounded-full border border-[#2D313A] bg-[#262A32] px-2 py-0.5 font-mono text-[11px] text-amber-300" title={kind}>
              {kind}
            </span>
          </div>
          <button
            type="button"
            onClick={onDismiss}
            disabled={submitting}
            aria-label="Dismiss approval prompt"
            title="Dismiss (does not deny — the request stays pending in Approvals)"
            className="shrink-0 rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:opacity-50"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="max-h-[calc(100vh-10rem)] space-y-3 overflow-y-auto p-4">
          <p className="break-words text-[14px] font-medium text-[#ECEEF2]">{summary}</p>
          {(approval.thread_id || approval.turn_id || createdAt) && (
            <div className="flex flex-wrap gap-x-3 gap-y-1 font-mono text-[11px] text-[#687080]">
              {approval.thread_id && <span className="max-w-full truncate" title={approval.thread_id}>thread: {approval.thread_id}</span>}
              {approval.turn_id && <span className="max-w-full truncate" title={approval.turn_id}>turn: {approval.turn_id}</span>}
              {createdAt && <span>{new Date(createdAt).toLocaleString()}</span>}
            </div>
          )}
          {entries.length > 0 ? (
            <dl className="space-y-1.5 rounded-lg border border-[#2D313A] bg-[#141518] p-3">
              {entries.map(([key, value]) => (
                <div key={key} className="grid grid-cols-[110px_minmax(0,1fr)] gap-2 text-[12px] sm:grid-cols-[140px_minmax(0,1fr)]">
                  <dt className="truncate font-mono font-medium text-[#9AA2B1]" title={key}>{key}</dt>
                  <dd className="min-w-0 break-words whitespace-pre-wrap font-mono text-[#ECEEF2]">{value}</dd>
                </div>
              ))}
            </dl>
          ) : (
            <p className="rounded-lg border border-[#2D313A] bg-[#141518] p-3 text-[12px] text-[#687080]">No request details provided.</p>
          )}
          {rawDetails && (
            <>
              <button
                type="button"
                aria-expanded={showRaw}
                onClick={() => setShowRaw((prev) => !prev)}
                className="text-[12px] font-medium text-[#9AA2B1] transition hover:text-[#ECEEF2]"
              >
                {showRaw ? "Hide raw details" : "Show raw details"}
              </button>
              {showRaw && (
                <pre className="max-h-40 overflow-auto break-words rounded-lg border border-[#2D313A] bg-[#141518] p-3 font-mono text-[12px] whitespace-pre-wrap text-[#9AA2B1]">{rawDetails}</pre>
              )}
            </>
          )}
          <input
            type="text"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            disabled={submitting}
            placeholder="Optional denial reason..."
            aria-label="Denial reason"
            className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080] disabled:opacity-50"
          />
          {submitError && (
            <div role="alert" className="flex items-start gap-2 rounded-lg border border-rose-500/35 bg-rose-500/10 p-3 text-[12.5px] text-rose-200">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
              <span className="min-w-0 break-words">Approval failed: {submitError}</span>
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-end gap-2 border-t border-[#2D313A] bg-[#191B1F] px-4 py-3">
          <button
            type="button"
            disabled={submitting}
            onClick={() => void handle({ decision: "deny", reason: reason.trim() || "Denied by operator" })}
            className="rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-[13px] font-medium text-rose-300 transition hover:bg-rose-500/25 disabled:opacity-50"
          >
            Deny
          </button>
          <button
            type="button"
            disabled={submitting}
            onClick={() => void handle({ decision: "approve_for_session" })}
            className="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-[13px] font-medium text-amber-300 transition hover:bg-amber-500/25 disabled:opacity-50"
          >
            Approve for Session
          </button>
          <button
            type="button"
            disabled={submitting}
            onClick={() => void handle({ decision: "approve_once" })}
            className="rounded-lg bg-emerald-500 px-3.5 py-1.5 text-[13px] font-semibold text-[#141518] transition hover:bg-emerald-400 disabled:opacity-50"
          >
            {submitting ? "Sending…" : "Approve Once"}
          </button>
        </div>
      </div>
    </div>
  );
}
