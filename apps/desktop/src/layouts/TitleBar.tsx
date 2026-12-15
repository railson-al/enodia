import { IconCopy, IconLayoutSidebar, IconMinus, IconSquare, IconX, type TablerIcon } from "@tabler/icons-react";
import type { ReactNode } from "react";
import { IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ipc } from "@/services/ipc";
import { useUi } from "@/stores/ui";
import { useWindow } from "@/stores/window";
import type { WindowChrome, WindowControl } from "@/types";

interface Props {
  /** The block above the sidebar, kept as wide as it. */
  sidebar?: { open: boolean; width: number };
  children?: ReactNode;
}

/** Replaces the system title bar, so the app and its window read as one surface. */
export function TitleBar({ sidebar, children }: Props) {
  const toggleSidebar = useUi((s) => s.toggleSidebar);
  const { chrome, maximized, fullscreen } = useWindow();
  return (
    <header data-tauri-drag-region className="flex h-9.5 shrink-0 items-stretch border-b border-line bg-surface">
      <div
        data-tauri-drag-region
        style={sidebar?.open ? { width: sidebar.width + 1 } : undefined}
        className={cn("flex shrink-0 items-center gap-2 pr-3", sidebar && "-mb-px border-r border-line bg-surface")}
      >
        {chrome?.platform === "macos" && !fullscreen ? (
          // Room for the traffic lights, which macOS draws.
          <div data-tauri-drag-region className="w-18 self-stretch" />
        ) : (
          <Controls chrome={chrome} side="left" maximized={maximized} />
        )}
        {sidebar && (
          <IconButton label={sidebar.open ? "Hide sidebar" : "Show sidebar"} className="ml-1" onClick={toggleSidebar}>
            <IconLayoutSidebar size={16} aria-hidden />
          </IconButton>
        )}
        <span data-tauri-drag-region className={cn("truncate text-body font-semibold", !sidebar && "pl-2")}>
          Enodia
        </span>
      </div>
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-stretch">
        {children}
      </div>
      <Controls chrome={chrome} side="right" maximized={maximized} />
    </header>
  );
}

const LABELS: Record<WindowControl, string> = { minimize: "Minimize", maximize: "Maximize", close: "Close window" };

function Controls({ chrome, side, maximized }: { chrome: WindowChrome | null; side: "left" | "right"; maximized: boolean }) {
  const controls = chrome?.[side] ?? [];
  if (controls.length === 0) return null;
  const windows = chrome?.platform === "windows";
  return (
    // Above dialogs: the window can always be moved out of the way or closed.
    <div
      data-window-chrome
      data-tauri-drag-region
      className={cn("pointer-events-auto relative z-50 flex shrink-0", windows ? "items-stretch" : "items-center gap-2 px-2.5")}
    >
      {controls.map((control) => {
        const restore = control === "maximize" && maximized;
        const Icon: TablerIcon = control === "minimize" ? IconMinus : control === "close" ? IconX : restore ? IconCopy : IconSquare;
        return (
          <button
            key={control}
            type="button"
            // Like the system's own buttons, outside the Tab order.
            tabIndex={-1}
            aria-label={restore ? "Restore" : LABELS[control]}
            onClick={() => void ipc.window.control(control)}
            className={cn(
              "flex items-center justify-center transition-colors duration-100",
              windows ? "w-11.5 text-muted hover:text-text" : "size-6 rounded-full bg-raised text-text hover:bg-selected",
              windows && (control === "close" ? "hover:bg-danger-solid hover:text-on-accent" : "hover:bg-raised"),
            )}
          >
            <Icon size={control === "maximize" ? 11 : 14} className={restore ? "-scale-x-100" : undefined} aria-hidden />
          </button>
        );
      })}
    </div>
  );
}
