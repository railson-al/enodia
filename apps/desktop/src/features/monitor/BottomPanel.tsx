import { IconAlertCircle, IconInfoCircle, IconX } from "@tabler/icons-react";
import { useRef, type KeyboardEvent } from "react";
import { IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { TransferQueue } from "@/features/sftp/TransferQueue";
import { ResizeHandle } from "@/layouts/ResizeHandle";
import { useDialogs } from "@/stores/dialogs";
import { findHost, useLibrary } from "@/stores/library";
import { useMonitor, usePolling } from "@/stores/monitor";
import { usePreferences } from "@/stores/preferences";
import { PANEL, useUi, type PanelTab } from "@/stores/ui";
import { activeLeaf, useWorkspace } from "@/stores/workspace";
import { MonitorView, percentText } from "./MonitorView";

const TABS: { id: PanelTab; label: string }[] = [
  { id: "monitor", label: "Monitor" },
  { id: "transfers", label: "Transfers" },
  { id: "logs", label: "Logs" },
];

/** The host of the focused terminal, if this computer is connected to it. */
function useMonitoredHost() {
  const pane = useWorkspace(activeLeaf);
  const state = useWorkspace((s) => s.states[s.sessions[pane?.id ?? ""] ?? ""]);
  const host = useLibrary((s) => findHost(s, pane?.source.type === "host" ? pane.source.host_id : null));
  if (pane?.source.type !== "host") return { host: null, reason: "Select a terminal of a host to see its metrics." };
  if (pane.source.managed || host?.session_mode === "managed") {
    return { host: null, reason: "Your server holds this connection, so this computer cannot read its metrics." };
  }
  if (state?.status !== "connected") return { host: null, reason: "Metrics appear once the session is connected." };
  return { host: host ?? null, reason: host ? "" : "This host is not in your library." };
}

export function BottomPanel() {
  const tab = useUi((s) => s.panelTab);
  const height = useUi((s) => s.panelHeight);
  const setHeight = useUi((s) => s.setPanelHeight);
  const interval = usePreferences((s) => s.value.monitor_interval_seconds);
  const { host, reason } = useMonitoredHost();
  const reading = useMonitor((s) => (host ? s.byHost[host.id] : undefined));
  const panel = useRef<HTMLElement>(null);
  usePolling(host?.id ?? null, interval);

  const onKeyDown = (event: KeyboardEvent) => {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    const next = TABS[(TABS.findIndex((t) => t.id === tab) + step + TABS.length) % TABS.length];
    if (!next) return;
    useUi.setState({ panelTab: next.id });
    document.getElementById(`bottom-${next.id}`)?.focus();
    event.preventDefault();
  };
  const current = reading && !reading.error ? reading.metrics : null;
  return (
    <>
      <ResizeHandle
        orientation="horizontal"
        label="Resize panel"
        value={height}
        min={PANEL.min}
        max={PANEL.max}
        step={16}
        onChange={setHeight}
        invertKeys
        fromPointer={(event) => (panel.current?.getBoundingClientRect().bottom ?? 0) - event.clientY}
      />
      <section ref={panel} aria-label="Panel" style={{ height }} className="flex max-h-[60%] shrink-0 flex-col">
        <div className="flex h-10 shrink-0 items-center border-b border-line px-2">
          <div role="tablist" aria-label="Panel views" className="flex gap-1">
            {TABS.map(({ id, label }) => (
              <button
                key={id}
                type="button"
                role="tab"
                id={`bottom-${id}`}
                aria-selected={tab === id}
                aria-controls="bottom-content"
                tabIndex={tab === id ? 0 : -1}
                onClick={() => useUi.setState({ panelTab: id })}
                onKeyDown={onKeyDown}
                className={cn("h-7 rounded-row px-3 text-label transition-colors duration-150", tab === id ? "bg-selected font-medium" : "text-muted hover:bg-hover hover:text-text")}
              >
                {label}
              </button>
            ))}
          </div>
          <dl className="flex min-w-0 flex-1 justify-end gap-4 overflow-hidden px-3 text-label whitespace-nowrap tabular-nums">
            <Short label="CPU" value={percentText(current?.cpu_percent)} />
            <Short label="RAM" value={percentText(current?.memory?.percent)} />
            <Short label="DISK" value={percentText(current?.disks[0]?.percent)} />
          </dl>
          <IconButton label="Close panel" side="top" onClick={() => useUi.setState({ panelOpen: false })}>
            <IconX size={16} aria-hidden />
          </IconButton>
        </div>
        <div id="bottom-content" role="tabpanel" aria-labelledby={`bottom-${tab}`} className="min-h-0 flex-1 overflow-y-auto">
          {tab === "monitor" &&
            (host ? <div className="p-4"><MonitorView name={host.name} reading={reading} /></div> : <p className="p-4 text-body text-muted">{reason}</p>)}
          {tab === "transfers" && <TransferQueue embedded />}
          {tab === "logs" && <Logs />}
        </div>
      </section>
    </>
  );
}

function Short({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex gap-1.5">
      <dt className="text-muted">{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}

function Logs() {
  const log = useDialogs((s) => s.log);
  if (log.length === 0) return <p className="p-4 text-body text-muted">Messages from Enodia stay here until you close it.</p>;
  return (
    <ul aria-label="Messages" className="py-2" data-selectable>
      {log.toReversed().map(({ id, at, message, tone }) => {
        const Icon = tone === "error" ? IconAlertCircle : IconInfoCircle;
        return (
          <li key={id} className="flex items-start gap-2.5 px-4 py-1 text-body">
            <Icon size={14} role="img" aria-label={tone === "error" ? "Error" : "Information"} className={cn("mt-0.5 shrink-0", tone === "error" ? "text-danger" : "text-muted")} />
            <time className="shrink-0 text-label leading-5 text-muted tabular-nums">{new Date(at).toLocaleTimeString()}</time>
            <span className="min-w-0 break-words">{message}</span>
          </li>
        );
      })}
    </ul>
  );
}
