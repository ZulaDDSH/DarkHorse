import { useState } from "react";
import { AlertTriangle, ShieldAlert, ShieldCheck } from "lucide-react";
import type { ApprovalDecision, PendingApproval } from "../lib/types";

interface ApprovalsViewProps {
  approvals: PendingApproval[];
  onRespond: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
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

export function ApprovalsView({ approvals, onRespond }: ApprovalsViewProps) {
  const [busyIds, setBusyIds] = useState<Set<string>>(new Set());
  const [errorById, setErrorById] = useState<Record<string, string>>({});

  const handleRespond = async (approvalId: string, decision: ApprovalDecision) => {
    if (busyIds.has(approvalId)) return;
    setBusyIds((prev) => new Set(prev).add(approvalId));
    setErrorById((prev) => {
      const next = { ...prev };
      delete next[approvalId];
      return next;
    });
    try {
      await onRespond(approvalId, decision);
    } catch (err) {
      setErrorById((prev) => ({
        ...prev,
        [approvalId]: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      setBusyIds((prev) => {
        const next = new Set(prev);
        next.delete(approvalId);
        return next;
      });
    }
  };

  return (
    <div className="h-full w-full overflow-y-auto px-6 py-6">
      <div className="w-full space-y-4">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="min-w-0 flex-1">
            <h2 className="text-base font-semibold text-[#ECEEF2]">Approvals</h2>
            <p className="text-[13px] text-[#9AA2B1]">
              File writes, shell commands, network calls, and external tool actions requiring
              confirmation pause here until you approve or deny them.
            </p>
          </div>
          <span className="shrink-0 rounded-full border border-[#2D313A] bg-[#202329] px-3 py-1 font-mono text-[12px] text-[#ECEEF2]">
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
            {approvals.map((item) => {
              const request = item.request;
              const isBusy = busyIds.has(request.id);
              const entries = detailEntries(request.details);
              const error = errorById[request.id];
              return (
                <div
                  key={request.id}
                  className="min-w-0 rounded-xl border border-amber-500/35 bg-[#202329] p-4"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex min-w-0 items-center gap-2">
                      <ShieldAlert className="h-4 w-4 shrink-0 text-amber-400" />
                      <strong className="min-w-0 truncate text-[14px] text-[#ECEEF2]" title={request.summary}>
                        {request.summary}
                      </strong>
                    </div>
                    <span
                      className="max-w-[45%] shrink-0 truncate rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 font-mono text-[11px] text-amber-300"
                      title={request.kind}
                    >
                      {request.kind}
                    </span>
                  </div>

                  {(item.thread_id || item.turn_id || request.created_at) && (
                    <div className="mt-1.5 flex flex-wrap gap-x-3 gap-y-1 font-mono text-[11px] text-[#687080]">
                      {item.thread_id && (
                        <span className="max-w-full truncate" title={item.thread_id}>
                          thread: {item.thread_id}
                        </span>
                      )}
                      {item.turn_id && (
                        <span className="max-w-full truncate" title={item.turn_id}>
                          turn: {item.turn_id}
                        </span>
                      )}
                      {request.created_at && <span>{new Date(request.created_at).toLocaleString()}</span>}
                    </div>
                  )}

                  {entries.length > 0 ? (
                    <dl className="mt-3 max-h-56 space-y-1.5 overflow-auto rounded-lg border border-[#2D313A] bg-[#141518] p-3">
                      {entries.map(([key, value]) => (
                        <div key={key} className="grid grid-cols-[110px_minmax(0,1fr)] gap-2 text-[12px] sm:grid-cols-[140px_minmax(0,1fr)]">
                          <dt className="truncate font-mono font-medium text-[#9AA2B1]" title={key}>
                            {key}
                          </dt>
                          <dd className="min-w-0 whitespace-pre-wrap break-words font-mono text-[#ECEEF2]">{value}</dd>
                        </div>
                      ))}
                    </dl>
                  ) : (
                    <p className="mt-3 rounded-lg border border-[#2D313A] bg-[#141518] p-3 text-[12px] text-[#687080]">
                      No request details provided.
                    </p>
                  )}

                  {error && (
                    <div role="alert" className="mt-3 flex items-start gap-2 rounded-lg border border-rose-500/35 bg-rose-500/10 p-3 text-[12.5px] text-rose-200">
                      <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                      <span className="min-w-0 break-words">Approval failed: {error}</span>
                    </div>
                  )}

                  <div className="mt-3 flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => void handleRespond(request.id, { decision: "approve_once" })}
                      className="rounded-lg bg-emerald-500 px-3 py-1.5 text-[13px] font-semibold text-[#141518] transition hover:bg-emerald-400 disabled:opacity-50"
                    >
                      {isBusy ? "Sending…" : "Approve Once"}
                    </button>
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => void handleRespond(request.id, { decision: "approve_for_session" })}
                      className="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-[13px] font-medium text-amber-300 transition hover:bg-amber-500/25 disabled:opacity-50"
                    >
                      Approve for Session
                    </button>
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => void handleRespond(request.id, { decision: "deny", reason: "Denied by operator" })}
                      className="rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-[13px] font-medium text-rose-300 transition hover:bg-rose-500/25 disabled:opacity-50"
                    >
                      Deny
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
