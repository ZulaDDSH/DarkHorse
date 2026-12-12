import { useEffect, useMemo, useRef, useState } from "react";
import { RotateCcw, Search, SlidersHorizontal, X } from "lucide-react";
import {
  SETTINGS_REGISTRY,
  SETTINGS_SECTIONS,
  filterSettings,
  type SettingSchemaItem,
  type SettingSection,
} from "../lib/settingsRegistry";
import type { AppSettingsState } from "../lib/types";

interface SettingsViewProps {
  settings: AppSettingsState;
  onUpdateSetting: <K extends keyof AppSettingsState>(
    key: K,
    value: AppSettingsState[K],
  ) => void;
  onResetSettings: () => void;
}

function SettingCard({
  item,
  settings,
  onUpdateSetting,
}: {
  item: SettingSchemaItem;
  settings: AppSettingsState;
  onUpdateSetting: SettingsViewProps["onUpdateSetting"];
}) {
  const { control } = item;

  return (
    <div className="studio-card flex flex-col justify-between gap-3 p-4 transition hover:border-white/[0.14]">
      <div className="space-y-1.5">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <span className="inline-block rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wider text-slate-400">
              {item.section}
            </span>
            <h3 className="mt-1 text-sm font-semibold text-white">{item.title}</h3>
          </div>

          {control.type === "toggle" && (
            <button
              type="button"
              role="switch"
              aria-checked={Boolean(settings[control.key])}
              aria-label={item.title}
              onClick={() =>
                onUpdateSetting(
                  control.key,
                  !settings[control.key] as AppSettingsState[typeof control.key],
                )
              }
              className={`relative mt-1 inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition ${
                settings[control.key]
                  ? "border-indigo-400/50 bg-indigo-500"
                  : "border-white/[0.12] bg-[#0b0c10]"
              }`}
            >
              <span
                className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                  settings[control.key] ? "translate-x-4" : "translate-x-0.5"
                }`}
              />
            </button>
          )}
        </div>

        <p className="text-xs leading-relaxed text-slate-400">{item.description}</p>
      </div>

      <div className="space-y-2.5 pt-1">
        {control.type === "select" && (
          <select
            aria-label={item.title}
            value={String(settings[control.key])}
            onChange={(e) =>
              onUpdateSetting(
                control.key,
                e.target.value as AppSettingsState[typeof control.key],
              )
            }
            className="w-full rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-1.5 text-xs text-slate-100 outline-none focus:border-indigo-500"
          >
            {control.options.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
        )}

        {control.type === "number" && (
          <div className="flex items-center gap-2">
            <input
              type="number"
              aria-label={item.title}
              min={control.min}
              max={control.max}
              step={control.step ?? 1}
              value={Number(settings[control.key])}
              onChange={(e) => {
                const parsed = Number(e.target.value);
                if (!Number.isNaN(parsed)) {
                  const clamped = Math.min(control.max, Math.max(control.min, parsed));
                  onUpdateSetting(
                    control.key,
                    clamped as AppSettingsState[typeof control.key],
                  );
                }
              }}
              className="w-28 rounded-lg border border-white/[0.1] bg-[#0b0c10] px-2.5 py-1.5 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
            />
            {control.unit && (
              <span className="text-xs text-slate-500">{control.unit}</span>
            )}
          </div>
        )}

        {control.type === "text" && (
          <input
            type="text"
            aria-label={item.title}
            placeholder={control.placeholder}
            value={String(settings[control.key])}
            onChange={(e) =>
              onUpdateSetting(
                control.key,
                e.target.value as AppSettingsState[typeof control.key],
              )
            }
            className="w-full rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-1.5 font-mono text-xs text-slate-100 outline-none placeholder:text-slate-600 focus:border-indigo-500"
          />
        )}

        <div className="flex flex-wrap gap-1 pt-1">
          {item.keywords.slice(0, 5).map((kw) => (
            <span
              key={kw}
              className="rounded bg-white/[0.04] px-1.5 py-0.5 font-mono text-[10px] text-slate-500"
            >
              {kw}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

export function SettingsView({
  settings,
  onUpdateSetting,
  onResetSettings,
}: SettingsViewProps) {
  const [query, setQuery] = useState("");
  const [sectionFilter, setSectionFilter] = useState<SettingSection | "All">("All");
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const isEditable =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);

      if (
        (e.metaKey || e.ctrlKey) &&
        e.key.toLowerCase() === "f" &&
        !isEditable
      ) {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }

      if (e.key === "/" && !e.metaKey && !e.ctrlKey && !e.altKey && !isEditable) {
        e.preventDefault();
        searchInputRef.current?.focus();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const filtered = useMemo(
    () => filterSettings(SETTINGS_REGISTRY, query, sectionFilter),
    [query, sectionFilter],
  );

  return (
    <div className="flex h-full w-full flex-col overflow-hidden">
      <div className="sticky top-0 z-10 w-full border-b border-white/[0.07] bg-[#0e1016]/95 px-6 py-4 backdrop-blur-md">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <SlidersHorizontal className="h-4 w-4 text-indigo-400" />
            <div>
              <h2 className="text-sm font-semibold text-white">Studio Settings</h2>
              <p className="text-xs text-slate-400">
                Search across models, prompt cache, forking, recovery, and MCP.
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onResetSettings}
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-300 transition hover:bg-[#1b1f2b] hover:text-white"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            Reset Defaults
          </button>
        </div>

        <div className="mt-3 flex flex-wrap items-center gap-3">
          <div className="relative flex min-w-[260px] flex-1 items-center">
            <Search className="pointer-events-none absolute left-3 h-4 w-4 text-slate-400" />
            <input
              ref={searchInputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  setQuery("");
                  searchInputRef.current?.blur();
                }
              }}
              placeholder='Search settings... try "cache", "fork", "mcp", "resume", "model"'
              className="w-full rounded-xl border border-white/[0.1] bg-[#141720] py-2 pr-24 pl-9 text-xs text-white outline-none placeholder:text-slate-500 focus:border-indigo-500"
            />
            <div className="absolute right-2.5 flex items-center gap-1.5">
              {query && (
                <button
                  type="button"
                  onClick={() => setQuery("")}
                  title="Clear search"
                  className="rounded p-0.5 text-slate-400 hover:bg-white/[0.08] hover:text-white"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
              <kbd className="rounded border border-white/[0.1] bg-[#0b0c10] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                / or Ctrl+F
              </kbd>
            </div>
          </div>

          <span className="font-mono text-xs text-slate-400">
            {filtered.length} / {SETTINGS_REGISTRY.length} settings
          </span>
        </div>

        <div className="mt-3 flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => setSectionFilter("All")}
            className={`rounded-full px-2.5 py-1 text-[11px] font-medium transition ${
              sectionFilter === "All"
                ? "bg-indigo-500/20 text-indigo-200 ring-1 ring-indigo-500/40"
                : "bg-[#141720] text-slate-400 hover:bg-[#1b1f2b] hover:text-slate-200"
            }`}
          >
            All Sections
          </button>
          {SETTINGS_SECTIONS.map((sec) => (
            <button
              key={sec}
              type="button"
              onClick={() => setSectionFilter(sec)}
              className={`rounded-full px-2.5 py-1 text-[11px] font-medium transition ${
                sectionFilter === sec
                  ? "bg-indigo-500/20 text-indigo-200 ring-1 ring-indigo-500/40"
                  : "bg-[#141720] text-slate-400 hover:bg-[#1b1f2b] hover:text-slate-200"
              }`}
            >
              {sec}
            </button>
          ))}
        </div>
      </div>

      <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
        {filtered.length === 0 ? (
          <div className="studio-card flex w-full flex-col items-center justify-center p-12 text-center">
            <p className="text-sm font-medium text-slate-200">
              No settings match &ldquo;{query}&rdquo;
            </p>
            <p className="mt-1 text-xs text-slate-400">
              Try keywords like <span className="font-mono text-slate-300">cache</span>,{" "}
              <span className="font-mono text-slate-300">fork</span>,{" "}
              <span className="font-mono text-slate-300">mcp</span>,{" "}
              <span className="font-mono text-slate-300">resume</span>, or{" "}
              <span className="font-mono text-slate-300">model</span>.
            </p>
            <button
              type="button"
              onClick={() => {
                setQuery("");
                setSectionFilter("All");
              }}
              className="mt-4 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400"
            >
              Clear Filters
            </button>
          </div>
        ) : (
          <div className="grid w-full grid-cols-1 gap-4 lg:grid-cols-2 xl:grid-cols-3">
            {filtered.map((item) => (
              <SettingCard
                key={item.id}
                item={item}
                settings={settings}
                onUpdateSetting={onUpdateSetting}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
