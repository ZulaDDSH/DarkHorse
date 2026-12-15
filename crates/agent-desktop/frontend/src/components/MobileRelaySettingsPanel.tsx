import { useCallback, useEffect, useState } from "react";
import QRCode from "qrcode";
import {
  Check,
  Copy,
  KeyRound,
  QrCode,
  RefreshCw,
  ShieldCheck,
  Smartphone,
  Trash2,
} from "lucide-react";
import {
  EMPTY_MOBILE_RELAY_STATUS,
  mobileRelayConfigure,
  mobileRelayCreatePairing,
  mobileRelayRevokeDevice,
  mobileRelayRotateKeys,
  mobileRelayStatus,
  type MobileRelayStatus,
  type PairingTicket,
} from "../lib/mobileRelay";

interface MobileRelaySettingsPanelProps {
  onNotify?: (message: string, isError?: boolean) => void;
}

export function MobileRelaySettingsPanel({ onNotify }: MobileRelaySettingsPanelProps) {
  const [status, setStatus] = useState<MobileRelayStatus>(EMPTY_MOBILE_RELAY_STATUS);
  const [relayUrlInput, setRelayUrlInput] = useState("");
  const [editingEndpoint, setEditingEndpoint] = useState(false);
  const [saving, setSaving] = useState(false);
  const [pairing, setPairing] = useState(false);
  const [ticket, setTicket] = useState<PairingTicket | null>(null);
  const [qrDataUrl, setQrDataUrl] = useState<string>("");
  const [secondsLeft, setSecondsLeft] = useState<number>(0);
  const [copied, setCopied] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const next = await mobileRelayStatus();
      setStatus(next);
    } catch {
      void 0;
    }
  }, []);

  useEffect(() => {
    void refresh();
    const id = window.setInterval(() => void refresh(), 4000);
    return () => window.clearInterval(id);
  }, [refresh]);

  useEffect(() => {
    if (!ticket) {
      setSecondsLeft(0);
      setQrDataUrl("");
      return;
    }
    let cancelled = false;
    void QRCode.toDataURL(ticket.pairing_url, {
      width: 240,
      margin: 2,
      color: { dark: "#0d0f14", light: "#ffffff" },
    })
      .then((url) => {
        if (!cancelled) setQrDataUrl(url);
      })
      .catch(() => {
        if (!cancelled) setQrDataUrl("");
      });

    let rotating = false;
    let isRotating = rotating;
    let rotateStarted = { current: isRotating };
    const updateCountdown = () => {
      const rem = Math.max(
        0,
        Math.floor((new Date(ticket.expires_at).getTime() - Date.now()) / 1000),
      );
      setSecondsLeft(rem);
      if (rem === 0 && !rotateStarted.current) {
        rotateStarted.current = true;
        void mobileRelayCreatePairing(true)
          .then((nextTicket) => {
            if (!cancelled) setTicket(nextTicket);
          })
          .catch(() => {
            if (!cancelled) setTicket(null);
          });
      }
    };
    updateCountdown();
    const timer = window.setInterval(updateCountdown, 1000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [ticket]);

  const hasConfiguredEndpoint = Boolean(status.relay_url?.trim());

  const handleSave = async (nextEnabled?: boolean) => {
    setSaving(true);
    try {
      const enabled = nextEnabled ?? status.enabled;
      const effectiveUrl = relayUrlInput.trim() || status.relay_url.trim();
      const next = await mobileRelayConfigure(effectiveUrl, enabled);
      setStatus(next);
      setRelayUrlInput("");
      setEditingEndpoint(false);
      if (!enabled) {
        setTicket(null);
      }
      onNotify?.(
        enabled ? "Mobile Companion enabled and connecting" : "Mobile Companion saved",
      );
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const handleCreatePairing = async () => {
    setPairing(true);
    try {
      if (relayUrlInput.trim() && relayUrlInput.trim() !== status.relay_url) {
        const next = await mobileRelayConfigure(relayUrlInput.trim(), true);
        setStatus(next);
        setRelayUrlInput("");
        setEditingEndpoint(false);
      }
      const created = await mobileRelayCreatePairing();
      setTicket(created);
      onNotify?.("Generated auto-rotating single-use pairing QR code (rotates every 60s)");
      void refresh();
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setPairing(false);
    }
  };

  const handleCopyLink = async () => {
    if (!ticket) return;
    try {
      await navigator.clipboard.writeText(ticket.pairing_url);
      setCopied(true);
      onNotify?.("Copied pairing link (keep private — expires in 5 min)");
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      onNotify?.("Could not copy link to clipboard", true);
    }
  };

  const handleRevoke = async (deviceId: string, name: string) => {
    try {
      const next = await mobileRelayRevokeDevice(deviceId);
      setStatus(next);
      onNotify?.(`Revoked "${name}"`);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleRotateKeys = async () => {
    try {
      const next = await mobileRelayRotateKeys();
      setStatus(next);
      setTicket(null);
      onNotify?.("Rotated encryption keys and unpaired all phones");
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    }
  };

  return (
    <div className="w-full space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
        <div className="space-y-1">
          <div className="flex items-center gap-2 text-base font-semibold text-white">
            <Smartphone className="h-5 w-5 text-sky-400" />
            <span>Mobile Companion (End-to-End Encrypted)</span>
          </div>
          <p className="text-xs text-[#9AA4B8]">
            Connect from your phone anywhere on 5G or Wi-Fi with zero open ports. All messages,
            diffs, and approvals are encrypted end-to-end with AES-256-GCM.
          </p>
        </div>
        <div className="flex items-center gap-3">
          <span
            className={`inline-flex items-center gap-2 rounded-full border px-3 py-1 text-xs font-medium ${
              status.connected
                ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-200"
                : status.enabled
                  ? "border-amber-500/40 bg-amber-500/15 text-amber-200"
                  : "border-white/10 bg-white/[0.04] text-[#9AA4B8]"
            }`}
          >
            <span
              className={`h-2 w-2 rounded-full ${
                status.connected
                  ? "bg-emerald-400"
                  : status.enabled
                    ? "bg-amber-400"
                    : "bg-zinc-500"
              }`}
            />
            {status.connected
              ? `Connected (${status.connected_clients} phone${status.connected_clients === 1 ? "" : "s"} live)`
              : status.enabled
                ? "Connecting..."
                : "Off"}
          </span>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleSave(!status.enabled)}
            className={`rounded-xl border px-3.5 py-2 text-xs font-semibold transition ${
              status.enabled
                ? "border-rose-500/40 bg-rose-500/15 text-rose-200 hover:bg-rose-500/25"
                : "border-sky-500/45 bg-sky-500/20 text-sky-100 hover:bg-sky-500/30"
            }`}
          >
            {status.enabled ? "Turn Off" : "Enable Mobile"}
          </button>
        </div>
      </div>

      {status.last_error && (
        <div className="rounded-xl border border-rose-500/35 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-200">
          Connection status: {status.last_error}
        </div>
      )}

      <div className="grid w-full grid-cols-1 gap-5 lg:grid-cols-2">
        <div className="space-y-4 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
          <div className="flex items-center gap-2 text-sm font-semibold text-white">
            <ShieldCheck className="h-4 w-4 text-emerald-400" />
            <span>Connection &amp; QR Pairing</span>
          </div>
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="block text-xs font-medium text-[#A8B2C5]">
                Private Connection Endpoint
              </label>
              {hasConfiguredEndpoint && !editingEndpoint && (
                <span className="rounded-full border border-emerald-500/35 bg-emerald-500/15 px-2 py-0.5 text-[10.5px] font-medium text-emerald-200">
                  Configured (hidden)
                </span>
              )}
            </div>
            {hasConfiguredEndpoint && !editingEndpoint ? (
              <div className="flex items-center justify-between gap-2 rounded-xl border border-white/10 bg-[#0F1219] px-3 py-2 text-xs text-[#9AA4B8]">
                <span>Private endpoint saved locally (hidden for privacy)</span>
                <button
                  type="button"
                  onClick={() => setEditingEndpoint(true)}
                  className="shrink-0 rounded-lg border border-white/10 bg-white/[0.06] px-2.5 py-1 text-[11px] font-medium text-white hover:bg-white/[0.12]"
                >
                  Change
                </button>
              </div>
            ) : (
              <div className="flex gap-2">
                <input
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  value={relayUrlInput}
                  onChange={(e) => setRelayUrlInput(e.target.value)}
                  placeholder="Paste private HTTPS endpoint…"
                  className="min-w-0 flex-1 rounded-xl border border-white/10 bg-[#0F1219] px-3 py-2 text-xs text-white outline-none focus:border-sky-400/60"
                />
                <button
                  type="button"
                  disabled={saving || !relayUrlInput.trim()}
                  onClick={() => void handleSave(status.enabled)}
                  className="rounded-xl border border-white/10 bg-white/[0.06] px-3.5 py-2 text-xs font-medium text-white hover:bg-white/[0.12] disabled:opacity-45"
                >
                  Save
                </button>
                {editingEndpoint && (
                  <button
                    type="button"
                    onClick={() => {
                      setRelayUrlInput("");
                      setEditingEndpoint(false);
                    }}
                    className="rounded-xl border border-white/10 bg-white/[0.04] px-3 py-2 text-xs text-[#9AA4B8] hover:text-white"
                  >
                    Cancel
                  </button>
                )}
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2.5 pt-1">
            <button
              type="button"
              disabled={pairing || (!hasConfiguredEndpoint && !relayUrlInput.trim())}
              onClick={() => void handleCreatePairing()}
              className="inline-flex items-center gap-2 rounded-xl border border-sky-400/45 bg-sky-500/20 px-4 py-2 text-xs font-semibold text-sky-100 hover:bg-sky-500/30 disabled:opacity-45"
            >
              <QrCode className="h-4 w-4" />
              {pairing ? "Generating..." : "Pair Phone (QR Code)"}
            </button>
            <button
              type="button"
              onClick={() => void handleRotateKeys()}
              className="inline-flex items-center gap-1.5 rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-xs font-medium text-rose-200 hover:bg-rose-500/20"
            >
              <KeyRound className="h-3.5 w-3.5" />
              Rotate Keys &amp; Unpair All
            </button>
          </div>

          {ticket && (
            <div className="space-y-3 rounded-xl border border-sky-500/30 bg-[#0F1219] p-4">
              <div className="flex items-center justify-between text-xs">
                <span className="font-semibold text-sky-200">Scan with your phone camera</span>
                <div className="flex items-center gap-2">
                  <span className="text-[#9AA4B8]">
                    Rotates in {secondsLeft}s
                  </span>
                  <button
                    type="button"
                    onClick={() => setTicket(null)}
                    className="rounded-md border border-white/10 bg-white/[0.05] px-2 py-0.5 text-[11px] text-[#9AA4B8] hover:text-white"
                  >
                    Hide
                  </button>
                </div>
              </div>
              {qrDataUrl && (
                <div className="flex justify-center rounded-xl bg-white p-3">
                  <img
                    src={qrDataUrl}
                    alt="DarkHorse Mobile Pairing QR Code"
                    className="h-52 w-52"
                  />
                </div>
              )}
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => void handleCopyLink()}
                  className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.06] px-3 py-2 text-xs font-medium text-white hover:bg-white/[0.12]"
                >
                  {copied ? <Check className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
                  {copied ? "Copied Pairing URL" : "Copy Web Pairing URL"}
                </button>
              </div>
              <p className="text-[11px] leading-relaxed text-[#8C96AA]">
                Single-use QR code that automatically rotates every 60 seconds (previous codes are
                invalidated immediately). Encryption keys stay inside the URL fragment (#) and are
                never sent to the relay server. Tap <b>Share → Add to Home Screen</b> on your phone
                to install it as an app.
              </p>
            </div>
          )}
        </div>

        <div className="space-y-4 rounded-2xl border border-white/[0.08] bg-[#161922] p-5">
          <div className="flex items-center justify-between">
            <div className="text-sm font-semibold text-white">
              Paired Devices ({status.paired_devices.length})
            </div>
            <button
              type="button"
              onClick={() => void refresh()}
              className="inline-flex items-center gap-1 rounded-lg border border-white/10 bg-white/[0.04] px-2.5 py-1 text-[11px] text-[#A8B2C5] hover:bg-white/[0.08]"
            >
              <RefreshCw className="h-3 w-3" />
              Refresh
            </button>
          </div>

          {status.paired_devices.length === 0 ? (
            <div className="rounded-xl border border-dashed border-white/10 bg-[#0F1219]/60 p-6 text-center text-xs text-[#8C96AA]">
              No phones paired yet. Click <b>Pair Phone (QR Code)</b> to connect your device.
            </div>
          ) : (
            <div className="space-y-2.5">
              {status.paired_devices.map((dev) => (
                <div
                  key={dev.id}
                  className="flex items-center justify-between gap-3 rounded-xl border border-white/[0.07] bg-[#0F1219] px-3.5 py-3"
                >
                  <div className="min-w-0">
                    <div className="truncate text-xs font-semibold text-white">{dev.name}</div>
                    <div className="text-[11px] text-[#8C96AA]">
                      Last active: {new Date(dev.last_seen_at).toLocaleString()}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => void handleRevoke(dev.id, dev.name)}
                    className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-rose-500/35 bg-rose-500/15 px-2.5 py-1.5 text-[11px] font-medium text-rose-200 hover:bg-rose-500/25"
                  >
                    <Trash2 className="h-3 w-3" />
                    Revoke
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
