import { useCallback, useEffect, useRef, useState } from "react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { RotateCcw, Terminal as TerminalIcon, Trash2, X } from "lucide-react";
import {
  listenTerminalExit,
  listenTerminalOutput,
  terminalKill,
  terminalResize,
  terminalSpawn,
  terminalWrite,
} from "../lib/tauri";

export interface EmbeddedTerminalProps {
  sessionId: string;
  cwd?: string | null;
  command?: string;
  title?: string;
}

export function EmbeddedTerminal({
  sessionId,
  cwd,
  command = "freebuff",
  title = "Freebuff CLI Terminal",
}: EmbeddedTerminalProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const [status, setStatus] = useState<"starting" | "running" | "exited" | "error">("starting");
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const spawnProcess = useCallback(async () => {
    setStatus("starting");
    setErrorMsg(null);
    const cols = termRef.current?.cols ?? 120;
    const rows = termRef.current?.rows ?? 32;
    try {
      const result = await terminalSpawn({
        sessionId,
        cwd: cwd ?? null,
        cols,
        rows,
        command,
      });
      if (!result.created && result.replay) {
        termRef.current?.write(result.replay);
      }
      setStatus("running");
      termRef.current?.focus();
    } catch (err) {
      setStatus("error");
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }, [command, cwd, sessionId]);

  const handleRestart = useCallback(async () => {
    await terminalKill(sessionId).catch(() => {});
    termRef.current?.reset();
    await spawnProcess();
  }, [sessionId, spawnProcess]);

  const handleClose = useCallback(async () => {
    await terminalKill(sessionId).catch(() => {});
    setErrorMsg(null);
    setStatus("exited");
  }, [sessionId]);

  const handleClear = useCallback(() => {
    termRef.current?.clear();
    termRef.current?.focus();
  }, []);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const term = new Terminal({
      cursorBlink: true,
      fontSize: 13.5,
      lineHeight: 1.25,
      fontFamily:
        '"Cascadia Code", "JetBrains Mono", "Fira Code", Consolas, ui-monospace, monospace',
      scrollback: 5000,
      theme: {
        background: "#141518",
        foreground: "#ECEEF2",
        cursor: "#A5B4FC",
        cursorAccent: "#141518",
        selectionBackground: "rgba(99, 102, 241, 0.35)",
        black: "#191B1F",
        red: "#F87171",
        green: "#4ADE80",
        yellow: "#FBBF24",
        blue: "#60A5FA",
        magenta: "#C084FC",
        cyan: "#22D3EE",
        white: "#ECEEF2",
        brightBlack: "#687080",
        brightRed: "#FCA5A5",
        brightGreen: "#86EFAC",
        brightYellow: "#FDE68A",
        brightBlue: "#93C5FD",
        brightMagenta: "#D8B4FE",
        brightCyan: "#67E8F9",
        brightWhite: "#FFFFFF",
      },
    });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.open(el);
    fitAddon.fit();

    termRef.current = term;
    fitRef.current = fitAddon;

    const dataDisposable = term.onData((data) => {
      void terminalWrite(sessionId, data).catch(() => {});
    });

    let unlistenOut: (() => void) | null = null;
    let unlistenExit: (() => void) | null = null;
    let disposed = false;

    void (async () => {
      const offOut = await listenTerminalOutput((ev) => {
        if (ev.session_id === sessionId) {
          term.write(ev.data);
        }
      });
      const offExit = await listenTerminalExit((ev) => {
        if (ev.session_id === sessionId) {
          setStatus("exited");
        }
      });
      if (disposed) {
        offOut();
        offExit();
        return;
      }
      unlistenOut = offOut;
      unlistenExit = offExit;
      await spawnProcess();
    })();

    let resizeTimer: number | null = null;
    const observer = new ResizeObserver(() => {
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(() => {
        try {
          fitAddon.fit();
          void terminalResize(sessionId, term.cols, term.rows).catch(() => {});
        } catch {
          void 0;
        }
      }, 60);
    });
    observer.observe(el);

    return () => {
      disposed = true;
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      observer.disconnect();
      dataDisposable.dispose();
      unlistenOut?.();
      unlistenExit?.();
      term.dispose();
      termRef.current = null;
      fitRef.current = null;
    };
  }, [sessionId, spawnProcess]);

  return (
    <div className="flex min-h-0 w-full flex-1 flex-col bg-[#141518]">
      <div className="flex shrink-0 items-center justify-between gap-3 border-b border-[#262A34] bg-[#101217] px-4 py-2">
        <div className="flex min-w-0 items-center gap-2 text-[12px]">
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${
              status === "running"
                ? "bg-emerald-400"
                : status === "starting"
                  ? "animate-pulse bg-amber-400"
                  : status === "error"
                    ? "bg-rose-400"
                    : "bg-[#687080]"
            }`}
          />
          <TerminalIcon className="h-3.5 w-3.5 shrink-0 text-emerald-300" />
          <span className="font-medium text-[#ECEEF2]">{title}</span>
          {cwd && (
            <span className="truncate font-mono text-[11px] text-[#687080]">{cwd}</span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <button
            type="button"
            onClick={handleClear}
            title="Clear terminal screen"
            className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[11.5px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Trash2 className="h-3 w-3" />
            <span>Clear</span>
          </button>
          <button
            type="button"
            onClick={() => void handleRestart()}
            title="Restart Freebuff terminal"
            className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[11.5px] text-[#ECEEF2] transition hover:bg-[#262A32]"
          >
            <RotateCcw className="h-3 w-3" />
            <span>Restart</span>
          </button>
          <button
            type="button"
            onClick={() => void handleClose()}
            title="Close Freebuff terminal session"
            className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[11.5px] text-[#9AA2B1] transition hover:bg-rose-500/15 hover:text-rose-200"
          >
            <X className="h-3 w-3" />
            <span>Close</span>
          </button>
        </div>
      </div>

      {status === "error" && errorMsg && (
        <div className="flex shrink-0 items-center justify-between gap-3 border-b border-rose-500/30 bg-rose-500/10 px-4 py-2 text-[12px] text-rose-200">
          <span className="truncate">{errorMsg}</span>
          <button
            type="button"
            onClick={() => void handleRestart()}
            className="shrink-0 rounded-md border border-rose-400/40 bg-rose-500/20 px-2.5 py-0.5 text-[11px] font-medium hover:bg-rose-500/30"
          >
            Retry
          </button>
        </div>
      )}

      {status === "exited" && (
        <div className="flex shrink-0 items-center justify-between gap-3 border-b border-[#2D313A] bg-[#191B1F] px-4 py-2 text-[12px] text-[#9AA2B1]">
          <span>Freebuff session exited.</span>
          <button
            type="button"
            onClick={() => void handleRestart()}
            className="shrink-0 rounded-md border border-indigo-400/40 bg-indigo-500/20 px-2.5 py-0.5 text-[11px] font-medium text-indigo-100 hover:bg-indigo-500/30"
          >
            Restart Freebuff
          </button>
        </div>
      )}

      <div
        ref={containerRef}
        onClick={() => termRef.current?.focus()}
        className="min-h-0 w-full flex-1 overflow-hidden px-3 py-2"
      />
    </div>
  );
}
