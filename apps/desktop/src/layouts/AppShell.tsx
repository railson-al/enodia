import type { ReactNode } from "react";
import { SIDEBAR, useUi } from "@/stores/ui";
import { ActivityBar } from "./ActivityBar";
import { ResizeHandle } from "./ResizeHandle";

const ACTIVITY_BAR = 44;

interface Props {
  /** Full pages such as Settings use the sidebar's space too. */
  page?: boolean;
  sidebar: ReactNode;
  status: ReactNode;
  children: ReactNode;
}

export function AppShell({ page, sidebar, status, children }: Props) {
  const open = useUi((s) => s.sidebarOpen) && !page;
  const width = useUi((s) => s.sidebarWidth);
  const setWidth = useUi((s) => s.setSidebarWidth);
  return (
    <div className="flex h-full flex-col">
      <div className="flex min-h-0 flex-1">
        <ActivityBar />
        {open && (
          <>
            <aside aria-label="Sidebar" style={{ width }} className="flex min-w-0 shrink-0 flex-col bg-surface">
              {sidebar}
            </aside>
            <ResizeHandle
              orientation="vertical"
              label="Resize sidebar"
              value={width}
              min={SIDEBAR.min}
              max={SIDEBAR.max}
              step={16}
              onChange={setWidth}
              fromPointer={(event) => event.clientX - ACTIVITY_BAR}
            />
          </>
        )}
        <main className="flex min-w-0 flex-1 flex-col">{children}</main>
      </div>
      <footer className="flex h-6 shrink-0 items-center gap-4 border-t border-line bg-surface px-3 text-meta text-muted">
        {status}
      </footer>
    </div>
  );
}
