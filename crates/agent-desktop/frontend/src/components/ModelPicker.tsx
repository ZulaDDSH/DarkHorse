import { useEffect, useMemo, useRef, useState } from "react";
import { Check, ChevronDown, Cpu, Search, SlidersHorizontal, Star, X } from "lucide-react";

export interface ModelPickerProps {
  model: string;
  availableModels: string[];
  pendingModel?: string | null;
  onSelect: (model: string) => void;
  placement?: "top" | "bottom";
  disabled?: boolean;
  favoriteModels?: string[];
  hiddenModels?: string[];
  onToggleFavorite?: (model: string) => void;
  onToggleHidden?: (model: string) => void;
  onShowAllModels?: () => void;
}

export const PROVIDER_ORDER = [
  "Claude",
  "Freebuff",
  "OpenAI",
  "OpenCode",
  "DeepSeek",
  "Gemini",
  "Meta",
  "xAI",
  "OpenRouter",
  "Endpoint",
] as const;

export function providerForModel(model: string): string {
  const m = model.trim().toLowerCase();
  if (m.startsWith("opencode/") || m.startsWith("opencode-go/") || m.includes("opencode")) {
    return "OpenCode";
  }
  if (
    m.startsWith("freebuff") ||
    m.includes("freebuff") ||
    m.includes("flint") ||
    m.includes("codebuff") ||
    m.includes("fbc/") ||
    m.includes("deepseek-v4") ||
    m.includes("deepseek v4")
  ) {
    return "Freebuff";
  }
  if (m.startsWith("openrouter/")) {
    return "OpenRouter";
  }
  if (m.startsWith("deepseek")) {
    return "DeepSeek";
  }
  if (m.startsWith("gemini")) {
    return "Gemini";
  }
  if (m.startsWith("llama") || m.startsWith("meta")) {
    return "Meta";
  }
  if (m.startsWith("grok") || m.startsWith("xai")) {
    return "xAI";
  }
  if (m.startsWith("claude") || m.includes("anthropic")) {
    return "Claude";
  }
  if (
    m.startsWith("gpt") ||
    m.startsWith("o1") ||
    m.startsWith("o3") ||
    m.startsWith("o4") ||
    m.includes("codex") ||
    m.includes("openai") ||
    m.includes("open-ai")
  ) {
    return "OpenAI";
  }
  return "Endpoint";
}

export function shortModelName(model: string): string {
  const trimmed = model.trim();
  if (!trimmed) return "Select model";
  if (/^m-[0-9a-f]{6,}$/i.test(trimmed)) return trimmed;
  const lastSegment = trimmed.includes("/") ? trimmed.split("/").pop() ?? trimmed : trimmed;
  const withoutDate = lastSegment
    .replace(/[-_](?:19|20)\d{2}[-_]\d{2}[-_]\d{2}$/, "")
    .replace(/[-_]\d{8}$/, "")
    .replace(/[-_]latest$/i, "");
  const words = withoutDate
    .replace(/[-_]+/g, " ")
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((word) => {
      const lower = word.toLowerCase();
      if (lower === "gpt") return "GPT";
      if (lower === "claude") return "Claude";
      if (lower === "openai") return "OpenAI";
      if (lower === "deepseek") return "DeepSeek";
      if (/^\d+$/.test(word)) return word;
      return lower.charAt(0).toUpperCase() + lower.slice(1);
    });
  const joined = words.join(" ").replace(/ (\d) (\d)$/, " $1.$2");
  return joined || trimmed;
}

export function ModelPicker({
  model,
  availableModels,
  pendingModel,
  onSelect,
  placement = "bottom",
  disabled = false,
  favoriteModels = [],
  hiddenModels = [],
  onToggleFavorite,
  onToggleHidden,
  onShowAllModels,
}: ModelPickerProps) {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const itemRefs = useRef<Array<HTMLDivElement | null>>([]);
  const keyboardNavRef = useRef(false);

  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [activeTab, setActiveTab] = useState<string>("All");
  const [manageMode, setManageMode] = useState(false);
  const [highlighted, setHighlighted] = useState(-1);
  // Invariant: favorites rows keep their order while a star is removed.
  const [pinnedFavSnapshot, setPinnedFavSnapshot] = useState<string[]>([]);

  const favoriteSet = useMemo(() => new Set(favoriteModels), [favoriteModels]);
  const hiddenSet = useMemo(() => new Set(hiddenModels), [hiddenModels]);

  const selectableValue = pendingModel || model;
  const hasPending = Boolean(pendingModel && pendingModel !== model);

  const allCleanedModels = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const entry of availableModels) {
      const trimmed = entry?.trim();
      if (trimmed && !/^m-[0-9a-f]{6,}$/i.test(trimmed) && !seen.has(trimmed)) {
        seen.add(trimmed);
        out.push(trimmed);
      }
    }
    if (selectableValue?.trim() && !seen.has(selectableValue.trim())) {
      out.unshift(selectableValue.trim());
    }
    return out;
  }, [availableModels, selectableValue]);

  const normalVisibleModels = useMemo(() => {
    const filtered = allCleanedModels.filter(
      (m) => !hiddenSet.has(m) || m === selectableValue,
    );
    return filtered.length > 0 ? filtered : allCleanedModels;
  }, [allCleanedModels, hiddenSet, selectableValue]);

  const visibleModels = useMemo(
    () => (manageMode ? allCleanedModels : normalVisibleModels),
    [allCleanedModels, manageMode, normalVisibleModels],
  );

  const hiddenInCatalogCount = useMemo(
    () => allCleanedModels.filter((m) => hiddenSet.has(m)).length,
    [allCleanedModels, hiddenSet],
  );

  const normalFavoriteVisibleModels = useMemo(
    () => normalVisibleModels.filter((m) => favoriteSet.has(m)),
    [favoriteSet, normalVisibleModels],
  );

  const favoriteVisibleModels = useMemo(
    () => visibleModels.filter((m) => favoriteSet.has(m)),
    [favoriteSet, visibleModels],
  );

  const isDisabled = disabled || allCleanedModels.length === 0;

  const providerCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const m of visibleModels) {
      const provider = providerForModel(m);
      counts.set(provider, (counts.get(provider) ?? 0) + 1);
    }
    return counts;
  }, [visibleModels]);

  const presentProviders = PROVIDER_ORDER.filter(
    (provider) => (providerCounts.get(provider) ?? 0) > 0,
  );

  const isSearching = query.trim().length > 0;

  const displayedModels = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (needle) {
      return visibleModels.filter((m) => {
        const provider = providerForModel(m);
        return (
          m.toLowerCase().includes(needle) ||
          provider.toLowerCase().includes(needle) ||
          shortModelName(m).toLowerCase().includes(needle)
        );
      });
    }
    if (activeTab === "Favorites") {
      const merged = new Set<string>(favoriteVisibleModels);
      for (const m of pinnedFavSnapshot) {
        if (visibleModels.includes(m)) merged.add(m);
      }
      return visibleModels.filter((m) => merged.has(m));
    }
    if (activeTab === "All") {
      return visibleModels;
    }
    return visibleModels.filter((m) => providerForModel(m) === activeTab);
  }, [activeTab, favoriteVisibleModels, pinnedFavSnapshot, query, visibleModels]);

  const triggerLabel =
    allCleanedModels.length > 0
      ? shortModelName(selectableValue || visibleModels[0] || allCleanedModels[0])
      : "Connect a provider in Settings";

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  // The list must scroll into view only on keyboard navigation, not on hover.
  useEffect(() => {
    if (open && keyboardNavRef.current && highlighted >= 0) {
      itemRefs.current[highlighted]?.scrollIntoView({ block: "nearest" });
      keyboardNavRef.current = false;
    }
  }, [highlighted, open]);

  const openPicker = () => {
    if (isDisabled) return;
    if (!open) {
      setQuery("");
      setManageMode(false);
      setHighlighted(-1);
      if (normalFavoriteVisibleModels.length > 0) {
        setActiveTab("Favorites");
        setPinnedFavSnapshot(normalFavoriteVisibleModels);
      } else {
        const normalCounts = new Map<string, number>();
        for (const m of normalVisibleModels) {
          const provider = providerForModel(m);
          normalCounts.set(provider, (normalCounts.get(provider) ?? 0) + 1);
        }
        const normalPresent = PROVIDER_ORDER.filter(
          (provider) => (normalCounts.get(provider) ?? 0) > 0,
        );
        const currentProvider = selectableValue ? providerForModel(selectableValue) : "";
        const initialTab =
          currentProvider && (normalCounts.get(currentProvider) ?? 0) > 0
            ? currentProvider
            : normalPresent[0] ?? "All";
        setActiveTab(initialTab);
        setPinnedFavSnapshot([]);
      }
    }
    setOpen((value) => !value);
  };

  const selectTab = (tab: string) => {
    setActiveTab(tab);
    setHighlighted(-1);
    if (tab === "Favorites") {
      setPinnedFavSnapshot(favoriteVisibleModels);
    } else {
      setPinnedFavSnapshot([]);
    }
  };

  const choose = (nextModel: string) => {
    onSelect(nextModel);
    setOpen(false);
  };

  const handleListKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      setOpen(false);
      return;
    }
    if (event.target !== searchRef.current) return;
    if (displayedModels.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      keyboardNavRef.current = true;
      setHighlighted((current) =>
        current < 0 ? 0 : (current + 1) % displayedModels.length,
      );
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      keyboardNavRef.current = true;
      setHighlighted((current) =>
        current <= 0 ? displayedModels.length - 1 : current - 1,
      );
    } else if (event.key === "Enter" && !manageMode) {
      event.preventDefault();
      const idx = highlighted >= 0 ? highlighted : 0;
      const chosen = displayedModels[idx];
      if (chosen) choose(chosen);
    }
  };

  const showFavoritesTab = favoriteVisibleModels.length > 0 || activeTab === "Favorites";

  const statusText = manageMode
    ? "Toggle models on or off"
    : isSearching
      ? `${displayedModels.length} match${displayedModels.length === 1 ? "" : "es"}`
      : activeTab === "Favorites"
        ? `${favoriteVisibleModels.length} favorite${favoriteVisibleModels.length === 1 ? "" : "s"}`
        : activeTab === "All"
          ? `${displayedModels.length} models`
          : `${displayedModels.length} ${activeTab} model${displayedModels.length === 1 ? "" : "s"}`;

  return (
    <div ref={rootRef} className="relative inline-flex select-none">
      <button
        type="button"
        disabled={isDisabled}
        aria-label="Model"
        aria-haspopup="listbox"
        aria-expanded={open}
        title={
          hasPending
            ? `Current turn finishes on ${model}. Switches to ${pendingModel} on your next turn.`
            : "Select model (can be changed mid-turn)"
        }
        onClick={openPicker}
        className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[13px] transition disabled:opacity-60 ${
          hasPending
            ? "border-amber-500/45 bg-[#191B1F] text-[#ECEEF2]"
            : "border-[#2D313A] bg-[#191B1F] text-[#ECEEF2] hover:bg-[#262A32]"
        }`}
      >
        <Cpu className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
        <span className="max-w-[190px] truncate font-medium">{triggerLabel}</span>
        {hasPending && (
          <span className="shrink-0 rounded bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-amber-300">
            Next turn
          </span>
        )}
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 text-[#9AA2B1] transition-transform ${open ? "rotate-180" : ""}`}
        />
      </button>

      {open && !isDisabled && (
        <div
          onKeyDown={handleListKeyDown}
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className={`absolute z-50 w-[520px] max-w-[calc(100vw-2rem)] select-none overflow-hidden rounded-2xl border border-[#343A46] shadow-2xl ${
            placement === "top" ? "bottom-full left-0 mb-2" : "top-full right-0 mt-2"
          }`}
        >
          {/* Top Search Bar */}
          <div className="border-b border-[#262A34] px-3 py-2.5">
            <div className="relative">
              <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[#6E7787]" />
              <input
                ref={searchRef}
                autoFocus
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                  setHighlighted(-1);
                }}
                placeholder={manageMode ? "Filter models to show or hide..." : "Search any model..."}
                aria-label="Search models"
                className="w-full rounded-xl border border-[#2D313A] bg-[#101217] py-2 pl-9 pr-8 text-[13.5px] text-[#F1F3F7] outline-none placeholder:text-[#6E7787] focus:border-indigo-400/50"
              />
              {query && (
                <button
                  type="button"
                  aria-label="Clear search"
                  onClick={() => {
                    setQuery("");
                    setHighlighted(-1);
                    searchRef.current?.focus();
                  }}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-md p-1 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#F1F3F7]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>
          </div>

          {/* Two-Pane Body: fixed height so nothing ever jumps */}
          <div className="flex h-[380px] min-h-0">
            {/* Left Provider Rail */}
            <div className="flex w-[156px] shrink-0 flex-col justify-between border-r border-[#262A34] bg-[#101217] p-2">
              <div className="space-y-1 overflow-y-auto">
                {showFavoritesTab && (
                  <button
                    type="button"
                    onClick={() => selectTab("Favorites")}
                    className={`flex w-full items-center justify-between gap-2 rounded-xl px-2.5 py-2 text-left text-[12.5px] font-medium transition ${
                      !isSearching && activeTab === "Favorites"
                        ? "bg-amber-500/15 text-amber-200 ring-1 ring-amber-400/30"
                        : "text-[#C5CBD6] hover:bg-[#1C1F27] hover:text-[#F1F3F7]"
                    }`}
                  >
                    <span className="flex items-center gap-1.5 truncate">
                      <Star className="h-3.5 w-3.5 shrink-0 fill-amber-400 text-amber-400" />
                      <span className="truncate">Favorites</span>
                    </span>
                    <span className="font-mono text-[11px] text-[#7D8696]">
                      {favoriteVisibleModels.length}
                    </span>
                  </button>
                )}

                {showFavoritesTab && <div className="my-1.5 border-t border-[#232730]" />}

                {presentProviders.map((provider) => {
                  const isSelected = !isSearching && activeTab === provider;
                  return (
                    <button
                      key={provider}
                      type="button"
                      onClick={() => selectTab(provider)}
                      className={`flex w-full items-center justify-between gap-2 rounded-xl px-2.5 py-2 text-left text-[12.5px] font-medium transition ${
                        isSelected
                          ? "bg-indigo-500/20 text-indigo-100 ring-1 ring-indigo-400/35"
                          : "text-[#9AA2B1] hover:bg-[#1C1F27] hover:text-[#F1F3F7]"
                      }`}
                    >
                      <span className="truncate">{provider}</span>
                      <span className="font-mono text-[11px] opacity-70">
                        {providerCounts.get(provider) ?? 0}
                      </span>
                    </button>
                  );
                })}
              </div>

              <div className="border-t border-[#232730] pt-2">
                <button
                  type="button"
                  onClick={() => selectTab("All")}
                  className={`flex w-full items-center justify-between gap-2 rounded-xl px-2.5 py-2 text-left text-[12px] font-medium transition ${
                    !isSearching && activeTab === "All"
                      ? "bg-indigo-500/20 text-indigo-100 ring-1 ring-indigo-400/35"
                      : "text-[#8B93A3] hover:bg-[#1C1F27] hover:text-[#ECEEF2]"
                  }`}
                >
                  <span className="truncate">All models</span>
                  <span className="font-mono text-[11px] opacity-70">{visibleModels.length}</span>
                </button>
              </div>
            </div>

            {/* Right Model List */}
            <div
              role="listbox"
              aria-label="Models"
              className="flex-1 space-y-1.5 overflow-y-auto p-3"
            >
              {displayedModels.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center gap-2 px-4 text-center">
                  <p className="text-[13px] font-medium text-[#C5CBD6]">
                    {isSearching ? `No models match "${query}"` : "No models in this tab"}
                  </p>
                  {isSearching && (
                    <button
                      type="button"
                      onClick={() => {
                        setQuery("");
                        searchRef.current?.focus();
                      }}
                      className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1 text-[12px] text-[#ECEEF2] hover:bg-[#262A32]"
                    >
                      Clear search
                    </button>
                  )}
                </div>
              ) : (
                displayedModels.map((m, idx) => {
                  const isActive = m === selectableValue;
                  const isHighlighted = idx === highlighted;
                  const isPendingModel = m === pendingModel && m !== model;
                  const isFav = favoriteSet.has(m);
                  const isHidden = hiddenSet.has(m);
                  const provider = providerForModel(m);

                  return (
                    <div
                      key={m}
                      ref={(element) => {
                        itemRefs.current[idx] = element;
                      }}
                      role="option"
                      aria-selected={isActive}
                      onClick={() => {
                        if (manageMode && onToggleHidden) {
                          onToggleHidden(m);
                        } else {
                          choose(m);
                        }
                      }}
                      className={`group flex w-full cursor-pointer items-center justify-between gap-3 rounded-xl border px-3 py-2.5 text-left transition ${
                        isActive && !manageMode
                          ? "border-emerald-500/35 bg-emerald-500/10 text-[#F1F3F7]"
                          : isHighlighted
                            ? "border-indigo-400/40 bg-indigo-500/15 text-[#F1F3F7]"
                            : "border-transparent bg-[#181B22]/70 text-[#ECEEF2] hover:border-[#2E3440] hover:bg-[#1E222B]"
                      } ${isHidden || (activeTab === "Favorites" && !isFav && !isSearching) ? "opacity-50" : ""}`}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="truncate text-[13.5px] font-medium leading-snug">
                            {shortModelName(m)}
                          </span>
                          {(isSearching || activeTab === "Favorites" || activeTab === "All") && (
                            <span className="shrink-0 rounded-md bg-[#232733] px-1.5 py-0.5 text-[10px] font-medium text-[#9AA2B1]">
                              {provider}
                            </span>
                          )}
                          {isPendingModel && (
                            <span className="shrink-0 rounded-md bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-amber-300">
                              Next turn
                            </span>
                          )}
                        </div>
                        <div className="mt-0.5 truncate font-mono text-[11px] text-[#6E7787]">
                          {m}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        {!manageMode && isActive && (
                          <Check className="h-4 w-4 text-emerald-400" />
                        )}
                        {onToggleFavorite && (
                          <button
                            type="button"
                            aria-label={isFav ? `Remove ${m} from favorites` : `Favorite ${m}`}
                            title={isFav ? "Remove from favorites" : "Add to favorites"}
                            onClick={(e) => {
                              e.stopPropagation();
                              onToggleFavorite(m);
                            }}
                            className={`flex h-7 w-7 items-center justify-center rounded-lg transition ${
                              isFav
                                ? "text-amber-400 hover:bg-amber-500/15"
                                : "text-[#6E7787] hover:bg-[#262A34] hover:text-amber-300"
                            }`}
                          >
                            <Star className={`h-4 w-4 ${isFav ? "fill-amber-400" : ""}`} />
                          </button>
                        )}
                        {manageMode && onToggleHidden && (
                          <button
                            type="button"
                            role="switch"
                            aria-checked={!isHidden}
                            aria-label={isHidden ? `Show ${m}` : `Hide ${m}`}
                            title={isHidden ? "Show model in picker" : "Hide model from picker"}
                            onClick={(e) => {
                              e.stopPropagation();
                              onToggleHidden(m);
                            }}
                            className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition ${
                              !isHidden
                                ? "border-indigo-400/50 bg-indigo-500"
                                : "border-[#2D313A] bg-[#141518]"
                            }`}
                          >
                            <span
                              className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                                !isHidden ? "translate-x-4" : "translate-x-0.5"
                              }`}
                            />
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </div>

          {/* Calm Bottom Bar */}
          <div className="flex items-center justify-between gap-2 border-t border-[#262A34] bg-[#101217] px-3.5 py-2 text-[11.5px] text-[#7D8696]">
            <span>{statusText}</span>
            {onToggleHidden && (
              <div className="flex shrink-0 items-center gap-2">
                {manageMode && hiddenInCatalogCount > 0 && onShowAllModels && (
                  <button
                    type="button"
                    onClick={() => onShowAllModels()}
                    className="rounded-lg px-2 py-1 text-[11.5px] font-medium text-indigo-300 transition hover:bg-indigo-500/15"
                  >
                    Show all
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    setManageMode((v) => !v);
                    setHighlighted(-1);
                  }}
                  className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11.5px] font-medium transition ${
                    manageMode
                      ? "border-indigo-400/50 bg-indigo-500/25 text-indigo-100"
                      : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                  }`}
                >
                  <SlidersHorizontal className="h-3.5 w-3.5" />
                  <span>
                    {manageMode
                      ? "Done"
                      : hiddenInCatalogCount > 0
                        ? `Manage (${hiddenInCatalogCount} hidden)`
                        : "Manage"}
                  </span>
                </button>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
