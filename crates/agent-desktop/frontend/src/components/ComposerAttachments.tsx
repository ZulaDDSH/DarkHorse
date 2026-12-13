import { useEffect, useMemo, useState } from "react";
import { FileCode2, FileText, Folder, Image as ImageIcon, X } from "lucide-react";
import { workspaceListFiles } from "../lib/tauri";

export interface ComposerAttachment {
  id: string;
  name: string;
  size: number;
  kind: "image" | "file";
  mimeType: string;
  previewUrl?: string;
  textContent?: string;
}

const MAX_TEXT_PREVIEW_BYTES = 32 * 1024;
const MAX_IMAGE_BYTES = 8 * 1024 * 1024;

function isLikelyTextFile(file: File): boolean {
  if (file.type.startsWith("text/")) return true;
  if (
    file.type === "application/json" ||
    file.type === "application/xml" ||
    file.type === "application/javascript" ||
    file.type === "application/typescript"
  ) {
    return true;
  }
  const lower = file.name.toLowerCase();
  return /\.(ts|tsx|js|jsx|mjs|cjs|rs|py|go|java|kt|c|cc|cpp|h|hpp|cs|rb|php|sh|ps1|bat|md|txt|json|yaml|yml|toml|ini|env|sql|html|css|scss|svg|csv|log|xml)$/.test(
    lower,
  );
}

function readAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : "");
    reader.onerror = () => reject(reader.error ?? new Error("Failed to read file"));
    reader.readAsDataURL(file);
  });
}

export async function readUploadedFiles(
  files: FileList | File[],
): Promise<ComposerAttachment[]> {
  const arr = Array.from(files);
  const out: ComposerAttachment[] = [];

  for (const file of arr) {
    const id = `att-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    if (file.type.startsWith("image/")) {
      if (file.size > MAX_IMAGE_BYTES) continue;
      try {
        const previewUrl = await readAsDataUrl(file);
        out.push({
          id,
          name: file.name || "pasted-image.png",
          size: file.size,
          kind: "image",
          mimeType: file.type,
          previewUrl,
        });
      } catch {
        continue;
      }
      continue;
    }

    let textContent: string | undefined;
    if (isLikelyTextFile(file)) {
      try {
        const slice = file.slice(0, MAX_TEXT_PREVIEW_BYTES);
        textContent = await slice.text();
        if (file.size > MAX_TEXT_PREVIEW_BYTES) {
          textContent += "\n...[truncated at 32 KB]";
        }
      } catch {
        textContent = undefined;
      }
    }

    out.push({
      id,
      name: file.name,
      size: file.size,
      kind: "file",
      mimeType: file.type || "application/octet-stream",
      textContent,
    });
  }

  return out;
}

export function formatFileSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

export function formatAttachmentsForPrompt(attachments: ComposerAttachment[]): string {
  if (attachments.length === 0) return "";
  const blocks: string[] = [];
  for (const att of attachments) {
    if (att.kind === "image") {
      blocks.push(
        `[Attached Image: ${att.name} (${att.mimeType}, ${formatFileSize(att.size)})]`,
      );
    } else if (att.textContent !== undefined) {
      blocks.push(
        `[Attached File: ${att.name} (${formatFileSize(att.size)})]\n\`\`\`\n${att.textContent}\n\`\`\``,
      );
    } else {
      blocks.push(
        `[Attached File: ${att.name} (${att.mimeType}, ${formatFileSize(att.size)})]`,
      );
    }
  }
  return blocks.join("\n\n");
}

export function AttachmentStrip({
  attachments,
  onRemove,
}: {
  attachments: ComposerAttachment[];
  onRemove: (id: string) => void;
}) {
  const [lightboxImage, setLightboxImage] = useState<ComposerAttachment | null>(null);

  useEffect(() => {
    if (!lightboxImage) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setLightboxImage(null);
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [lightboxImage]);

  if (attachments.length === 0) return null;
  return (
    <>
      <div className="mb-2 flex flex-wrap items-center gap-2">
        {attachments.map((att) =>
          att.kind === "image" && att.previewUrl ? (
            <div
              key={att.id}
              className="group relative flex items-center gap-2 rounded-lg border border-[#2D313A] bg-[#141518] p-1 pr-2.5 transition hover:border-indigo-400/50"
              title={`${att.name} (${formatFileSize(att.size)}) — click to preview`}
            >
              <button
                type="button"
                onClick={() => setLightboxImage(att)}
                className="flex min-w-0 items-center gap-2 text-left"
              >
                <img
                  src={att.previewUrl}
                  alt={att.name}
                  className="h-11 w-11 shrink-0 rounded-md object-cover ring-1 ring-white/10 transition group-hover:ring-indigo-400/60"
                />
                <div className="min-w-0 max-w-[130px]">
                  <div className="truncate text-[11.5px] font-medium text-[#ECEEF2]">
                    {att.name}
                  </div>
                  <div className="flex items-center gap-1 font-mono text-[10px] text-[#687080]">
                    <ImageIcon className="h-2.5 w-2.5 text-sky-400" />
                    <span>{formatFileSize(att.size)}</span>
                  </div>
                </div>
              </button>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  if (lightboxImage?.id === att.id) setLightboxImage(null);
                  onRemove(att.id);
                }}
                aria-label={`Remove ${att.name}`}
                className="absolute -right-1.5 -top-1.5 flex h-4.5 w-4.5 items-center justify-center rounded-full border border-[#3a404d] bg-[#191B1F] text-[#9AA2B1] transition hover:bg-rose-500/80 hover:text-white"
              >
                <X className="h-2.5 w-2.5" />
              </button>
            </div>
          ) : (
            <div
              key={att.id}
              className="inline-flex max-w-[220px] items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[11.5px] text-[#ECEEF2]"
              title={`${att.name} (${formatFileSize(att.size)})`}
            >
              <FileText className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
              <span className="min-w-0 truncate">{att.name}</span>
              <span className="shrink-0 font-mono text-[10px] text-[#687080]">
                {formatFileSize(att.size)}
              </span>
              <button
                type="button"
                onClick={() => onRemove(att.id)}
                aria-label={`Remove ${att.name}`}
                className="ml-0.5 shrink-0 rounded p-0.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-rose-300"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          ),
        )}
      </div>

      {lightboxImage?.previewUrl && (
        <div
          role="dialog"
          aria-label={`Preview ${lightboxImage.name}`}
          onClick={() => setLightboxImage(null)}
          className="fixed inset-0 z-[90] flex flex-col items-center justify-center bg-black/80 p-6 backdrop-blur-sm"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="relative flex max-h-[90vh] max-w-[92vw] flex-col items-center gap-2"
          >
            <button
              type="button"
              onClick={() => setLightboxImage(null)}
              aria-label="Close image preview"
              className="absolute -right-3 -top-3 flex h-8 w-8 items-center justify-center rounded-full border border-white/20 bg-[#14161c] text-white shadow-lg transition hover:bg-rose-500"
            >
              <X className="h-4 w-4" />
            </button>
            <img
              src={lightboxImage.previewUrl}
              alt={lightboxImage.name}
              className="max-h-[82vh] max-w-[88vw] rounded-xl border border-white/15 object-contain shadow-2xl"
            />
            <div className="rounded-full border border-white/10 bg-[#14161c]/90 px-3 py-1 font-mono text-[11.5px] text-slate-300">
              {lightboxImage.name} · {formatFileSize(lightboxImage.size)} · Click outside or press Esc to close
            </div>
          </div>
        </div>
      )}
    </>
  );
}

export function CheckeredFlagIcon({ className = "h-3.5 w-3.5" }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.9"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      aria-hidden="true"
    >
      <path d="M5 3v18" />
      <path d="M5 4h14l-2 5 2 5H5" />
      <rect x="6" y="5" width="3" height="3" fill="currentColor" stroke="none" />
      <rect x="12" y="5" width="3" height="3" fill="currentColor" stroke="none" />
      <rect x="9" y="8" width="3" height="3" fill="currentColor" stroke="none" />
      <rect x="15" y="8" width="2.5" height="3" fill="currentColor" stroke="none" />
      <rect x="6" y="11" width="3" height="2.5" fill="currentColor" stroke="none" />
      <rect x="12" y="11" width="3" height="2.5" fill="currentColor" stroke="none" />
    </svg>
  );
}

export function extractAtMention(text: string): { query: string; startIndex: number } | null {
  const match = /(?:^|\s)@([^\s@]*)$/.exec(text);
  if (!match) return null;
  const full = match[0];
  const atOffset = full.lastIndexOf("@");
  return {
    query: match[1] ?? "",
    startIndex: match.index + atOffset,
  };
}

export function useAtFileMention(
  text: string,
  workspacePath: string | null | undefined,
  dismissed: boolean,
) {
  const mention = useMemo(() => (dismissed ? null : extractAtMention(text)), [dismissed, text]);
  const [matches, setMatches] = useState<string[]>([]);

  useEffect(() => {
    if (!mention) {
      setMatches([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void workspaceListFiles(workspacePath ?? null, mention.query)
        .then((files) => {
          if (!cancelled) setMatches(files.slice(0, 10));
        })
        .catch(() => {
          if (!cancelled) setMatches([]);
        });
    }, 80);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [mention, workspacePath]);

  return { mention, matches };
}

export function AtFileMenu({
  matches,
  selectedIndex,
  onSelect,
}: {
  matches: string[];
  selectedIndex: number;
  onSelect: (path: string) => void;
}) {
  if (matches.length === 0) return null;
  return (
    <div
      role="listbox"
      aria-label="Workspace files and folders"
      style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
      className="absolute bottom-full left-0 right-0 z-50 mb-2 overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl"
    >
      <div className="flex items-center justify-between border-b border-[#2D313A] px-3 py-1.5 text-[11px] text-[#9AA2B1]">
        <span className="inline-flex items-center gap-1.5 font-medium text-[#ECEEF2]">
          <FileCode2 className="h-3 w-3 text-sky-400" />
          Workspace Files &amp; Folders (@)
        </span>
        <span>↑↓ navigate · Tab/Enter select · Esc close</span>
      </div>
      <div className="max-h-56 overflow-y-auto py-1">
        {matches.map((relPath, idx) => {
          const isDir = relPath.endsWith("/");
          const selected = idx === selectedIndex;
          return (
            <button
              key={relPath}
              type="button"
              role="option"
              aria-selected={selected}
              onMouseDown={(e) => {
                e.preventDefault();
                onSelect(relPath);
              }}
              className={`flex w-full items-center gap-2 px-3 py-1.5 text-left font-mono text-[12px] transition ${
                selected ? "bg-indigo-500/20 text-[#ECEEF2]" : "text-[#ECEEF2] hover:bg-[#262A32]"
              }`}
            >
              {isDir ? (
                <Folder className="h-3.5 w-3.5 shrink-0 text-amber-300" />
              ) : (
                <FileCode2 className="h-3.5 w-3.5 shrink-0 text-sky-400" />
              )}
              <span className="min-w-0 truncate">{relPath}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
