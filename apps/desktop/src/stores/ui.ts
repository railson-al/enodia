import { create } from "zustand";

export type View = "hosts" | "sftp" | "identities" | "snippets" | "sync" | "settings";

export type PanelTab = "monitor" | "transfers" | "logs";

interface UiState {
  view: View;
  sidebarOpen: boolean;
  sidebarWidth: number;
  paletteOpen: boolean;
  panelOpen: boolean;
  panelTab: PanelTab;
  panelHeight: number;
  /** Host whose files are shown. */
  filesHost: string | null;
  filesPath: Record<string, string>;
  setView: (view: View) => void;
  toggleSidebar: () => void;
  setSidebarWidth: (width: number) => void;
  togglePanel: () => void;
  setPanelHeight: (height: number) => void;
}

export const SIDEBAR = { min: 180, max: 380, initial: 240 };
export const PANEL = { min: 120, max: 480, initial: 200 };

/** Presentation state only: Rust owns sessions, data and credentials. */
export const useUi = create<UiState>((set) => ({
  view: "hosts",
  sidebarOpen: true,
  sidebarWidth: SIDEBAR.initial,
  paletteOpen: false,
  panelOpen: false,
  panelTab: "monitor",
  panelHeight: PANEL.initial,
  filesHost: null,
  filesPath: {},
  setView: (view) => set((s) => ({ view, sidebarOpen: view === s.view ? !s.sidebarOpen : true })),
  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  togglePanel: () => set((s) => ({ panelOpen: !s.panelOpen })),
  setPanelHeight: (height) =>
    set({ panelHeight: Math.round(Math.min(PANEL.max, Math.max(PANEL.min, height))) }),
  setSidebarWidth: (width) =>
    set({ sidebarWidth: Math.round(Math.min(SIDEBAR.max, Math.max(SIDEBAR.min, width))) }),
}));
