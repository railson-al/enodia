import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { vi } from "vitest";
import { DEFAULTS } from "@/stores/preferences";
import type { EnodiaError, VaultStatus } from "@/types";

export const UNLOCKED: VaultStatus = {
  state: "unlocked", keychain_available: false, has_password: true, has_keychain: false,
};

/** Answers IPC with fixed replies; functions receive the arguments. */
export function mockBackend(replies: Record<string, unknown> = {}) {
  const calls = vi.fn<(command: string, args: unknown) => void>();
  const defaults: Record<string, unknown> = {
    vault_status: UNLOCKED, preferences_get: DEFAULTS, layout_load: null,
    host_last_connected: {}, host_list: [], group_list: [], identity_list: [], known_host_list: [], snippet_list: [], workspace_list: [], transfer_list: [], session_list: [],
    sync_overview: { enabled: false, revoked: false, devices: [], server: null, peers: null, conflicts: 0 },
    window_chrome: { platform: "linux", left: [], right: ["minimize", "maximize", "close"], rounded: false },
    pairing_state: { step: "idle" }, conflict_list: [], managed_list: [],
  };
  mockWindows("main");
  mockIPC(
    (command, args) => {
      calls(command, args);
      const reply = command in replies ? replies[command] : defaults[command];
      const value: unknown = typeof reply === "function" ? (reply as (args: unknown) => unknown)(args) : reply;
      return value ?? null;
    },
    { shouldMockEvents: true },
  );
  return calls;
}

export const fail = (error: Partial<EnodiaError>) => () => {
  // Tauri rejects with the serialized error, not an Error instance.
  throw { code: "internal", message: "Failed.", retryable: false, ...error };
};
