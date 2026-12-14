import { create } from "zustand";

export type View = "hosts" | "sftp" | "identities" | "snippets" | "sync" | "settings";

interface UiState {
  view: View;
  sidebarOpen: boolean;
  sidebarWidth: number;
  setView: (view: View) => void;
  toggleSidebar: () => void;
  setSidebarWidth: (width: number) => void;
}

export const SIDEBAR = { min: 180, max: 380, initial: 240 };

/** Presentation state only: Rust owns sessions, data and credentials. */
export const useUi = create<UiState>((set) => ({
  view: "hosts",
  sidebarOpen: true,
  sidebarWidth: SIDEBAR.initial,
  setView: (view) => set((s) => ({ view, sidebarOpen: view === s.view ? !s.sidebarOpen : true })),
  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  setSidebarWidth: (width) =>
    set({ sidebarWidth: Math.round(Math.min(SIDEBAR.max, Math.max(SIDEBAR.min, width))) }),
}));
