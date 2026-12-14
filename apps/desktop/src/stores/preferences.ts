import { create } from "zustand";
import { ipc } from "@/services/ipc";
import type { Preferences } from "@/types";

export const DEFAULTS: Preferences = {
  theme: "system",
  terminal_theme: "auto",
  terminal_font: "JetBrains Mono",
  terminal_font_size: 13,
  terminal_scrollback: 5000,
  shell: "",
  confirm_multiline_paste: true,
  reconnect_attempts: 5,
  vault_timeout_minutes: 15,
  close_sessions_on_lock: false,
  monitor_interval_seconds: 5,
  keybindings: {},
};

interface PreferencesState {
  value: Preferences;
  load: () => Promise<void>;
  update: (patch: Partial<Preferences>) => Promise<void>;
}

export const usePreferences = create<PreferencesState>((set, get) => ({
  value: DEFAULTS,
  load: async () => set({ value: await ipc.preferences.get() }),
  update: async (patch) => {
    const next = { ...get().value, ...patch };
    await ipc.preferences.set(next);
    set({ value: next });
  },
}));
