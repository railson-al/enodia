import { create } from "zustand";

export type View = "hosts" | "terminal" | "files" | "monitor" | "keys" | "snippets" | "sync" | "settings";

export type PanelTab = "monitor" | "transfers" | "logs";

interface UiState {
  view: View;
  /** Whether the navigation shows names, or only icons. */
  navOpen: boolean;
  /** The list of hosts next to the terminals. */
  treeOpen: boolean;
  treeWidth: number;
  paletteOpen: boolean;
  panelOpen: boolean;
  panelTab: PanelTab;
  panelHeight: number;
  /** Host whose files are shown. */
  filesHost: string | null;
  filesPath: Record<string, string>;
  /** Host chosen in the monitor; none follows the focused terminal. */
  monitorHost: string | null;
  setView: (view: View) => void;
  toggleNav: () => void;
  toggleTree: () => void;
  setTreeWidth: (width: number) => void;
  togglePanel: () => void;
  setPanelHeight: (height: number) => void;
}

export const TREE = { min: 180, max: 380, initial: 240 };
export const PANEL = { min: 120, max: 480, initial: 272 };

/** Presentation state only: Rust owns sessions, data and credentials. */
export const useUi = create<UiState>((set) => ({
  view: "hosts",
  navOpen: true,
  treeOpen: true,
  treeWidth: TREE.initial,
  paletteOpen: false,
  panelOpen: false,
  panelTab: "monitor",
  panelHeight: PANEL.initial,
  filesHost: null,
  filesPath: {},
  monitorHost: null,
  setView: (view) => set({ view }),
  toggleNav: () => set((s) => ({ navOpen: !s.navOpen })),
  toggleTree: () => set((s) => ({ treeOpen: !s.treeOpen })),
  togglePanel: () => set((s) => ({ panelOpen: !s.panelOpen })),
  setPanelHeight: (height) =>
    set({ panelHeight: Math.round(Math.min(PANEL.max, Math.max(PANEL.min, height))) }),
  setTreeWidth: (width) =>
    set({ treeWidth: Math.round(Math.min(TREE.max, Math.max(TREE.min, width))) }),
}));
