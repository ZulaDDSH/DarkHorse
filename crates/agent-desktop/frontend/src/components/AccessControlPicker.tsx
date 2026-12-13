import { useEffect, useRef, useState } from "react";
import { AlertCircle, Check, ChevronDown, Lock, ShieldCheck } from "lucide-react";
import type { AccessMode } from "../lib/types";

interface AccessControlPickerProps {
  mode: AccessMode;
  onChange: (mode: AccessMode) => void;
  disabled?: boolean;
  compact?: boolean;
}

interface AccessOption {
  id: AccessMode;
  label: string;
  shortLabel: string;
  description: string;
  pillClass: string;
  iconClass: string;
}

const ACCESS_OPTIONS: AccessOption[] = [
  {
    id: "read_only",
    label: "Read-only",
    shortLabel: "Read-only",
    description: "Inspect files and search only. Blocks file edits, shell, and network tools.",
    pillClass: "border-slate-500/30 bg-[#191B1F] text-slate-300 hover:bg-[#262A32]",
    iconClass: "text-slate-400",
  },
  {
    id: "workspace_write",
    label: "Ask before edits",
    shortLabel: "Ask",
    description: "Reads allowed in workspace. Prompts for approval before edits, shell, or MCP tools.",
    pillClass: "border-sky-500/30 bg-sky-500/10 text-sky-200 hover:bg-sky-500/20",
    iconClass: "text-sky-400",
  },
  {
    id: "full_access",
    label: "Full access",
    shortLabel: "Full access",
    description: "Auto-approves workspace edits, shell commands, network, and MCP tools without prompting.",
    pillClass: "border-orange-500/35 bg-orange-500/10 text-orange-300 hover:bg-orange-500/20",
    iconClass: "text-orange-400",
  },
];

function renderIcon(mode: AccessMode, className: string) {
  if (mode === "full_access") {
    return <AlertCircle className={className} />;
  }
  if (mode === "read_only") {
    return <Lock className={className} />;
  }
  return <ShieldCheck className={className} />;
}

export function AccessControlPicker({
  mode,
  onChange,
  disabled = false,
  compact = false,
}: AccessControlPickerProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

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

  const current = ACCESS_OPTIONS.find((opt) => opt.id === mode) ?? ACCESS_OPTIONS[1];

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        title={`Access control: ${current.label} — ${current.description}`}
        onClick={() => setOpen((prev) => !prev)}
        className={`inline-flex items-center gap-1.5 rounded-lg border font-medium transition disabled:opacity-45 ${
          compact ? "px-2 py-1 text-[11.5px]" : "px-2.5 py-1 text-[12.5px]"
        } ${current.pillClass}`}
      >
        {renderIcon(current.id, `h-3.5 w-3.5 shrink-0 ${current.iconClass}`)}
        <span>{compact ? current.shortLabel : current.label}</span>
        <ChevronDown className="h-3 w-3 opacity-70" />
      </button>

      {open && (
        <div
          role="listbox"
          aria-label="Access control level"
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className="absolute bottom-full left-0 z-50 mb-2 w-72 overflow-hidden rounded-xl border border-[#3a404d] p-1.5 shadow-2xl"
        >
          <div className="px-2.5 py-1 text-[10.5px] font-semibold uppercase tracking-wider text-[#9AA2B1]">
            Access Control
          </div>
          <div className="space-y-1">
            {ACCESS_OPTIONS.map((opt) => {
              const selected = opt.id === mode;
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onClick={() => {
                    onChange(opt.id);
                    setOpen(false);
                  }}
                  className={`flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition ${
                    selected
                      ? "bg-[#262A32] text-[#ECEEF2]"
                      : "text-[#ECEEF2] hover:bg-[#1E2128]"
                  }`}
                >
                  <span className="mt-0.5 shrink-0">
                    {renderIcon(opt.id, `h-3.5 w-3.5 ${opt.iconClass}`)}
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center justify-between gap-2 text-[12.5px] font-medium">
                      <span>{opt.label}</span>
                      {selected && <Check className="h-3.5 w-3.5 shrink-0 text-emerald-400" />}
                    </span>
                    <span className="mt-0.5 block text-[11px] leading-snug text-[#9AA2B1]">
                      {opt.description}
                    </span>
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
