import { useCallback, useEffect, useState } from "react";
import { BookOpen, Plus, Power, RefreshCw } from "lucide-react";
import { skillList, skillRead, skillSave, skillSetEnabled } from "../lib/tauri";
import type { SkillScope, SkillSummary } from "../lib/types";

export function SkillsTabPanel() {
  const [skills, setSkills] = useState<SkillSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [savingEdit, setSavingEdit] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<{
    name: string;
    scope: SkillScope;
    markdown: string;
  } | null>(null);

  const loadSkills = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await skillList(true);
      setSkills(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadSkills();
  }, [loadSkills]);

  const handleToggle = async (skill: SkillSummary) => {
    setError(null);
    try {
      const updated = await skillSetEnabled(skill.name, !skill.enabled);
      setSkills((prev) => prev.map((s) => (s.name === updated.name ? updated : s)));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleEdit = async (skill: SkillSummary) => {
    if (savingEdit) return;
    setError(null);
    try {
      const full = await skillRead(skill.name);
      const fm =
        full.raw_markdown ??
        [
          "---",
          `name: ${full.skill.name}`,
          `description: "${full.skill.description.replace(/"/g, "'")}"`,
          ...(full.skill.triggers.length > 0
            ? [`triggers: [${full.skill.triggers.map((t) => `"${t}"`).join(", ")}]`]
            : []),
          ...(full.skill.tags.length > 0
            ? [`tags: [${full.skill.tags.map((t) => `"${t}"`).join(", ")}]`]
            : []),
          ...(full.skill.allowed_tools && full.skill.allowed_tools.length > 0
            ? [`allowed_tools: [${full.skill.allowed_tools.map((t) => `"${t}"`).join(", ")}]`]
            : []),
          "---",
          "",
          full.body,
        ].join("\n");
      setEditing({
        name: full.skill.name,
        scope: full.skill.scope === "plugin" ? "project" : full.skill.scope,
        markdown: fm,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSaveEdit = async () => {
    if (!editing || savingEdit) return;
    const submitted = editing;
    setSavingEdit(true);
    setError(null);
    try {
      await skillSave(submitted);
      setEditing((current) =>
        current &&
        current.name === submitted.name &&
        current.scope === submitted.scope &&
        current.markdown === submitted.markdown
          ? null
          : current,
      );
      await loadSkills();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingEdit(false);
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-[12px] text-slate-400">
          Discovered from <code className="text-slate-300">~/.darkhorse/skills/</code>,{" "}
          <code className="text-slate-300">.darkhorse/skills/</code>, and installed skill packs.
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={savingEdit}
            onClick={() => {
              if (savingEdit) return;
              setEditing({
                name: "new-skill",
                scope: "project",
                markdown:
                  '---\nname: new-skill\ndescription: "Describe when to use this skill"\ntags: ["custom"]\n---\n\n# New Skill\n\n## Procedure\n1. Step one\n',
              });
            }}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
          >
            <Plus className="h-3.5 w-3.5" />
            New Skill
          </button>
          <button
            type="button"
            onClick={() => void loadSkills()}
            className="inline-flex items-center gap-1 rounded-lg border border-white/[0.1] px-2.5 py-1.5 text-[12px] text-slate-300 hover:bg-white/[0.06]"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      {error && (
        <div className="rounded-lg border border-rose-500/40 bg-rose-950/40 px-3 py-2 text-[12px] text-rose-200">
          {error}
        </div>
      )}

      {editing && (
        <div className="space-y-2.5 rounded-xl border border-indigo-400/40 bg-[#141720] p-4">
          <div className="flex flex-wrap gap-2">
            <input
              type="text"
              disabled={savingEdit}
              value={editing.name}
              onChange={(e) => setEditing({ ...editing, name: e.target.value })}
              placeholder="skill-slug"
              className="flex-1 rounded-lg border border-white/[0.1] bg-[#0b0d12] px-3 py-1.5 font-mono text-[12px] text-white disabled:opacity-50"
            />
            <select
              disabled={savingEdit}
              value={editing.scope}
              onChange={(e) => setEditing({ ...editing, scope: e.target.value as SkillScope })}
              className="rounded-lg border border-white/[0.1] bg-[#0b0d12] px-2.5 py-1.5 text-[12px] text-white disabled:opacity-50"
            >
              <option value="project">Project (.darkhorse/skills)</option>
              <option value="global">Global (~/.darkhorse/skills)</option>
            </select>
          </div>
          <textarea
            disabled={savingEdit}
            value={editing.markdown}
            onChange={(e) => setEditing({ ...editing, markdown: e.target.value })}
            rows={10}
            className="w-full rounded-lg border border-white/[0.1] bg-[#0b0d12] p-3 font-mono text-[12px] text-slate-200 disabled:opacity-50"
          />
          <div className="flex justify-end gap-2">
            <button
              type="button"
              disabled={savingEdit}
              onClick={() => setEditing(null)}
              className="rounded-lg border border-white/[0.1] px-3 py-1 text-[12px] text-slate-300 disabled:opacity-40"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={savingEdit}
              onClick={() => void handleSaveEdit()}
              className="rounded-lg bg-indigo-500 px-3.5 py-1 text-[12px] font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
            >
              {savingEdit ? "Saving…" : "Save SKILL.md"}
            </button>
          </div>
        </div>
      )}

      {skills.length === 0 ? (
        <div className="rounded-xl border border-white/[0.08] bg-[#141720] p-6 text-center text-[12.5px] text-slate-400">
          No `SKILL.md` skills found yet. Create one above or distill one from any completed thread.
        </div>
      ) : (
        <div className="divide-y divide-white/[0.06] rounded-xl border border-white/[0.08] bg-[#141720]">
          {skills.map((skill) => (
            <div key={`${skill.scope}:${skill.name}`} className="flex items-center justify-between gap-4 px-4 py-3">
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <BookOpen className="h-3.5 w-3.5 text-indigo-400" />
                  <span className="font-mono text-[13px] font-semibold text-white">
                    {skill.name}
                  </span>
                  <span className="rounded bg-white/[0.07] px-1.5 py-0.5 font-mono text-[10px] uppercase text-slate-300">
                    {skill.scope}
                  </span>
                  {skill.tags.map((tag) => (
                    <span
                      key={tag}
                      className="rounded bg-indigo-500/15 px-1.5 py-0.5 text-[10px] text-indigo-300"
                    >
                      #{tag}
                    </span>
                  ))}
                </div>
                <p className="mt-0.5 truncate text-[12px] text-slate-400">{skill.description}</p>
              </div>
              <div className="flex shrink-0 items-center gap-2">
                <button
                  type="button"
                  disabled={savingEdit}
                  onClick={() => void handleEdit(skill)}
                  className="rounded-md border border-white/[0.1] px-2.5 py-1 text-[11.5px] text-slate-200 hover:bg-white/[0.08] disabled:opacity-40"
                >
                  Edit
                </button>
                <button
                  type="button"
                  onClick={() => void handleToggle(skill)}
                  className={`inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11.5px] font-medium ${
                    skill.enabled
                      ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                      : "border-white/[0.1] bg-[#0c0e13] text-slate-400"
                  }`}
                >
                  <Power className="h-3 w-3" />
                  {skill.enabled ? "Enabled" : "Disabled"}
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
