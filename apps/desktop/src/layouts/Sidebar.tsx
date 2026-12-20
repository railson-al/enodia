import {
  IconActivity, IconAdjustmentsHorizontal, IconAlertCircle, IconCloudOff, IconCode, IconFolder, IconKey,
  IconLock, IconRefresh, IconServer, IconTerminal2, type TablerIcon,
} from "@tabler/icons-react";
import { useId, type ReactNode } from "react";
import { Hint } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ipc } from "@/services/ipc";
import { syncIsOffline, syncLabel, useSync } from "@/stores/sync";
import { useUi, type View } from "@/stores/ui";
import { useWindow } from "@/stores/window";
import { useWorkspace } from "@/stores/workspace";
import { WindowControls } from "./WindowControls";

interface ItemProps {
  label: string;
  icon: TablerIcon;
  /** Shows only the icon; the name moves to a tooltip. */
  compact: boolean;
  active?: boolean;
  disabled?: boolean;
  /** Said by screen readers after the name; `badge` shows it. */
  status?: string;
  badge?: ReactNode;
  onClick: () => void;
}

function Item({ label, icon: Icon, compact, active, disabled, status, badge, onClick }: ItemProps) {
  const id = useId();
  const button = (
    <button
      type="button"
      aria-label={label}
      aria-describedby={status ? id : undefined}
      aria-current={active ? "page" : undefined}
      title={compact ? undefined : status}
      disabled={disabled}
      onClick={onClick}
      className={cn(
        "relative flex h-9 shrink-0 items-center gap-3 rounded-control text-left transition-colors duration-150 enabled:hover:bg-hover disabled:opacity-55",
        compact ? "w-10 justify-center self-center" : "px-3",
        active && "bg-selected font-medium",
      )}
    >
      <Icon size={18} className="shrink-0" aria-hidden />
      {!compact && <span className="min-w-0 flex-1 truncate">{label}</span>}
      {status && <span id={id} hidden>{status}</span>}
      {badge && <span className={cn("shrink-0 text-meta text-muted tabular-nums", compact && "absolute top-0.5 right-0.5")}>{badge}</span>}
    </button>
  );
  return compact ? <Hint label={status ? `${label}, ${status}` : label} side="right">{button}</Hint> : button;
}

export function Sidebar({ compact, locked }: { compact: boolean; locked: boolean }) {
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);
  const { chrome, fullscreen } = useWindow();
  const sessions = useWorkspace((s) => Object.values(s.states).filter((state) => state.status === "connected").length);
  const overview = useSync((s) => s.overview);
  const mac = chrome?.platform === "macos" && !fullscreen;

  const problem = overview?.revoked === true || (overview?.conflicts ?? 0) > 0;
  const SyncBadge = problem ? IconAlertCircle : overview?.enabled && syncIsOffline(overview) ? IconCloudOff : null;
  const item = (target: View, label: string, icon: TablerIcon, more?: Pick<ItemProps, "status" | "badge">) => (
    <Item label={label} icon={icon} compact={compact} active={view === target} onClick={() => setView(target)} {...more} />
  );

  return (
    <aside
      data-tauri-drag-region
      className={cn("flex shrink-0 flex-col gap-5 overflow-y-auto px-3 pb-3", compact ? (mac ? "w-20" : "w-16") : "w-62", !mac && "pt-5")}
    >
      {/* Room for the traffic lights, which macOS draws. */}
      {mac && <div data-tauri-drag-region className="-mb-5 h-10 shrink-0" />}
      <WindowControls side="left" className={compact ? "flex-col items-center" : "-mt-3 -mb-2"} />
      {!compact && (
        <div data-tauri-drag-region className="px-3 text-[17px] leading-6 font-semibold tracking-[-0.01em]">
          Enodia
        </div>
      )}
      <nav aria-label="Main" className="flex flex-col gap-0.5">
        {item("hosts", "Hosts", IconServer)}
        {item("terminal", "Terminal", IconTerminal2, {
          status: sessions > 0 ? `${sessions} connected` : undefined,
          badge: sessions > 0 && sessions,
        })}
        {item("files", "Files", IconFolder)}
        {item("monitor", "Monitor", IconActivity)}
        {item("keys", "Keys", IconKey)}
        {item("snippets", "Snippets", IconCode)}
        {item("sync", "Sync", IconRefresh, {
          status: locked ? undefined : syncLabel(overview),
          badge: SyncBadge && <SyncBadge size={14} className={problem ? "text-warning" : undefined} aria-hidden />,
        })}
      </nav>
      <div data-tauri-drag-region className="mt-auto flex flex-col gap-0.5">
        {item("settings", "Settings", IconAdjustmentsHorizontal)}
        <Item
          label={locked ? "Vault locked" : "Lock vault"}
          icon={IconLock}
          compact={compact}
          disabled={locked}
          onClick={() => void ipc.vault.lock()}
        />
      </div>
    </aside>
  );
}
