import { useEffect, useMemo, useRef, useState } from "react";
import { Check, ChevronDown, Cpu, Search } from "lucide-react";

export interface ModelPickerProps {
  model: string;
  availableModels: string[];
  pendingModel?: string | null;
  onSelect: (model: string) => void;
  placement?: "top" | "bottom";
  disabled?: boolean;
}

const PROVIDER_ORDER = [
  "Claude",
  "OpenAI",
  "OpenCode",
  "Freebuff",
  "DeepSeek",
  "Gemini",
  "Meta",
  "xAI",
  "OpenRouter",
  "Endpoint",
] as const;

function providerForModel(model: string): string {
  const m = model.trim().toLowerCase();
  if (m.startsWith("opencode/") || m.startsWith("opencode-go/") || m.includes("opencode")) {
    return "OpenCode";
  }
  if (m.startsWith("freebuff") || m.includes("freebuff") || m.includes("fbc/") || m.includes("deepseek-v4")) {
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

function shortModelName(model: string): string {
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
}: ModelPickerProps) {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const itemRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [providerFilter, setProviderFilter] = useState("All");
  const [highlighted, setHighlighted] = useState(0);

  const mergedModels = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const entry of availableModels) {
      const trimmed = entry?.trim();
      if (trimmed && !/^m-[0-9a-f]{6,}$/i.test(trimmed) && !seen.has(trimmed)) {
        seen.add(trimmed);
        out.push(trimmed);
      }
    }
    return out;
  }, [availableModels]);

  const cleanedModels = useMemo(() => {
    if (mergedModels.length <= 1) return mergedModels;
    const filtered = mergedModels.filter((m) => !/^m-[0-9a-f]{6,}$/i.test(m.trim()));
    return filtered.length > 0 ? filtered : mergedModels;
  }, [mergedModels]);

  const selectableValue = pendingModel || model;
  const hasPending = Boolean(pendingModel && pendingModel !== model);
  const isDisabled = disabled || cleanedModels.length === 0;

  const providerCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const m of cleanedModels) {
      const provider = providerForModel(m);
      counts.set(provider, (counts.get(provider) ?? 0) + 1);
    }
    return counts;
  }, [cleanedModels]);

  const presentProviders = PROVIDER_ORDER.filter((provider) => (providerCounts.get(provider) ?? 0) > 0);

  const filteredModels = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return cleanedModels.filter((m) => {
      const provider = providerForModel(m);
      if (providerFilter !== "All" && provider !== providerFilter) return false;
      if (!needle) return true;
      return (
        m.toLowerCase().includes(needle) ||
        provider.toLowerCase().includes(needle) ||
        shortModelName(m).toLowerCase().includes(needle)
      );
    });
  }, [cleanedModels, providerFilter, query]);

  const groupedModels = useMemo(
    () =>
      PROVIDER_ORDER.map((provider) => ({
        provider,
        models: filteredModels.filter((m) => providerForModel(m) === provider),
      })).filter((group) => group.models.length > 0),
    [filteredModels],
  );

  const triggerLabel =
    cleanedModels.length > 0
      ? shortModelName(selectableValue || cleanedModels[0])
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

  useEffect(() => {
    if (open && highlighted >= 0) {
      itemRefs.current[highlighted]?.scrollIntoView({ block: "nearest" });
    }
  }, [highlighted, open]);

  const openPicker = () => {
    if (isDisabled) return;
    if (!open) {
      const index = cleanedModels.indexOf(selectableValue);
      setHighlighted(index >= 0 ? index : 0);
      setQuery("");
      setProviderFilter("All");
    }
    setOpen((value) => !value);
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
    if (filteredModels.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setHighlighted((current) => (current + 1) % filteredModels.length);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setHighlighted((current) => (current - 1 + filteredModels.length) % filteredModels.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      const chosen = filteredModels[highlighted];
      if (chosen) choose(chosen);
    }
  };

  const pillClass = (active: boolean) =>
    `inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium transition ${
      active
        ? "border-indigo-400/50 bg-indigo-500/25 text-indigo-100"
        : "border-[#2D313A] bg-[#141518] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
    }`;

  return (
    <div ref={rootRef} className="relative inline-flex">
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
        className={`inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[13px] transition disabled:opacity-60 ${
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
          className={`absolute z-50 w-[340px] max-w-[calc(100vw-2rem)] overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl ${
            placement === "top" ? "bottom-full left-0 mb-2" : "top-full right-0 mt-2"
          }`}
        >
          <div className="flex flex-wrap items-center gap-1 border-b border-[#2D313A] px-2 py-2">
            <button type="button" onClick={() => { setProviderFilter("All"); setHighlighted(0); }} className={pillClass(providerFilter === "All")}>
              All
              <span className="font-mono text-[10px] opacity-70">{cleanedModels.length}</span>
            </button>
            {presentProviders.map((provider) => (
              <button
                key={provider}
                type="button"
                onClick={() => { setProviderFilter(provider); setHighlighted(0); }}
                className={pillClass(providerFilter === provider)}
              >
                {provider}
                <span className="font-mono text-[10px] opacity-70">{providerCounts.get(provider) ?? 0}</span>
              </button>
            ))}
          </div>

          <div className="border-b border-[#2D313A] px-2 py-2">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#687080]" />
              <input
                ref={searchRef}
                autoFocus
                value={query}
                onChange={(event) => { setQuery(event.target.value); setHighlighted(0); }}
                onKeyDown={handleListKeyDown}
                placeholder="Search models..."
                aria-label="Search models"
                className="w-full rounded-lg border border-[#2D313A] bg-[#141518] py-1.5 pl-8 pr-2.5 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#4B5565]"
              />
            </div>
          </div>

          <div role="listbox" aria-label="Models" className="max-h-64 overflow-y-auto py-1">
            {filteredModels.length === 0 ? (
              <div className="px-3 py-5 text-center text-[12px] text-[#687080]">No models found</div>
            ) : (
              groupedModels.map((group) => (
                <div key={group.provider}>
                  <div className="px-3 pb-1 pt-2 text-[10px] font-semibold uppercase tracking-wider text-[#687080]">
                    {group.provider} · {group.models.length}
                  </div>
                  {group.models.map((m) => {
                    const flatIndex = filteredModels.indexOf(m);
                    const isActive = m === selectableValue;
                    const isHighlighted = flatIndex === highlighted;
                    const isPendingModel = m === pendingModel && m !== model;
                    return (
                      <button
                        key={m}
                        ref={(element) => { itemRefs.current[flatIndex] = element; }}
                        type="button"
                        role="option"
                        aria-selected={isActive}
                        onMouseEnter={() => setHighlighted(flatIndex)}
                        onClick={() => choose(m)}
                        className={`flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left transition ${
                          isHighlighted ? "bg-indigo-500/20 text-[#ECEEF2]" : "text-[#ECEEF2] hover:bg-[#262A32]"
                        }`}
                      >
                        <span className="flex min-w-0 flex-col">
                          <span className="truncate text-[13px] font-medium">{shortModelName(m)}</span>
                          <span className="truncate font-mono text-[11px] text-[#687080]">{m}</span>
                        </span>
                        <span className="flex shrink-0 items-center gap-1.5">
                          {isPendingModel && (
                            <span className="rounded bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-amber-300">Next</span>
                          )}
                          {isActive && <Check className="h-3.5 w-3.5 text-emerald-300" />}
                        </span>
                      </button>
                    );
                  })}
                </div>
              ))
            )}
          </div>

          <div className="border-t border-[#2D313A] px-3 py-1.5 text-[11px] text-[#687080]">
            ↑↓ navigate · Enter select · Esc close
          </div>
        </div>
      )}
    </div>
  );
}
