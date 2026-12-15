import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  Archive,
  ArrowLeft,
  ArrowUpCircle,
  Brain,
  Boxes,
  Cpu,
  FileCode2,
  FileDiff,
  FolderGit2,
  Globe,
  KeyRound,
  Monitor,
  Network,
  Palette,
  RefreshCw,
  RotateCcw,
  ScrollText,
  Search,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Star,
  Webhook,
  X,
} from "lucide-react";
import { AdhdModePanel } from "../components/AdhdModePanel";
import { AgentInstructionsPanel } from "../components/AgentInstructionsPanel";
import AppearanceSettingsPanel from "../components/AppearanceSettingsPanel";
import { AutomationsAndProfilesPanel } from "../components/AutomationsAndProfilesPanel";
import { BrowserSettingsPanel, type BrowserPrefs } from "../components/BrowserSettingsPanel";
import { ComputerUseSettingsPanel } from "../components/ComputerUseSettingsPanel";
import { LogsSettingsPanel } from "../components/LogsSettingsPanel";
import { MobileRelaySettingsPanel } from "../components/MobileRelaySettingsPanel";
import { QuotasAndNotificationsPanel } from "../components/QuotasAndNotificationsPanel";
import { WorktreeLoggerPanel } from "../components/WorktreeLoggerPanel";
import { PROVIDER_ORDER, providerForModel, shortModelName } from "../components/ModelPicker";
import {
  SETTINGS_REGISTRY,
  SETTINGS_SECTIONS,
  filterSettings,
  type SettingSchemaItem,
} from "../lib/settingsRegistry";
import type { AdhdPrefs } from "../lib/adhdMode";
import type { AppearancePrefs } from "../lib/themes";
import type { AppSettingsState } from "../lib/types";

export interface SettingsSections {
  sparky?: ReactNode;
  connectors?: ReactNode;
  hooks?: ReactNode;
  memory?: ReactNode;
  plugins?: ReactNode;
  diffs?: ReactNode;
  approvals?: ReactNode;
  browser?: ReactNode;
  archive?: ReactNode;
  updates?: ReactNode;
}

export type SettingsCategory =
  | "general"
  | "sparky"
  | "mobile"
  | "team"
  | "adhd"
  | "models"
  | "instructions"
  | "appearance"
  | "connectors"
  | "hooks"
  | "memory"
  | "plugins"
  | "diffs"
  | "worktrees"
  | "browser"
  | "computer_use"
  | "archive"
  | "updates"
  | "logs";

interface SettingsViewProps {
  settings: AppSettingsState;
  availableModels?: string[];
  favoriteModels?: string[];
  hiddenModels?: string[];
  onToggleFavoriteModel?: (model: string) => void;
  onToggleHiddenModel?: (model: string) => void;
  onShowAllModels?: () => void;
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
  adhdPrefs?: AdhdPrefs;
  onAdhdPrefsChange?: (prefs: AdhdPrefs) => void;
  browserPrefs?: BrowserPrefs;
  onBrowserPrefsChange?: (prefs: BrowserPrefs) => void;
  onOpenBrowserView?: () => void;
  sections?: SettingsSections;
  workspace?: string | null;
  onWorktreeSummaryChange?: (summary: {
    total: number;
    mergedClean: number;
    dirty: number;
    prunable: number;
  }) => void;
  onAskInstructionInChat?: (prompt: string) => Promise<void> | void;
  onAskInstructionSparky?: (prompt: string) => Promise<void> | void;
  onBackToChat?: () => void;
  onReplayOnboarding?: () => void;
  onNotify?: (message: string, isError?: boolean) => void;
  updateAvailable?: boolean;
}

const CATEGORIES: { id: SettingsCategory; label: string; icon: ReactNode }[] = [
  { id: "general", label: "General", icon: <SlidersHorizontal className="h-4 w-4" /> },
  { id: "sparky", label: "Sparky & Voice", icon: <Brain className="h-4 w-4" /> },
  { id: "mobile", label: "Mobile", icon: <Smartphone className="h-4 w-4" /> },
  { id: "team", label: "Team & Swarm", icon: <Network className="h-4 w-4" /> },
  { id: "adhd", label: "ADHD Mode", icon: <Sparkles className="h-4 w-4" /> },
  { id: "models", label: "Models", icon: <Cpu className="h-4 w-4" /> },
  { id: "instructions", label: "Instructions (.md)", icon: <FileCode2 className="h-4 w-4" /> },
  { id: "appearance", label: "Appearance", icon: <Palette className="h-4 w-4" /> },
  { id: "connectors", label: "Connectors & MCP", icon: <KeyRound className="h-4 w-4" /> },
  { id: "hooks", label: "Hooks", icon: <Webhook className="h-4 w-4" /> },
  { id: "memory", label: "Memory", icon: <Brain className="h-4 w-4" /> },
  { id: "plugins", label: "Plugins", icon: <Boxes className="h-4 w-4" /> },
  { id: "diffs", label: "Diffs & Approvals", icon: <FileDiff className="h-4 w-4" /> },
  { id: "worktrees", label: "Worktree Logger", icon: <FolderGit2 className="h-4 w-4" /> },
  { id: "browser", label: "Browser", icon: <Globe className="h-4 w-4" /> },
  { id: "computer_use", label: "Computer Use", icon: <Monitor className="h-4 w-4" /> },
  { id: "archive", label: "Archive & Import", icon: <Archive className="h-4 w-4" /> },
  { id: "updates", label: "Updates", icon: <ArrowUpCircle className="h-4 w-4" /> },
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
        <p className="mt-0.5 text-[12px] leading-relaxed text-[#687080]">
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

function ModelVisibilityManager({
  availableModels,
  favoriteModels,
  hiddenModels,
  onToggleFavoriteModel,
  onToggleHiddenModel,
  onShowAllModels,
}: {
  availableModels: string[];
  favoriteModels: string[];
  hiddenModels: string[];
  onToggleFavoriteModel?: (model: string) => void;
  onToggleHiddenModel?: (model: string) => void;
  onShowAllModels?: () => void;
}) {
  const [filterText, setFilterText] = useState("");
  const [providerFilter, setProviderFilter] = useState("All");
  const favoriteSet = useMemo(() => new Set(favoriteModels), [favoriteModels]);
  const hiddenSet = useMemo(() => new Set(hiddenModels), [hiddenModels]);

  const uniqueModels = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const m of availableModels) {
      const trimmed = m?.trim();
      if (trimmed && !seen.has(trimmed)) {
        seen.add(trimmed);
        out.push(trimmed);
      }
    }
    return out;
  }, [availableModels]);

  const providers = useMemo(() => {
    const present = new Set(uniqueModels.map((m) => providerForModel(m)));
    return PROVIDER_ORDER.filter((p) => present.has(p));
  }, [uniqueModels]);

  const hasFavoriteModels = useMemo(
    () => uniqueModels.some((m) => favoriteSet.has(m)),
    [favoriteSet, uniqueModels],
  );

  useEffect(() => {
    if (providerFilter === "Favorites" && !hasFavoriteModels) {
      setProviderFilter("All");
    } else if (
      providerFilter !== "All" &&
      providerFilter !== "Favorites" &&
      !(providers as readonly string[]).includes(providerFilter)
    ) {
      setProviderFilter("All");
    }
  }, [hasFavoriteModels, providerFilter, providers]);

  const filtered = useMemo(() => {
    const needle = filterText.trim().toLowerCase();
    return uniqueModels.filter((m) => {
      const provider = providerForModel(m);
      if (providerFilter === "Favorites" && !favoriteSet.has(m)) return false;
      if (providerFilter !== "All" && providerFilter !== "Favorites" && provider !== providerFilter) {
        return false;
      }
      if (!needle) return true;
      return (
        m.toLowerCase().includes(needle) ||
        provider.toLowerCase().includes(needle) ||
        shortModelName(m).toLowerCase().includes(needle)
      );
    });
  }, [favoriteSet, filterText, providerFilter, uniqueModels]);

  const hiddenCount = uniqueModels.filter((m) => hiddenSet.has(m)).length;

  if (uniqueModels.length === 0) {
    return (
      <div className="flex h-full w-full flex-col items-center justify-center p-10 text-center">
        <p className="text-[13px] font-medium text-[#ECEEF2]">No models available</p>
        <p className="mt-1 text-[12px] text-[#687080]">
          Connect a provider in Connectors &amp; MCP to manage and favorite models here.
        </p>
      </div>
    );
  }

  return (
    <div className="w-full space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h4 className="text-[14px] font-semibold text-[#ECEEF2]">
            Model Visibility &amp; Favorites
          </h4>
          <p className="mt-0.5 text-[12px] text-[#687080]">
            Star models to pin them to the top of the picker, or toggle models off to hide them.
          </p>
        </div>
        <div className="flex items-center gap-2">
          {hiddenCount > 0 && onShowAllModels && (
            <button
              type="button"
              onClick={onShowAllModels}
              className="rounded-lg border border-indigo-400/40 bg-indigo-500/15 px-2.5 py-1 text-[11.5px] font-medium text-indigo-200 transition hover:bg-indigo-500/25"
            >
              Show all ({hiddenCount} hidden)
            </button>
          )}
          <div className="relative">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#687080]" />
            <input
              type="text"
              value={filterText}
              onChange={(e) => setFilterText(e.target.value)}
              placeholder="Filter models..."
              className="w-48 rounded-lg border border-[#2D313A] bg-[#141518] py-1 pr-2.5 pl-8 text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#4B5565]"
            />
          </div>
        </div>
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-1.5">
        {["All", ...(favoriteModels.length > 0 ? ["Favorites"] : []), ...providers].map((p) => (
          <button
            key={p}
            type="button"
            onClick={() => setProviderFilter(p)}
            className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-medium transition ${
              providerFilter === p
                ? "border-indigo-400/50 bg-indigo-500/25 text-indigo-100"
                : "border-[#2D313A] bg-[#141518] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
            }`}
          >
            {p === "Favorites" && <Star className="h-2.5 w-2.5 fill-amber-400 text-amber-400" />}
            {p}
          </button>
        ))}
      </div>

      <div className="mt-3 grid w-full grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
        {filtered.map((m) => {
          const isFav = favoriteSet.has(m);
          const isHidden = hiddenSet.has(m);
          return (
            <div
              key={m}
              className={`flex items-center justify-between gap-2 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 transition ${
                isHidden ? "opacity-55" : ""
              }`}
            >
              <div className="min-w-0 flex-1">
                <div className="truncate text-[12.5px] font-medium text-[#ECEEF2]">
                  {shortModelName(m)}
                </div>
                <div className="truncate font-mono text-[10.5px] text-[#687080]">
                  {providerForModel(m)} · {m}
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                {onToggleFavoriteModel && (
                  <button
                    type="button"
                    aria-label={isFav ? `Unfavorite ${m}` : `Favorite ${m}`}
                    title={isFav ? "Remove from favorites" : "Add to favorites"}
                    onClick={() => onToggleFavoriteModel(m)}
                    className={`rounded p-1 transition ${
                      isFav
                        ? "text-amber-400 hover:bg-amber-500/15"
                        : "text-[#687080] hover:bg-[#262A32] hover:text-amber-300"
                    }`}
                  >
                    <Star className={`h-3.5 w-3.5 ${isFav ? "fill-amber-400" : ""}`} />
                  </button>
                )}
                {onToggleHiddenModel && (
                  <button
                    type="button"
                    role="switch"
                    aria-checked={!isHidden}
                    aria-label={isHidden ? `Show ${m}` : `Hide ${m}`}
                    title={isHidden ? "Show in model picker" : "Hide from model picker"}
                    onClick={() => onToggleHiddenModel(m)}
                    className={`relative inline-flex h-4 w-7 shrink-0 items-center rounded-full border transition ${
                      !isHidden
                        ? "border-indigo-400/50 bg-indigo-500"
                        : "border-[#2D313A] bg-[#191B1F]"
                    }`}
                  >
                    <span
                      className={`inline-block h-2.5 w-2.5 rounded-full bg-white transition-transform ${
                        !isHidden ? "translate-x-3.5" : "translate-x-0.5"
                      }`}
                    />
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function SettingsView({
  settings,
  availableModels = [],
  favoriteModels = [],
  hiddenModels = [],
  onToggleFavoriteModel,
  onToggleHiddenModel,
  onShowAllModels,
  initialCategory,
  initialCategorySeq = 0,
  onUpdateSetting,
  onResetSettings,
  onRefreshCategory,
  appearancePrefs,
  onAppearanceChange,
  adhdPrefs,
  onAdhdPrefsChange,
  browserPrefs,
  onBrowserPrefsChange,
  onOpenBrowserView,
  sections,
  workspace,
  onWorktreeSummaryChange,
  onAskInstructionInChat,
  onAskInstructionSparky,
  onBackToChat,
  onReplayOnboarding,
  onNotify,
  updateAvailable = false,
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

  const [searchOpen, setSearchOpen] = useState(false);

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
        setSearchOpen(true);
        requestAnimationFrame(() => {
          searchInputRef.current?.focus();
          searchInputRef.current?.select();
        });
        return;
      }
      if (e.key === "/" && !e.metaKey && !e.ctrlKey && !e.altKey && !isEditable) {
        e.preventDefault();
        setSearchOpen(true);
        requestAnimationFrame(() => {
          searchInputRef.current?.focus();
        });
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
        {onBackToChat && (
          <button
            type="button"
            onClick={onBackToChat}
            className="mb-2 flex w-full items-center gap-2 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[12.5px] font-medium text-[#ECEEF2] transition hover:border-[#3a404d] hover:bg-[#262A32]"
          >
            <ArrowLeft className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
            <span>Back to Chat</span>
          </button>
        )}
        <div className="px-2 pt-1 pb-3">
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
                  setSearchOpen(false);
                }}
                className={`flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition ${
                  active
                    ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                }`}
              >
                <span className="shrink-0">{cat.icon}</span>
                <span className="truncate">{cat.label}</span>
                {cat.id === "updates" && updateAvailable && (
                  <span className="ml-auto h-2 w-2 shrink-0 rounded-full bg-indigo-400" />
                )}
              </button>
            );
          })}
        </nav>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="sticky top-0 z-10 shrink-0 border-b border-[#2D313A] bg-[#141518]/95 px-6 py-3 backdrop-blur-md">
          <div className="flex flex-wrap items-center justify-between gap-3">
            {category === "general" || searching || searchOpen ? (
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
                      setSearchOpen(false);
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
            ) : (
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <h2 className="text-[14px] font-semibold text-[#ECEEF2]">
                  {CATEGORIES.find((c) => c.id === category)?.label ?? "Settings"}
                </h2>
              </div>
            )}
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
            {onReplayOnboarding && (
              <button
                type="button"
                onClick={onReplayOnboarding}
                title="Replay the first-run account setup, studio tour, and Sparky intro"
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-indigo-500/35 bg-indigo-500/15 px-3 py-1.5 text-[12px] font-medium text-indigo-200 transition hover:bg-indigo-500/25"
              >
                <Sparkles className="h-3.5 w-3.5" />
                Setup &amp; Tour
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
            <QuotasAndNotificationsPanel />
          </div>
        ) : category === "sparky" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            {sections?.sparky ?? <EmptyCategory label="Sparky & Voice" />}
          </div>
        ) : category === "team" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            <div className="w-full space-y-5">
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-violet-500/25 bg-[#161922] p-5">
                <div className="space-y-1">
                  <div className="flex items-center gap-2 text-base font-semibold text-white">
                    <Network className="h-5 w-5 text-violet-400" />
                    <span>Team &amp; Swarm Orchestration</span>
                  </div>
                  <p className="text-xs text-[#9AA4B8]">
                    Control how many subagents can run in parallel, per-worker step and token budgets,
                    and automatic sub-model routing when Team Mode or /swarm is active.
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    onUpdateSetting("swarm_max_concurrency", 4);
                    onUpdateSetting("swarm_max_steps_per_agent", 32);
                    onUpdateSetting("swarm_max_total_tokens", 400_000);
                    onUpdateSetting("swarm_timeout_seconds", 600);
                    onUpdateSetting("swarm_auto_submodels", true);
                    onUpdateSetting("swarm_default_team_mode", false);
                    onNotify?.("Reset Team & Swarm settings to defaults");
                  }}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.05] px-3 py-1.5 text-xs font-medium text-[#C5CBD6] transition hover:bg-white/[0.1] hover:text-white"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  Reset Team Defaults
                </button>
              </div>

              <div className="grid w-full grid-cols-1 gap-4 md:grid-cols-2">
                <div className="space-y-3 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-sm font-semibold text-white">Max Concurrent Subagents</div>
                      <p className="mt-0.5 text-xs text-[#9AA4B8]">
                        Maximum number of subagents allowed to run at the same time.
                      </p>
                    </div>
                    <span className="rounded-lg border border-violet-400/35 bg-violet-500/20 px-2.5 py-1 font-mono text-sm font-bold text-violet-200">
                      {settings.swarm_max_concurrency}
                    </span>
                  </div>
                  <input
                    type="range"
                    min={1}
                    max={8}
                    step={1}
                    value={settings.swarm_max_concurrency}
                    onChange={(e) =>
                      onUpdateSetting(
                        "swarm_max_concurrency",
                        Math.max(1, Math.min(8, Number(e.target.value) || 1)),
                      )
                    }
                    className="w-full accent-violet-500"
                  />
                  <div className="flex justify-between font-mono text-[10.5px] text-[#7D8596]">
                    <span>1 (serial)</span>
                    <span>4 (default)</span>
                    <span>8 (max parallel)</span>
                  </div>
                </div>

                <div className="space-y-3 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-sm font-semibold text-white">Max Steps per Subagent</div>
                      <p className="mt-0.5 text-xs text-[#9AA4B8]">
                        Tool/reasoning steps each subagent can take before wrapping up.
                      </p>
                    </div>
                    <span className="rounded-lg border border-sky-400/35 bg-sky-500/15 px-2.5 py-1 font-mono text-sm font-bold text-sky-200">
                      {settings.swarm_max_steps_per_agent}
                    </span>
                  </div>
                  <input
                    type="range"
                    min={4}
                    max={128}
                    step={4}
                    value={settings.swarm_max_steps_per_agent}
                    onChange={(e) =>
                      onUpdateSetting(
                        "swarm_max_steps_per_agent",
                        Math.max(4, Math.min(128, Number(e.target.value) || 32)),
                      )
                    }
                    className="w-full accent-sky-500"
                  />
                  <div className="flex justify-between font-mono text-[10.5px] text-[#7D8596]">
                    <span>4 steps</span>
                    <span>32 (default)</span>
                    <span>128 steps</span>
                  </div>
                </div>

                <div className="space-y-3 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-sm font-semibold text-white">Max Total Tokens per Team Run</div>
                      <p className="mt-0.5 text-xs text-[#9AA4B8]">
                        Shared token budget across all subagents in a single team dispatch.
                      </p>
                    </div>
                    <span className="rounded-lg border border-emerald-400/35 bg-emerald-500/15 px-2.5 py-1 font-mono text-sm font-bold text-emerald-200">
                      {Math.round(settings.swarm_max_total_tokens / 1000)}k
                    </span>
                  </div>
                  <input
                    type="range"
                    min={50_000}
                    max={2_000_000}
                    step={50_000}
                    value={settings.swarm_max_total_tokens}
                    onChange={(e) =>
                      onUpdateSetting(
                        "swarm_max_total_tokens",
                        Math.max(50_000, Math.min(2_000_000, Number(e.target.value) || 400_000)),
                      )
                    }
                    className="w-full accent-emerald-500"
                  />
                  <div className="flex justify-between font-mono text-[10.5px] text-[#7D8596]">
                    <span>50k</span>
                    <span>400k (default)</span>
                    <span>2,000k</span>
                  </div>
                </div>

                <div className="space-y-3 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-sm font-semibold text-white">Subagent Timeout</div>
                      <p className="mt-0.5 text-xs text-[#9AA4B8]">
                        Maximum wall-clock runtime allowed per team dispatch.
                      </p>
                    </div>
                    <span className="rounded-lg border border-amber-400/35 bg-amber-500/15 px-2.5 py-1 font-mono text-sm font-bold text-amber-200">
                      {Math.round(settings.swarm_timeout_seconds / 60)}m
                    </span>
                  </div>
                  <input
                    type="range"
                    min={60}
                    max={1800}
                    step={60}
                    value={settings.swarm_timeout_seconds}
                    onChange={(e) =>
                      onUpdateSetting(
                        "swarm_timeout_seconds",
                        Math.max(60, Math.min(1800, Number(e.target.value) || 600)),
                      )
                    }
                    className="w-full accent-amber-500"
                  />
                  <div className="flex justify-between font-mono text-[10.5px] text-[#7D8596]">
                    <span>1m</span>
                    <span>10m (default)</span>
                    <span>30m</span>
                  </div>
                </div>
              </div>

              <div className="grid w-full grid-cols-1 gap-4 md:grid-cols-2">
                <label className="flex cursor-pointer items-start justify-between gap-4 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
                  <div>
                    <div className="text-sm font-semibold text-white">
                      Automatic Sub-Model Selection
                    </div>
                    <p className="mt-1 text-xs text-[#9AA4B8]">
                      Let the Team Lead pick faster/cheaper connected sub-models for routine
                      exploration or verification (e.g. Opus → Sonnet/Haiku) unless you specify a
                      model.
                    </p>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.swarm_auto_submodels}
                    onChange={(e) => onUpdateSetting("swarm_auto_submodels", e.target.checked)}
                    className="mt-1 h-4 w-4 shrink-0 accent-violet-500"
                  />
                </label>

                <label className="flex cursor-pointer items-start justify-between gap-4 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
                  <div>
                    <div className="text-sm font-semibold text-white">
                      Enable Team Mode by Default on New Chats
                    </div>
                    <p className="mt-1 text-xs text-[#9AA4B8]">
                      Automatically turn Team Mode ON whenever you start a new conversation.
                    </p>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.swarm_default_team_mode}
                    onChange={(e) => onUpdateSetting("swarm_default_team_mode", e.target.checked)}
                    className="mt-1 h-4 w-4 shrink-0 accent-violet-500"
                  />
                </label>
              </div>
            </div>
          </div>
        ) : category === "mobile" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            <MobileRelaySettingsPanel onNotify={onNotify} />
          </div>
        ) : category === "models" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            <ModelVisibilityManager
              availableModels={availableModels}
              favoriteModels={favoriteModels}
              hiddenModels={hiddenModels}
              onToggleFavoriteModel={onToggleFavoriteModel}
              onToggleHiddenModel={onToggleHiddenModel}
              onShowAllModels={onShowAllModels}
            />
          </div>
        ) : category === "adhd" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            {adhdPrefs && onAdhdPrefsChange ? (
              <AdhdModePanel
                prefs={adhdPrefs}
                workspace={workspace}
                onChange={onAdhdPrefsChange}
                onNotify={onNotify}
              />
            ) : (
              <EmptyCategory label="ADHD Mode" />
            )}
          </div>
        ) : category === "instructions" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            <AgentInstructionsPanel
              workspace={workspace}
              onNotify={onNotify}
              onAskInChat={onAskInstructionInChat}
              onAskSparky={onAskInstructionSparky}
            />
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
        ) : category === "worktrees" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            <WorktreeLoggerPanel
              workspace={workspace}
              onNotify={onNotify}
              onWorktreeSummaryChange={onWorktreeSummaryChange}
            />
          </div>
        ) : category === "browser" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            {browserPrefs && onBrowserPrefsChange ? (
              <BrowserSettingsPanel
                prefs={browserPrefs}
                onChange={onBrowserPrefsChange}
                onOpenBrowserView={onOpenBrowserView}
                onNotify={onNotify}
              />
            ) : (
              <EmptyCategory label="Browser" />
            )}
          </div>
        ) : category === "computer_use" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            <ComputerUseSettingsPanel onNotify={onNotify} />
          </div>
        ) : category === "archive" ? (
          <div className="min-h-0 w-full flex-1 overflow-hidden">
            {sections?.archive ?? <EmptyCategory label="Archive & Import" />}
          </div>
        ) : category === "updates" ? (
          <div className="min-h-0 w-full flex-1 overflow-y-auto p-6">
            {sections?.updates ?? <EmptyCategory label="Updates" />}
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
