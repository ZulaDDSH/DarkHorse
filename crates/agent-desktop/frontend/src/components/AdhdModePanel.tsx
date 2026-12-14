import { useState } from "react";
import { Check, RotateCcw, Save, Sparkles } from "lucide-react";
import {
  DEFAULT_ADHD_SKILL_TEXT,
  type AdhdPrefs,
} from "../lib/adhdMode";
import { agentInstructionsList, agentInstructionsSave } from "../lib/tauri";

interface AdhdModePanelProps {
  prefs: AdhdPrefs;
  workspace?: string | null;
  onChange: (next: AdhdPrefs) => void;
  onNotify?: (message: string, isError?: boolean) => void;
}

export function AdhdModePanel({
  prefs,
  workspace,
  onChange,
  onNotify,
}: AdhdModePanelProps) {
  const [skillDraft, setSkillDraft] = useState(prefs.customSkillText);
  const [syncingGlobal, setSyncingGlobal] = useState(false);

  const update = <K extends keyof AdhdPrefs>(key: K, value: AdhdPrefs[K]) => {
    onChange({ ...prefs, [key]: value });
  };

  const handleSaveSkillText = () => {
    const cleaned = skillDraft.trim() || DEFAULT_ADHD_SKILL_TEXT;
    setSkillDraft(cleaned);
    update("customSkillText", cleaned);
    onNotify?.("ADHD communication skill saved");
  };

  const handleSyncToGlobalInstructions = async () => {
    setSyncingGlobal(true);
    try {
      const startMarker = "<!-- darkhorse:adhd-skill:start -->";
      const endMarker = "<!-- darkhorse:adhd-skill:end -->";
      const block = `${startMarker}\n# DarkHorse ADHD Communication Skill\n\n${skillDraft.trim() || DEFAULT_ADHD_SKILL_TEXT}\n${endMarker}`;
      const existingList = await agentInstructionsList(workspace);
      const current = existingList.find((f) => f.id === "global:darkhorse");
      if (current?.read_only) {
        throw new Error(current.read_error ?? "~/.darkhorse/AGENTS.md is read-only");
      }
      const prev = current?.exists ? current.content : "";
      const startIdx = prev.indexOf(startMarker);
      const endIdx = prev.indexOf(endMarker);
      let merged: string;
      if (startIdx !== -1 && endIdx !== -1 && endIdx > startIdx) {
        merged = `${prev.slice(0, startIdx)}${block}${prev.slice(endIdx + endMarker.length)}`;
      } else if (prev.trim().length > 0) {
        merged = `${prev.trimEnd()}\n\n${block}\n`;
      } else {
        merged = `${block}\n`;
      }
      await agentInstructionsSave("global:darkhorse", merged, workspace);
      onNotify?.("Synced ADHD skill section to ~/.darkhorse/AGENTS.md");
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSyncingGlobal(false);
    }
  };

  return (
    <div className="w-full space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-indigo-500/35 bg-indigo-500/10 px-5 py-4">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <Sparkles className="h-4.5 w-4.5 text-indigo-300" />
            <h2 className="text-[15.5px] font-semibold text-[#ECEEF2]">ADHD Mode</h2>
            {prefs.enabled && (
              <span className="rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300">
                Active
              </span>
            )}
          </div>
          <p className="mt-1 text-[13px] leading-relaxed text-[#C8CFDC]">
            Calms visual clutter across the app and automatically applies the built-in ADHD
            communication skill so every AI reply stays short, plain-English, and one step at a
            time.
          </p>
        </div>

        <button
          type="button"
          role="switch"
          aria-checked={prefs.enabled}
          onClick={() => update("enabled", !prefs.enabled)}
          className={`relative inline-flex h-7 w-13 shrink-0 items-center rounded-full transition ${
            prefs.enabled ? "bg-indigo-500" : "bg-[#2D313A]"
          }`}
        >
          <span
            className={`inline-block h-5 w-5 transform rounded-full bg-white transition ${
              prefs.enabled ? "translate-x-7" : "translate-x-1"
            }`}
          />
        </button>
      </div>

      <div className="divide-y divide-[#2D313A]/70 rounded-xl border border-[#2D313A] bg-[#191B1F]">
        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">
              Use ADHD Communication Skill in Chats &amp; Sparky
            </h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Automatically guides models to answer first, keep replies under ~120 words, use plain
              everyday words, and ask at most one decision at a time.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={prefs.injectAdhdSkill}
            onClick={() => update("injectAdhdSkill", !prefs.injectAdhdSkill)}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
              prefs.injectAdhdSkill ? "bg-indigo-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                prefs.injectAdhdSkill ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">
              Reduce Motion &amp; Pulse Animations
            </h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Turns off blinking dots and fast animations while ADHD Mode is active.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={prefs.reduceMotion}
            onClick={() => update("reduceMotion", !prefs.reduceMotion)}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
              prefs.reduceMotion ? "bg-indigo-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                prefs.reduceMotion ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">Calm Top Bar</h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Hides extra secondary badges in the header so your focus stays on the conversation.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={prefs.calmTopBar}
            onClick={() => update("calmTopBar", !prefs.calmTopBar)}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
              prefs.calmTopBar ? "bg-indigo-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                prefs.calmTopBar ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>
      </div>

      <div className="rounded-xl border border-[#2D313A] bg-[#191B1F]">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#2D313A] px-5 py-3">
          <div>
            <h3 className="text-[13.5px] font-semibold text-[#ECEEF2]">
              Built-in ADHD Communication Skill
            </h3>
            <p className="text-[11.5px] text-[#9AA2B1]">
              Customize how AI models talk to you when ADHD Mode is turned on.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => {
                setSkillDraft(DEFAULT_ADHD_SKILL_TEXT);
                update("customSkillText", DEFAULT_ADHD_SKILL_TEXT);
                onNotify?.("Restored default ADHD skill");
              }}
              className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[11.5px] text-[#9AA2B1] hover:text-[#ECEEF2]"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>Default</span>
            </button>
            <button
              type="button"
              onClick={handleSaveSkillText}
              className="inline-flex items-center gap-1 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-medium text-white hover:bg-indigo-400"
            >
              <Save className="h-3.5 w-3.5" />
              <span>Save Skill</span>
            </button>
            <button
              type="button"
              disabled={syncingGlobal}
              onClick={() => void handleSyncToGlobalInstructions()}
              className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/40 bg-emerald-500/15 px-3 py-1.5 text-[12px] font-medium text-emerald-200 hover:bg-emerald-500/25 disabled:opacity-40"
            >
              <Check className="h-3.5 w-3.5" />
              <span>Sync to ~/.darkhorse/AGENTS.md</span>
            </button>
          </div>
        </div>
        <textarea
          value={skillDraft}
          onChange={(e) => setSkillDraft(e.target.value)}
          rows={8}
          className="w-full resize-y bg-[#101216] p-4 font-mono text-[12.5px] leading-relaxed text-[#ECEEF2] outline-none"
        />
      </div>
    </div>
  );
}
