import { Component, StrictMode, type ErrorInfo, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./index.css";

interface ErrorBoundaryState {
  error: Error | null;
}

class AppErrorBoundary extends Component<{ children: ReactNode }, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("DarkHorse render error:", error, info.componentStack);
  }

  render() {
    if (this.state.error) {
      return (
        <div className="flex h-screen w-screen flex-col items-center justify-center bg-[#141518] p-8 text-[#ECEEF2]">
          <div className="w-full max-w-2xl rounded-xl border border-rose-500/40 bg-[#1B1E26] p-6">
            <h1 className="text-lg font-semibold text-rose-300">DarkHorse encountered a UI error</h1>
            <pre className="mt-3 max-h-64 overflow-auto rounded-lg bg-[#111318] p-3 font-mono text-xs text-rose-200">
              {this.state.error.stack || this.state.error.message}
            </pre>
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="mt-4 rounded-lg bg-sky-500 px-4 py-2 text-xs font-semibold text-white hover:bg-sky-400"
            >
              Reload Studio
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

function showFatalOverlay(title: string, detail: string) {
  const rootEl = document.getElementById("root");
  if (!rootEl || rootEl.childElementCount > 0) return;
  const wrap = document.createElement("div");
  wrap.style.cssText =
    "display:flex;height:100vh;width:100vw;align-items:center;justify-content:center;background:#141518;color:#ECEEF2;padding:32px;font-family:system-ui,sans-serif;box-sizing:border-box;";
  const box = document.createElement("div");
  box.style.cssText =
    "max-width:720px;width:100%;border:1px solid rgba(244,63,94,0.45);background:#1B1E26;border-radius:12px;padding:24px;";
  const h = document.createElement("h1");
  h.textContent = title;
  h.style.cssText = "margin:0;font-size:16px;color:#FDA4AF;";
  const pre = document.createElement("pre");
  pre.textContent = detail;
  pre.style.cssText =
    "margin-top:12px;max-height:320px;overflow:auto;background:#111318;padding:12px;border-radius:8px;font-size:12px;color:#FECDD3;white-space:pre-wrap;";
  box.appendChild(h);
  box.appendChild(pre);
  wrap.appendChild(box);
  rootEl.appendChild(wrap);
}

window.addEventListener("error", (event) => {
  const detail = event.error?.stack || event.message || "Unknown window error";
  showFatalOverlay("DarkHorse startup error", detail);
});

window.addEventListener("unhandledrejection", (event) => {
  const reason = event.reason;
  const detail = reason instanceof Error ? reason.stack || reason.message : String(reason);
  showFatalOverlay("DarkHorse startup rejection", detail);
});

const rootEl = document.getElementById("root");
if (rootEl) {
  (window as unknown as { __dhBootMounted?: boolean }).__dhBootMounted = true;
  createRoot(rootEl).render(
    <StrictMode>
      <AppErrorBoundary>
        <App />
      </AppErrorBoundary>
    </StrictMode>,
  );
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    window.setTimeout(() => {
      import("@tauri-apps/api/core")
        .then(({ invoke }) => invoke("window_ready_show"))
        .catch(() => {});
    }, 0);
  }
}
