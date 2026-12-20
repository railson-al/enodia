import { useMemo } from "react";
import { create } from "zustand";
import type { PaneLayout, SessionSource, SessionState, SplitDirection, WorkspaceLayout } from "@/types";

export interface Leaf {
  type: "leaf";
  id: string;
  source: SessionSource;
  /** Restored panes wait for the user instead of connecting by themselves. */
  autoConnect: boolean;
}

export interface Split {
  type: "split";
  id: string;
  direction: SplitDirection;
  ratio: number;
  first: Pane;
  second: Pane;
}

export type Pane = Leaf | Split;

export interface Tab {
  id: string;
  title: string;
  root: Pane;
  activePane: string;
}

interface WorkspaceState {
  tabs: Tab[];
  activeTab: string | null;
  /** Session of each pane, once it was opened. */
  sessions: Record<string, string>;
  /** Last known state by session id. */
  states: Record<string, SessionState>;
  /** Managed sessions where another device types. */
  observing: string[];
  openTab: (title: string, source: SessionSource) => void;
  closeTab: (id: string) => void;
  activateTab: (id: string) => void;
  cycleTab: (step: 1 | -1) => void;
  renameTab: (id: string, title: string) => void;
  moveTab: (id: string, to: number) => void;
  splitPane: (direction: SplitDirection) => void;
  closePane: (paneId: string) => void;
  focusPane: (paneId: string) => void;
  cyclePane: (step: 1 | -1) => void;
  setRatio: (splitId: string, ratio: number) => void;
  bindSession: (paneId: string, sessionId: string, source?: SessionSource) => void;
  setState: (sessionId: string, state: SessionState) => void;
  restore: (layout: WorkspaceLayout, autoConnect: boolean) => void;
}

const newId = () => crypto.randomUUID();

const leaf = (source: SessionSource, autoConnect = true): Leaf => ({ type: "leaf", id: newId(), source, autoConnect });

export function leaves(pane: Pane): Leaf[] {
  return pane.type === "leaf" ? [pane] : [...leaves(pane.first), ...leaves(pane.second)];
}

function update(pane: Pane, id: string, change: (pane: Pane) => Pane): Pane {
  if (pane.id === id) return change(pane);
  if (pane.type === "leaf") return pane;
  const first = update(pane.first, id, change);
  const second = update(pane.second, id, change);
  return first === pane.first && second === pane.second ? pane : { ...pane, first, second };
}

/** The tree without one leaf; its sibling takes the free space. */
function without(pane: Pane, id: string): Pane | null {
  if (pane.type === "leaf") return pane.id === id ? null : pane;
  const first = without(pane.first, id);
  const second = without(pane.second, id);
  if (!first) return second;
  if (!second) return first;
  return first === pane.first && second === pane.second ? pane : { ...pane, first, second };
}

function fromLayout(layout: PaneLayout, autoConnect: boolean): Pane {
  if (layout.type === "leaf") return leaf(layout.source, autoConnect);
  return {
    type: "split",
    id: newId(),
    direction: layout.direction,
    ratio: clampRatio(layout.ratio),
    first: fromLayout(layout.first, autoConnect),
    second: fromLayout(layout.second, autoConnect),
  };
}

function toLayout(pane: Pane): PaneLayout {
  if (pane.type === "leaf") return { type: "leaf", source: pane.source };
  const { direction, ratio } = pane;
  return { type: "split", direction, ratio, first: toLayout(pane.first), second: toLayout(pane.second) };
}

const clampRatio = (ratio: number) => Math.min(0.9, Math.max(0.1, ratio));

export function describeLayout(tabs: Tab[], activeTab: string | null, id: string, name: string): WorkspaceLayout {
  return {
    id,
    name,
    tabs: tabs.map(({ title, root }) => ({ title, root: toLayout(root) })),
    active_tab: Math.max(0, tabs.findIndex((tab) => tab.id === activeTab)),
  };
}

export const useWorkspace = create<WorkspaceState>((set) => {
  const editActive = (change: (tab: Tab) => Tab) =>
    set((s) => ({ tabs: s.tabs.map((tab) => (tab.id === s.activeTab ? change(tab) : tab)) }));

  return {
    tabs: [],
    activeTab: null,
    sessions: {},
    states: {},
    observing: [],
    openTab: (title, source) =>
      set((s) => {
        const root = leaf(source);
        const tab: Tab = { id: newId(), title, root, activePane: root.id };
        return { tabs: [...s.tabs, tab], activeTab: tab.id };
      }),
    closeTab: (id) =>
      set((s) => {
        const index = s.tabs.findIndex((tab) => tab.id === id);
        const tabs = s.tabs.filter((tab) => tab.id !== id);
        const next = tabs[Math.min(index, tabs.length - 1)]?.id ?? null;
        return { tabs, activeTab: s.activeTab === id ? next : s.activeTab };
      }),
    activateTab: (activeTab) => set({ activeTab }),
    cycleTab: (step) =>
      set((s) => {
        const index = s.tabs.findIndex((tab) => tab.id === s.activeTab);
        return { activeTab: s.tabs[(index + step + s.tabs.length) % s.tabs.length]?.id ?? null };
      }),
    renameTab: (id, title) =>
      set((s) => ({ tabs: s.tabs.map((tab) => (tab.id === id && title.trim() ? { ...tab, title: title.trim() } : tab)) })),
    moveTab: (id, to) =>
      set((s) => {
        const tab = s.tabs.find((t) => t.id === id);
        if (!tab) return s;
        const tabs = s.tabs.filter((t) => t.id !== id);
        tabs.splice(Math.max(0, Math.min(to, tabs.length)), 0, tab);
        return { tabs };
      }),
    splitPane: (direction) =>
      editActive((tab) => {
        const source = leaves(tab.root).find((l) => l.id === tab.activePane)?.source;
        if (!source) return tab;
        // A split is a new session, not a second view of a tmux or managed one.
        const added = leaf(source.type === "host" ? { type: "host", host_id: source.host_id } : source);
        const root = update(tab.root, tab.activePane, (pane) => ({
          type: "split", id: newId(), direction, ratio: 0.5, first: pane, second: added,
        }));
        return { ...tab, root, activePane: added.id };
      }),
    closePane: (paneId) =>
      set((s) => {
        const tab = s.tabs.find((t) => leaves(t.root).some((l) => l.id === paneId));
        if (!tab) return s;
        const root = without(tab.root, paneId);
        if (!root) {
          const index = s.tabs.indexOf(tab);
          const tabs = s.tabs.filter((t) => t !== tab);
          const next = tabs[Math.min(index, tabs.length - 1)]?.id ?? null;
          return { tabs, activeTab: s.activeTab === tab.id ? next : s.activeTab };
        }
        const activePane = tab.activePane === paneId ? (leaves(root)[0]?.id ?? "") : tab.activePane;
        return { tabs: s.tabs.map((t) => (t === tab ? { ...tab, root, activePane } : t)) };
      }),
    focusPane: (paneId) => editActive((tab) => (tab.activePane === paneId ? tab : { ...tab, activePane: paneId })),
    cyclePane: (step) =>
      editActive((tab) => {
        const all = leaves(tab.root);
        const index = all.findIndex((l) => l.id === tab.activePane);
        return { ...tab, activePane: all[(index + step + all.length) % all.length]?.id ?? tab.activePane };
      }),
    setRatio: (splitId, ratio) =>
      editActive((tab) => ({
        ...tab,
        root: update(tab.root, splitId, (pane) => (pane.type === "split" ? { ...pane, ratio: clampRatio(ratio) } : pane)),
      })),
    bindSession: (paneId, sessionId, source) =>
      set((s) => ({
        sessions: { ...s.sessions, [paneId]: sessionId },
        // Keeps the tmux name or server session Rust chose, so a restored pane can attach again.
        tabs: source
          ? s.tabs.map((tab) => {
              const root = update(tab.root, paneId, (pane) => (pane.type === "leaf" ? { ...pane, source } : pane));
              return root === tab.root ? tab : { ...tab, root };
            })
          : s.tabs,
      })),
    setState: (sessionId, state) =>
      set((s) => {
        if (state.status !== "closed") return { states: { ...s.states, [sessionId]: state } };
        const states = { ...s.states };
        Reflect.deleteProperty(states, sessionId);
        return {
          states,
          sessions: Object.fromEntries(Object.entries(s.sessions).filter(([, id]) => id !== sessionId)),
        };
      }),
    restore: (layout, autoConnect) => {
      const tabs = layout.tabs.map(({ title, root }) => {
        const pane = fromLayout(root, autoConnect);
        return { id: newId(), title, root: pane, activePane: leaves(pane)[0]?.id ?? "" };
      });
      set((s) => ({
        tabs: [...s.tabs, ...tabs],
        activeTab: tabs[layout.active_tab]?.id ?? tabs[0]?.id ?? s.activeTab,
      }));
    },
  };
});

export function activeLeaf(state: Pick<WorkspaceState, "tabs" | "activeTab">): Leaf | undefined {
  const tab = state.tabs.find((t) => t.id === state.activeTab);
  return tab && leaves(tab.root).find((l) => l.id === tab.activePane);
}

type Sessions = Pick<WorkspaceState, "tabs" | "sessions" | "states">;

/** The first connected pane of each host, in tab order. */
export function connectedHosts({ tabs, sessions, states }: Sessions): Map<string, { tab: string; pane: string }> {
  const found = new Map<string, { tab: string; pane: string }>();
  for (const tab of tabs) {
    for (const { id, source } of leaves(tab.root)) {
      if (source.type !== "host" || found.has(source.host_id)) continue;
      if (states[sessions[id] ?? ""]?.status === "connected") found.set(source.host_id, { tab: tab.id, pane: id });
    }
  }
  return found;
}

export function useConnectedHosts() {
  const tabs = useWorkspace((s) => s.tabs);
  const sessions = useWorkspace((s) => s.sessions);
  const states = useWorkspace((s) => s.states);
  return useMemo(() => connectedHosts({ tabs, sessions, states }), [tabs, sessions, states]);
}
