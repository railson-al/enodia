import { useSyncExternalStore, type ReactNode } from "react";
import { useUi } from "@/stores/ui";
import { useWindow } from "@/stores/window";
import { Sidebar } from "./Sidebar";
import { WindowControls } from "./WindowControls";

/** Below this the names would take the room of the content. */
const NARROW = "(max-width: 1000px)";

function useNarrow(): boolean {
  return useSyncExternalStore(
    (notify) => {
      const media = window.matchMedia(NARROW);
      media.addEventListener("change", notify);
      return () => media.removeEventListener("change", notify);
    },
    () => window.matchMedia(NARROW).matches,
  );
}

interface Props {
  locked: boolean;
  /** Shares the top strip with the window controls. */
  header?: ReactNode;
  children: ReactNode;
}

/** The navigation on the window itself, and one raised pane with the screen. */
export function AppShell({ locked, header, children }: Props) {
  const open = useUi((s) => s.navOpen);
  const compact = useNarrow() || !open;
  return (
    <div className="flex h-full">
      <Sidebar compact={compact} locked={locked} />
      <main className="my-2 mr-2 flex min-w-0 flex-1 flex-col overflow-hidden rounded-pane border border-line bg-pane">
        <TopStrip>{header}</TopStrip>
        {children}
      </main>
    </div>
  );
}

function TopStrip({ children }: { children?: ReactNode }) {
  return (
    <header data-tauri-drag-region className="flex min-h-10 shrink-0 items-center gap-2 px-2 pt-2">
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center self-stretch">
        {children}
      </div>
      <WindowControls side="right" />
    </header>
  );
}

/** Screens before the library opens still need a way to move and close the window. */
export function BareShell({ children }: { children: ReactNode }) {
  const mac = useWindow((s) => s.chrome?.platform === "macos" && !s.fullscreen);
  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-3 px-4">
        {mac && <div data-tauri-drag-region className="w-16" />}
        <WindowControls side="left" />
        <span data-tauri-drag-region className="flex-1 pl-2 text-[17px] font-semibold tracking-[-0.01em]">Enodia</span>
        <WindowControls side="right" />
      </header>
      <main className="flex min-h-0 flex-1 flex-col overflow-y-auto">{children}</main>
    </div>
  );
}
