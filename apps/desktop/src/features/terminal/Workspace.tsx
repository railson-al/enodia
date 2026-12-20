import {
  IconLayoutBottombar, IconLayoutSidebar, IconPlus, IconTerminal2, IconX,
} from "@tabler/icons-react";
import { useRef, useState, type KeyboardEvent } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { StatusDot } from "@/components/shared/StatusDot";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ContextActions, type MenuItem } from "@/components/ui/Menu";
import { openLocal } from "@/features/hosts/actions";
import { WorkspaceMenu } from "@/features/workspaces/WorkspaceMenu";
import { ResizeHandle } from "@/layouts/ResizeHandle";
import { useUi } from "@/stores/ui";
import { leaves, useWorkspace, type Pane, type Tab } from "@/stores/workspace";
import { closeTab, closeTabs } from "./actions";
import { TerminalPane } from "./TerminalPane";

/** `onScreen` is false while another screen covers the terminals. */
export function Workspace({ onScreen }: { onScreen: boolean }) {
  const tabs = useWorkspace((s) => s.tabs);
  const activeTab = useWorkspace((s) => s.activeTab);
  return (
    <div className="relative min-h-0 flex-1">
      {tabs.length === 0 && (
        <EmptyState icon={IconTerminal2} title="No open sessions" description="Choose a host, or start a local terminal.">
          <Button onClick={openLocal}>New local terminal</Button>
        </EmptyState>
      )}
      {tabs.map((tab) => (
        // Hidden tabs stay mounted so their sessions and scrollback live on.
        <div
          key={tab.id}
          role="tabpanel"
          id={`panel-${tab.id}`}
          aria-labelledby={`tab-${tab.id}`}
          hidden={tab.id !== activeTab}
          className="absolute inset-0"
        >
          <PaneTree pane={tab.root} tab={tab} visible={onScreen && tab.id === activeTab} />
        </div>
      ))}
    </div>
  );
}

/** Module level, so it runs once per field and not on every render. */
const selectAll = (input: HTMLInputElement | null) => {
  input?.focus();
  input?.select();
};

/** Lives next to the window controls; the space after the tabs moves the window. */
export function TabBar() {
  const { tabs, activeTab, sessions, states, activateTab, moveTab, renameTab } = useWorkspace();
  const { treeOpen, toggleTree, panelOpen, togglePanel } = useUi();
  const [renaming, setRenaming] = useState<string | null>(null);
  const dragged = useRef<string | null>(null);

  // Renaming starts once the menu is gone; while open it would take the focus back.
  const renameNext = useRef<string | null>(null);

  const menuFor = (tab: Tab, index: number): MenuItem[] => [
    { label: "Rename", onSelect: () => (renameNext.current = tab.id) },
    { label: "Move left", disabled: index === 0, onSelect: () => moveTab(tab.id, index - 1) },
    { label: "Move right", disabled: index === tabs.length - 1, onSelect: () => moveTab(tab.id, index + 1) },
    { label: "Close", separated: true, destructive: true, onSelect: () => void closeTab(tab.id) },
    {
      label: "Close others",
      destructive: true,
      disabled: tabs.length === 1,
      onSelect: () => void closeTabs(tabs.filter((t) => t.id !== tab.id).map((t) => t.id)),
    },
  ];
  const onMenuClosed = (event: Event) => {
    if (!renameNext.current) return;
    event.preventDefault();
    setRenaming(renameNext.current);
    renameNext.current = null;
  };

  const onKeyDown = (event: KeyboardEvent, tab: Tab, index: number) => {
    if (renaming) return;
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (step && event.altKey) moveTab(tab.id, index + step);
    else if (step) {
      const next = tabs[(index + step + tabs.length) % tabs.length];
      if (next) {
        activateTab(next.id);
        document.getElementById(`tab-${next.id}`)?.focus();
      }
    } else if (event.key === "F2") setRenaming(tab.id);
    else if (event.key === "Delete") void closeTab(tab.id);
    else if (event.key === "Enter" || event.key === " ") activateTab(tab.id);
    else return;
    event.preventDefault();
  };

  return (
    <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-1">
      <IconButton label={treeOpen ? "Hide host list" : "Show host list"} onClick={toggleTree}>
        <IconLayoutSidebar size={18} aria-hidden />
      </IconButton>
      <div role="tablist" aria-label="Sessions" className="flex min-w-0 gap-1 overflow-x-auto [scrollbar-width:none]">
        {tabs.map((tab, index) => {
          const selected = tab.id === activeTab;
          const paneStates = leaves(tab.root).map((pane) => states[sessions[pane.id] ?? ""]);
          const worst = paneStates.find((state) => state?.status !== "connected") ?? paneStates[0];
          return (
            <ContextActions key={tab.id} items={menuFor(tab, index)} onCloseAutoFocus={onMenuClosed}>
              <div
                id={`tab-${tab.id}`}
                role="tab"
                aria-selected={selected}
                aria-controls={`panel-${tab.id}`}
                tabIndex={selected ? 0 : -1}
                draggable={renaming !== tab.id}
                onDragStart={() => (dragged.current = tab.id)}
                onDragEnd={() => (dragged.current = null)}
                onDragEnter={(event) => event.preventDefault()}
                onDragOver={(event) => event.preventDefault()}
                onDrop={() => dragged.current && moveTab(dragged.current, index)}
                onClick={() => activateTab(tab.id)}
                onDoubleClick={() => setRenaming(tab.id)}
                onKeyDown={(event) => onKeyDown(event, tab, index)}
                title="Double-click or press F2 to rename"
                className={cn(
                  "flex h-8 max-w-52 shrink-0 cursor-pointer items-center gap-2 rounded-control pr-1.5 pl-3 text-label transition-colors duration-150",
                  selected ? "bg-selected font-medium" : "text-muted hover:bg-hover hover:text-text",
                )}
              >
                <StatusDot state={worst} />
                {renaming === tab.id ? (
                  <input
                    aria-label="Tab name"
                    defaultValue={tab.title}
                    ref={selectAll}
                    onContextMenu={(event) => event.stopPropagation()}
                    onBlur={(event) => {
                      renameTab(tab.id, event.target.value);
                      setRenaming(null);
                    }}
                    onKeyDown={(event) => {
                      event.stopPropagation();
                      if (event.key === "Enter") event.currentTarget.blur();
                      if (event.key === "Escape") setRenaming(null);
                    }}
                    className="h-6 w-28 rounded-md border border-control bg-pane px-1.5"
                  />
                ) : (
                  <span className="truncate">{tab.title}</span>
                )}
                <IconButton
                  label={`Close ${tab.title}`}
                  tabIndex={-1}
                  size="xs"
                  onClick={(event) => {
                    event.stopPropagation();
                    void closeTab(tab.id);
                  }}
                >
                  <IconX size={14} aria-hidden />
                </IconButton>
              </div>
            </ContextActions>
          );
        })}
      </div>
      <IconButton label="New local terminal" onClick={openLocal}>
        <IconPlus size={18} aria-hidden />
      </IconButton>
      <div data-tauri-drag-region className="min-w-8 flex-1 self-stretch" />
      <IconButton label="Toggle panel" aria-pressed={panelOpen} onClick={togglePanel}>
        <IconLayoutBottombar size={18} aria-hidden />
      </IconButton>
      <WorkspaceMenu />
    </div>
  );
}

function PaneTree({ pane, tab, visible }: { pane: Pane; tab: Tab; visible: boolean }) {
  const setRatio = useWorkspace((s) => s.setRatio);
  const box = useRef<HTMLDivElement>(null);
  if (pane.type === "leaf") {
    return <TerminalPane key={pane.id} pane={pane} active={tab.activePane === pane.id} visible={visible} />;
  }
  const vertical = pane.direction === "vertical";
  return (
    <div ref={box} className={cn("flex h-full w-full", vertical ? "flex-row" : "flex-col")}>
      <div style={{ flexBasis: 0, flexGrow: pane.ratio }} className="min-h-25 min-w-45 overflow-hidden">
        <PaneTree pane={pane.first} tab={tab} visible={visible} />
      </div>
      <ResizeHandle
        orientation={vertical ? "vertical" : "horizontal"}
        label="Resize panes"
        value={pane.ratio * 100}
        min={10}
        max={90}
        step={5}
        onChange={(value) => setRatio(pane.id, value / 100)}
        fromPointer={(event) => {
          const rect = box.current?.getBoundingClientRect();
          if (!rect) return pane.ratio * 100;
          return vertical
            ? ((event.clientX - rect.left) / rect.width) * 100
            : ((event.clientY - rect.top) / rect.height) * 100;
        }}
      />
      <div style={{ flexBasis: 0, flexGrow: 1 - pane.ratio }} className="min-h-25 min-w-45 overflow-hidden">
        <PaneTree pane={pane.second} tab={tab} visible={visible} />
      </div>
    </div>
  );
}
