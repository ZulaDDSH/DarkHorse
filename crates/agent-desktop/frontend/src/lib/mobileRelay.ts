import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauriRuntime } from "./tauri";

export interface PairedDeviceView {
  id: string;
  name: string;
  paired_at: string;
  last_seen_at: string;
}

export interface MobileRelayStatus {
  enabled: boolean;
  connected: boolean;
  relay_url: string;
  connected_clients: number;
  last_error: string | null;
  paired_devices: PairedDeviceView[];
}

export interface PairingTicket {
  pairing_url: string;
  relay_url: string;
  expires_at: string;
  expires_in_seconds: number;
}

export const EMPTY_MOBILE_RELAY_STATUS: MobileRelayStatus = {
  enabled: false,
  connected: false,
  relay_url: "",
  connected_clients: 0,
  last_error: null,
  paired_devices: [],
};

export async function mobileRelayStatus(): Promise<MobileRelayStatus> {
  if (!isTauriRuntime()) return EMPTY_MOBILE_RELAY_STATUS;
  return invoke<MobileRelayStatus>("mobile_relay_status");
}

export async function mobileRelayConfigure(
  relayUrl: string,
  enabled: boolean,
): Promise<MobileRelayStatus> {
  if (!isTauriRuntime()) return EMPTY_MOBILE_RELAY_STATUS;
  return invoke<MobileRelayStatus>("mobile_relay_configure", {
    relay_url: relayUrl,
    enabled,
  });
}

export async function mobileRelayCreatePairing(autoRenew = false): Promise<PairingTicket> {
  return invoke<PairingTicket>("mobile_relay_create_pairing", {
    auto_renew: autoRenew,
  });
}

export async function mobileRelayRevokeDevice(deviceId: string): Promise<MobileRelayStatus> {
  return invoke<MobileRelayStatus>("mobile_relay_revoke_device", {
    device_id: deviceId,
  });
}

export async function mobileRelayRotateKeys(): Promise<MobileRelayStatus> {
  return invoke<MobileRelayStatus>("mobile_relay_rotate_keys");
}

export async function mobileRelaySendSparkyReply(text: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("mobile_relay_send_sparky_reply", { text });
}

export async function listenMobileSparkyAsk(
  handler: (prompt: string) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<{ prompt?: string }>("mobile-sparky-ask", (ev) => {
    const prompt = ev.payload?.prompt?.trim();
    if (prompt) handler(prompt);
  });
}
