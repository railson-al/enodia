import { IconCopy, IconMinus, IconSquare, IconX, type TablerIcon } from "@tabler/icons-react";
import { cn } from "@/components/ui/cn";
import { ipc } from "@/services/ipc";
import { useWindow } from "@/stores/window";
import type { WindowControl } from "@/types";

const LABELS: Record<WindowControl, string> = { minimize: "Minimize", maximize: "Maximize", close: "Close window" };

/** The page draws them on the side the system puts them. macOS draws its own. */
export function WindowControls({ side, className }: { side: "left" | "right"; className?: string }) {
  const { chrome, maximized } = useWindow();
  const controls = chrome?.[side] ?? [];
  if (controls.length === 0) return null;
  return (
    // Above dialogs: the window can always be moved out of the way or closed.
    <div data-window-chrome className={cn("pointer-events-auto relative z-50 flex shrink-0 gap-1", className)}>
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
            className="flex size-8 items-center justify-center rounded-full transition-colors duration-150 hover:bg-hover"
          >
            <Icon size={control === "maximize" ? 12 : 16} className={restore ? "-scale-x-100" : undefined} aria-hidden />
          </button>
        );
      })}
    </div>
  );
}
