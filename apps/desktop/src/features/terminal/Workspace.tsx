import { IconPlus, IconTerminal2, IconX } from "@tabler/icons-react";
import { useRef, useState, type KeyboardEvent } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { StatusDot } from "@/components/shared/StatusDot";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ContextActions, type MenuItem } from "@/components/ui/Menu";
import { WorkspaceMenu } from "@/features/workspaces/WorkspaceMenu";
import { ResizeHandle } from "@/layouts/ResizeHandle";
import { leaves, useWorkspace, type Pane, type Tab } from "@/stores/workspace";
import { closeTab, closeTabs } from "./actions";
import { TerminalPane } from "./TerminalPane";

export function Workspace() {
  const tabs = useWorkspace((s) => s.tabs);
  const activeTab = useWorkspace((s) => s.activeTab);
  const openTab = useWorkspace((s) => s.openTab);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="relative min-h-0 flex-1">
        {tabs.length === 0 && (
          <EmptyState icon={IconTerminal2} title="No open sessions" description="Choose a host, or start a local terminal.">
            <Button onClick={() => openTab("Local", { type: "local" })}>New local terminal</Button>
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
            <PaneTree pane={tab.root} tab={tab} visible={tab.id === activeTab} />
          </div>
        ))}
      </div>
    </div>
  );
}

/** Module level, so it runs once per field and not on every render. */
const selectAll = (input: HTMLInputElement | null) => {
  input?.focus();
  input?.select();
};

/** Lives in the title bar; the space after the tabs moves the window. */
export function TabBar() {
  const { tabs, activeTab, sessions, states, activateTab, moveTab, renameTab, openTab } = useWorkspace();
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
    <div data-tauri-drag-region className="flex min-w-0 flex-1 items-stretch">
      <div role="tablist" aria-label="Sessions" className="flex min-w-0 overflow-x-auto [scrollbar-width:none]">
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
                  "flex max-w-52 shrink-0 items-center gap-2 border-t-2 border-r border-r-line pr-1 pl-3 text-body",
                  selected ? "border-t-accent bg-bg text-text" : "border-t-transparent text-muted hover:bg-raised",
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
                    className="h-6 w-28 rounded-control border border-control bg-bg px-1"
                  />
                ) : (
                  <span className="truncate">{tab.title}</span>
                )}
                <IconButton
                  label={`Close ${tab.title}`}
                  tabIndex={-1}
                  className="size-5"
                  onClick={(event) => {
                    event.stopPropagation();
                    void closeTab(tab.id);
                  }}
                >
                  <IconX size={12} aria-hidden />
                </IconButton>
              </div>
            </ContextActions>
          );
        })}
      </div>
      <IconButton label="New local terminal" className="mx-0.5 self-center" onClick={() => openTab("Local", { type: "local" })}>
        <IconPlus size={16} aria-hidden />
      </IconButton>
      <div data-tauri-drag-region className="min-w-8 flex-1" />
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
