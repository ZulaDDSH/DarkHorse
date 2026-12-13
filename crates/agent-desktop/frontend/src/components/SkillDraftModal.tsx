import { useState } from "react";
import { FolderGit2, Globe, Sparkles, X } from "lucide-react";
import { skillSave } from "../lib/tauri";
import type { SkillDraft, SkillScope } from "../lib/types";

interface SkillDraftModalProps {
  draft: SkillDraft;
  threadId?: string | null;
  projectId?: string | null;
  onClose: () => void;
  onSaved?: (name: string, scope: SkillScope) => void;
}

export function SkillDraftModal({
  draft,
  threadId,
  projectId,
  onClose,
  onSaved,
}: SkillDraftModalProps) {
  const [name, setName] = useState(draft.name);
  const [markdown, setMarkdown] = useState(draft.markdown);
  const [saving, setSaving] = useState<SkillScope | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleSave = async (scope: SkillScope) => {
    setSaving(scope);
    setError(null);
    try {
      const saved = await skillSave({
        name: name.trim() || draft.name,
        scope,
        markdown,
        ...(scope === "project" ? { thread_id: threadId ?? null, project_id: projectId ?? null } : {}),
      });
      onSaved?.(saved.name, scope);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(null);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
      <div className="flex max-h-[85vh] w-full max-w-3xl flex-col rounded-2xl border border-white/[0.12] bg-[#12141b] shadow-2xl">
        <div className="flex items-center justify-between border-b border-white/[0.08] px-5 py-3.5">
          <div className="flex items-center gap-2">
            <Sparkles className="h-4 w-4 text-indigo-400" />
            <h3 className="text-[15px] font-semibold text-white">Review Skill Draft (SKILL.md)</h3>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Discard skill draft"
            className="rounded-lg p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-5 py-4">
          <p className="text-[12px] text-slate-400">
            Review and edit this distilled skill before saving. Saved skills activate cleanly at the
            next turn boundary without mutating active session prefixes.
          </p>
          {error && (
            <div className="rounded-lg border border-rose-500/40 bg-rose-950/40 px-3 py-2 text-[12px] text-rose-200">
              {error}
            </div>
          )}
          <div>
            <label className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Skill Slug
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              className="mt-1 w-full rounded-lg border border-white/[0.1] bg-[#0b0d12] px-3 py-1.5 font-mono text-[12.5px] text-white outline-none focus:border-indigo-400/60"
            />
          </div>
          <div>
            <label className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              SKILL.md Content
            </label>
            <textarea
              value={markdown}
              onChange={(e) => setMarkdown(e.target.value)}
              rows={16}
              className="mt-1 w-full rounded-lg border border-white/[0.1] bg-[#0b0d12] p-3 font-mono text-[12px] leading-relaxed text-slate-200 outline-none focus:border-indigo-400/60"
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-end gap-2 border-t border-white/[0.08] px-5 py-3.5">
          <button
            type="button"
            disabled={saving !== null}
            onClick={onClose}
            className="rounded-lg border border-white/[0.12] px-3.5 py-1.5 text-[12.5px] font-medium text-slate-300 hover:bg-white/[0.06]"
          >
            Discard
          </button>
          <button
            type="button"
            disabled={saving !== null}
            onClick={() => void handleSave("project")}
            className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-400/40 bg-indigo-500/20 px-3.5 py-1.5 text-[12.5px] font-semibold text-indigo-200 hover:bg-indigo-500/30 disabled:opacity-40"
          >
            <FolderGit2 className="h-3.5 w-3.5" />
            {saving === "project" ? "Saving…" : "Save to Project"}
          </button>
          <button
            type="button"
            disabled={saving !== null}
            onClick={() => void handleSave("global")}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-1.5 text-[12.5px] font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
          >
            <Globe className="h-3.5 w-3.5" />
            {saving === "global" ? "Saving…" : "Save Globally"}
          </button>
        </div>
      </div>
    </div>
  );
}
