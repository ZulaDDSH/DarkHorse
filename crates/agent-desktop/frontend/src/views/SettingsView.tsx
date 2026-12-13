import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  Archive,
  Brain,
  Boxes,
  FileDiff,
  Globe,
  KeyRound,
  Palette,
  RefreshCw,
  RotateCcw,
  ScrollText,
  Search,
  SlidersHorizontal,
  Webhook,
  X,
} from "lucide-react";
import AppearanceSettingsPanel from "../components/AppearanceSettingsPanel";
import { AutomationsAndProfilesPanel } from "../components/AutomationsAndProfilesPanel";
import { LogsSettingsPanel } from "../components/LogsSettingsPanel";
import {
  SETTINGS_REGISTRY,
  SETTINGS_SECTIONS,
  filterSettings,
  type SettingSchemaItem,
} from "../lib/settingsRegistry";
import type { AppearancePrefs } from "../lib/themes";
import type { AppSettingsState } from "../lib/types";

export interface SettingsSections {
  connectors?: ReactNode;
  hooks?: ReactNode;
  memory?: ReactNode;
  plugins?: ReactNode;
  diffs?: ReactNode;
  approvals?: ReactNode;
  browser?: ReactNode;
  archive?: ReactNode;
}

export type SettingsCategory =
  | "general"
  | "appearance"
  | "connectors"
  | "hooks"
  | "memory"
  | "plugins"
  | "diffs"
  | "browser"
  | "archive"
  | "logs";

interface SettingsViewProps {
  settings: AppSettingsState;
  availableModels?: string[];
  initialCategory?: SettingsCategory;
  initialCategorySeq?: number;
  onUpdateSetting: <K extends keyof AppSettingsState>(
    key: K,
    value: AppSettingsState[K],
  ) => void;
  onResetSettings: () => void;
  onRefreshCategory?: (category: SettingsCategory) => Promise<void> | void;
  appearancePrefs?: AppearancePrefs;
  onAppearanceChange?: (prefs: AppearancePrefs) => void;
  sections?: SettingsSections;
  onNotify?: (message: string, isError?: boolean) => void;
}

const CATEGORIES: { id: SettingsCategory; label: string; icon: ReactNode }[] = [
  { id: "general", label: "General", icon: <SlidersHorizontal className="h-4 w-4" /> },
  { id: "appearance", label: "Appearance", icon: <Palette className="h-4 w-4" /> },
  { id: "connectors", label: "Connectors & MCP", icon: <KeyRound className="h-4 w-4" /> },
  { id: "hooks", label: "Hooks", icon: <Webhook className="h-4 w-4" /> },
  { id: "memory", label: "Memory", icon: <Brain className="h-4 w-4" /> },
  { id: "plugins", label: "Plugins", icon: <Boxes className="h-4 w-4" /> },
  { id: "diffs", label: "Diffs & Approvals", icon: <FileDiff className="h-4 w-4" /> },
  { id: "browser", label: "Browser", icon: <Globe className="h-4 w-4" /> },
  { id: "archive", label: "Archive & Import", icon: <Archive className="h-4 w-4" /> },
  { id: "logs", label: "Logs", icon: <ScrollText className="h-4 w-4" /> },
];

function SettingRow({
  item,
  settings,
  availableModels = [],
  onUpdateSetting,
  showSection,
  onOpenConnectors,
}: {
  item: SettingSchemaItem;
  settings: AppSettingsState;
  availableModels?: string[];
  onUpdateSetting: SettingsViewProps["onUpdateSetting"];
  showSection?: boolean;
  onOpenConnectors?: () => void;
}) {
  const { control } = item;
  const isModelSelect = control.type === "select" && control.key === "default_model";
  const resolvedOptions = isModelSelect
    ? availableModels.map((m) => ({ value: m, label: m }))
    : control.type === "select"
      ? control.options
      : [];
  const noModelsAvailable = isModelSelect && resolvedOptions.length === 0;
  return (
    <div className={`flex w-full items-center justify-between gap-6 px-1 py-3 ${noModelsAvailable ? "opacity-55" : ""}`}>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="truncate text-[13px] font-medium text-[#ECEEF2]">{item.title}</h3>
          {showSection && (
            <span className="rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
              {item.section}
            </span>
          )}
        </div>
        <p title={item.description} className="mt-0.5 truncate text-[12px] text-[#687080]">
          {noModelsAvailable
            ? "No providers connected — connect a provider in Connectors & MCP to provide a model."
            : item.description}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-2">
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
            className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition ${
              settings[control.key]
                ? "border-indigo-400/50 bg-indigo-500"
                : "border-[#2D313A] bg-[#141518]"
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                settings[control.key] ? "translate-x-4" : "translate-x-0.5"
              }`}
            />
          </button>
        )}
        {control.type === "select" && (
          noModelsAvailable ? (
            <button
              type="button"
              onClick={() => onOpenConnectors?.()}
              className="w-44 rounded-lg border border-dashed border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[12px] text-[#9AA2B1] transition hover:border-indigo-400/40 hover:text-[#ECEEF2]"
            >
              Connect a provider…
            </button>
          ) : (
            <select
              aria-label={item.title}
              value={String(settings[control.key] || resolvedOptions[0]?.value || "")}
              onChange={(e) =>
                onUpdateSetting(
                  control.key,
                  e.target.value as AppSettingsState[typeof control.key],
                )
              }
              className="w-44 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[12px] text-[#ECEEF2] outline-none focus:border-[#687080]"
            >
              {resolvedOptions.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          )
        )}
        {control.type === "number" && (
          <>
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
              className="w-24 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 font-mono text-[12px] text-[#ECEEF2] outline-none focus:border-[#687080]"
            />
            {control.unit && <span className="text-[11px] text-[#687080]">{control.unit}</span>}
          </>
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
            className="w-56 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 font-mono text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080]"
          />
        )}
      </div>
    </div>
  );
}

function EmptyCategory({ label }: { label: string }) {
  return (
    <div className="flex h-full w-full items-center justify-center p-10 text-center text-[13px] text-[#687080]">
      {label} is unavailable here.
    </div>
  );
}

export function SettingsView({
  settings,
  availableModels = [],
  initialCategory,
  initialCategorySeq = 0,
  onUpdateSetting,
  onResetSettings,
  onRefreshCategory,
  appearancePrefs,
  onAppearanceChange,
  sections,
  onNotify,
}: SettingsViewProps) {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<SettingsCategory>(initialCategory ?? "general");
  const [refreshingCategory, setRefreshingCategory] = useState(false);
  const [diffsTab, setDiffsTab] = useState<"diffs" | "approvals">("diffs");
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const searching = query.trim().length > 0;

  useEffect(() => {
    if (initialCategory) {
      setCategory(initialCategory);
      setQuery("");
    }
  }, [initialCategory, initialCategorySeq]);

  const handleHeaderRefresh = async () => {
    if (!onRefreshCategory || refreshingCategory) return;
    setRefreshingCategory(true);
    try {
      await onRefreshCategory(category);
    } finally {
      setRefreshingCategory(false);
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const isEditable =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f" && !isEditable) {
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
    () => filterSettings(SETTINGS_REGISTRY, query, "All"),
    [query],
  );

  const grouped = useMemo(
    () =>
      SETTINGS_SECTIONS.map((section) => ({
        section,
        items: SETTINGS_REGISTRY.filter((item) => item.section === section),
      })).filter((group) => group.items.length > 0),
    [],
  );

  return (
    <div className="flex h-full w-full overflow-hidden">
      <aside className="flex w-52 shrink-0 flex-col overflow-y-auto border-r border-[#2D313A] bg-[#191B1F] p-2">
        <div className="px-2 pt-2 pb-3">
          <h2 className="text-[14px] font-semibold text-[#ECEEF2]">Settings</h2>
          <p className="mt-0.5 text-[12px] text-[#687080]">Everything, in one place.</p>
        </div>
        <nav className="space-y-0.5" aria-label="Settings categories">
          {CATEGORIES.map((cat) => {
            const active = !searching && category === cat.id;
            return (
              <button
                key={cat.id}
                type="button"
                onClick={() => {
                  setCategory(cat.id);
                  setQuery("");
                }}
                className={`flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition ${
                  active
                    ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                }`}
              >
                <span className="shrink-0">{cat.icon}</span>
                <span className="truncate">{cat.label}</span>
              </button>
            );
          })}
        </nav>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="sticky top-0 z-10 shrink-0 border-b border-[#2D313A] bg-[#141518]/95 px-6 py-3 backdrop-blur-md">
          <div className="flex flex-wrap items-center gap-3">
            <div className="relative min-w-[240px] flex-1">
              <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-[#687080]" />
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
                placeholder='Search settings… try "cache", "fork", "model", "theme"'
                className="w-full rounded-lg border border-[#2D313A] bg-[#191B1F] py-2 pr-24 pl-9 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080]"
              />
              <div className="absolute top-1/2 right-2.5 flex -translate-y-1/2 items-center gap-1.5">
                {query && (
                  <button
                    type="button"
                    onClick={() => setQuery("")}
                    title="Clear search"
                    className="rounded p-0.5 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                )}
                <kbd className="rounded border border-[#2D313A] bg-[#141518] px-1.5 py-0.5 font-mono text-[10px] text-[#687080]">
                  / or Ctrl+F
                </kbd>
              </div>
            </div>
            {searching && (
              <span className="font-mono text-[11px] text-[#687080]">
                {filtered.length} / {SETTINGS_REGISTRY.length}
              </span>
            )}
            {onRefreshCategory && (
              <button
                type="button"
                disabled={refreshingCategory}
                onClick={() => void handleHeaderRefresh()}
                title={`Refresh ${CATEGORIES.find((c) => c.id === category)?.label ?? "settings"}`}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${refreshingCategory ? "animate-spin" : ""}`}
                />
                Refresh
              </button>
            )}
            <button
              type="button"
              onClick={onResetSettings}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#9AA2B1] transition hover:bg-[#202329] hover:text-[#ECEEF2]"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              Reset Defaults
            </button>
          </div>
        </div>

        {searching ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto px-6 py-4">
            {filtered.length === 0 ? (
              <div className="flex w-full flex-col items-center justify-center p-12 text-center">
                <p className="text-[13px] font-medium text-[#ECEEF2]">
                  No settings match &ldquo;{query}&rdquo;
                </p>
                <p className="mt-1 text-[12px] text-[#687080]">
                  Try <span className="font-mono text-[#9AA2B1]">cache</span>,{" "}
                  <span className="font-mono text-[#9AA2B1]">fork</span>,{" "}
                  <span className="font-mono text-[#9AA2B1]">mcp</span> or{" "}
                  <span className="font-mono text-[#9AA2B1]">model</span>.
                </p>
                <button
                  type="button"
                  onClick={() => setQuery("")}
                  className="mt-4 rounded-lg bg-[#ECEEF2] px-3 py-1.5 text-[12px] font-semibold text-[#141518] hover:bg-white"
                >
                  Clear Search
                </button>
              </div>
            ) : (
              <div className="w-full divide-y divide-[#2D313A]">
                {filtered.map((item) => (
                  <SettingRow
                    key={item.id}
                    item={item}
                    settings={settings}
                    availableModels={availableModels}
                    onUpdateSetting={onUpdateSetting}
                    onOpenConnectors={() => {
                      setQuery("");
                      setCategory("connectors");
                    }}
                    showSection
                  />
                ))}
              </div>
            )}
          </div>
        ) : category === "general" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto px-6 py-4">
            {grouped.map((group) => (
              <div key={group.section} className="mb-6 last:mb-0">
                <h3 className="px-1 pb-1 text-[11px] font-semibold tracking-widest text-[#687080] uppercase">
                  {group.section}
                </h3>
                <div className="w-full divide-y divide-[#2D313A]">
                  {group.items.map((item) => (
                    <SettingRow
                      key={item.id}
                      item={item}
                      settings={settings}
                      availableModels={availableModels}
                      onUpdateSetting={onUpdateSetting}
                      onOpenConnectors={() => setCategory("connectors")}
                    />
                  ))}
                </div>
              </div>
            ))}
            <AutomationsAndProfilesPanel />
          </div>
        ) : category === "appearance" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            {appearancePrefs && onAppearanceChange ? (
              <AppearanceSettingsPanel prefs={appearancePrefs} onChange={onAppearanceChange} />
            ) : (
              <EmptyCategory label="Appearance" />
            )}
          </div>
        ) : category === "connectors" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            {sections?.connectors ?? <EmptyCategory label="Connectors & MCP" />}
          </div>
        ) : category === "hooks" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            {sections?.hooks ?? <EmptyCategory label="Hooks" />}
          </div>
        ) : category === "memory" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            {sections?.memory ?? <EmptyCategory label="Memory" />}
          </div>
        ) : category === "plugins" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            {sections?.plugins ?? <EmptyCategory label="Plugins" />}
          </div>
        ) : category === "browser" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            {sections?.browser ?? <EmptyCategory label="Browser" />}
          </div>
        ) : category === "archive" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            {sections?.archive ?? <EmptyCategory label="Archive & Import" />}
          </div>
        ) : category === "logs" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            <LogsSettingsPanel onNotify={onNotify} />
          </div>
        ) : (
          <div className="flex min-h-0 w-full flex-1 flex-col overflow-hidden">
            <div className="flex shrink-0 items-center gap-1 border-b border-[#2D313A] px-6 py-2">
              <button
                type="button"
                onClick={() => setDiffsTab("diffs")}
                className={`rounded-lg px-3 py-1.5 text-[13px] font-medium transition ${
                  diffsTab === "diffs"
                    ? "bg-[#262A32] text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                }`}
              >
                Diffs
              </button>
              <button
                type="button"
                onClick={() => setDiffsTab("approvals")}
                className={`rounded-lg px-3 py-1.5 text-[13px] font-medium transition ${
                  diffsTab === "approvals"
                    ? "bg-[#262A32] text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                }`}
              >
                Approvals
              </button>
            </div>
            <div className="min-h-0 w-full flex-1 overflow-hidden">
              {diffsTab === "diffs" ? (
                (sections?.diffs ?? <EmptyCategory label="Diffs" />)
              ) : (
                (sections?.approvals ?? <EmptyCategory label="Approvals" />)
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
