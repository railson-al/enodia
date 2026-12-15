import { IconColumns2, IconLayoutRows, IconX } from "@tabler/icons-react";
import { useCallback, useEffect, useRef, useState, type MouseEvent } from "react";
import { statusLabel, StatusDot } from "@/components/shared/StatusDot";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { Checkbox, SecretField } from "@/components/ui/Field";
import { FormBody } from "@/components/ui/Dialog";
import { ContextActions, type MenuItem } from "@/components/ui/Menu";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import { activeLeaf, useWorkspace, type Leaf } from "@/stores/workspace";
import type { Host, SessionSource, SessionState, SplitDirection } from "@/types";
import { closePane } from "./actions";
import { controllerFor, existingController } from "./controller";
import { HostKeyReview } from "./HostKeyReview";

interface Props {
  pane: Leaf;
  active: boolean;
  /** Whether the tab is on screen. */
  visible: boolean;
}

export function TerminalPane({ pane, active, visible }: Props) {
  const container = useRef<HTMLDivElement>(null);
  const sessionId = useWorkspace((s) => s.sessions[pane.id]);
  const state = useWorkspace((s) => (sessionId ? s.states[sessionId] : undefined));
  const observing = useWorkspace((s) => sessionId !== undefined && s.observing.includes(sessionId));
  const focusPane = useWorkspace((s) => s.focusPane);
  const splitPane = useWorkspace((s) => s.splitPane);
  const hostId = pane.source.type === "host" ? pane.source.host_id : null;
  const host = useLibrary((s) => s.hosts.find((h) => h.id === hostId));
  const { pending, error, run } = useAction();
  const controller = controllerFor(pane.id, pane.source);

  const connect = useCallback(() => run(() => controller.connect()), [controller, run]);

  useEffect(() => {
    const element = container.current;
    if (!element) return;
    controller.attach(element);
    const observer = new ResizeObserver(() => controller.fit());
    observer.observe(element);
    return () => {
      observer.disconnect();
      controller.detach();
    };
  }, [controller]);

  const started = useRef(false);
  useEffect(() => {
    if (started.current || !pane.autoConnect) return;
    started.current = true;
    void connect();
  }, [connect, pane.autoConnect]);

  const connected = state?.status === "connected";
  useEffect(() => {
    if (active && visible && connected) controller.focus();
  }, [active, visible, connected, controller]);

  const name = pane.source.type === "local" ? "Local terminal" : host ? `${host.username}@${host.address}` : "Saved host";
  const overlay = error ? { error, message: error.message } : overlayFor(state, Boolean(sessionId) || pending);

  const split = (direction: SplitDirection) => {
    focusPane(pane.id);
    splitPane(direction);
  };
  const menu = (): MenuItem[] => [
    { label: "Copy", disabled: !controller.hasSelection(), onSelect: () => void controller.copy() },
    { label: "Paste", disabled: !controller.writable, onSelect: () => void controller.pasteClipboard() },
    { label: "Select all", onSelect: () => controller.selectAll() },
    { label: "Clear", onSelect: () => controller.clear() },
    { label: "Split right", separated: true, onSelect: () => split("vertical") },
    { label: "Split down", onSelect: () => split("horizontal") },
    { label: "Close pane", separated: true, destructive: true, onSelect: () => void closePane(pane.id) },
  ];
  // Programs that use the mouse get the right click; Shift asks for the menu.
  const onContextMenu = (event: MouseEvent) => {
    if (!controller.capturesMouse || event.shiftKey) return;
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <ContextActions items={menu} onCloseAutoFocus={focusActivePane}>
      <section
        aria-label={`${name}, ${statusLabel(state)}`}
        onFocusCapture={() => focusPane(pane.id)}
        onPointerDown={() => focusPane(pane.id)}
        className="flex h-full min-h-0 min-w-0 flex-col"
      >
        <header className={cn("flex h-7 shrink-0 items-center gap-2 border-b border-line pr-1 pl-2 text-label", active ? "bg-raised" : "bg-surface")}>
          <StatusDot state={state} />
          <span className={cn("truncate", active ? "text-text" : "text-muted")}>{name}</span>
          <span className="text-meta text-subtle">{transportLabel(pane.source, host)}</span>
          <span className="flex-1" />
          <IconButton label="Split right" className="size-6" onClick={() => split("vertical")}>
            <IconColumns2 size={14} aria-hidden />
          </IconButton>
          <IconButton label="Split down" className="size-6" onClick={() => split("horizontal")}>
            <IconLayoutRows size={14} aria-hidden />
          </IconButton>
          <IconButton label="Close pane" className="size-6" onClick={() => void closePane(pane.id)}>
            <IconX size={14} aria-hidden />
          </IconButton>
        </header>
        {sessionId && observing && connected && (
          <div role="status" className="flex shrink-0 items-center gap-3 border-b border-line bg-raised px-3 py-1">
            <p className="min-w-0 flex-1 text-body text-muted">Another device is typing. You are watching.</p>
            <Button onClick={() => void run(() => ipc.sessions.takeControl(sessionId))}>Take control</Button>
          </div>
        )}
        <div className="relative min-h-0 flex-1 overflow-hidden bg-bg">
          <div ref={container} onContextMenu={onContextMenu} className="absolute inset-0 pt-1 pl-2" />
          {overlay && (
            <PaneOverlay
              overlay={overlay}
              sessionId={sessionId}
              pending={pending}
              onConnect={() => void connect()}
              reconnect={() => controller.connect()}
              onClose={() => void closePane(pane.id)}
            />
          )}
        </div>
      </section>
    </ContextActions>
  );
}

/** A split changes the active pane, so the previous focus may be the wrong one. */
function focusActivePane(event: Event): void {
  event.preventDefault();
  existingController(activeLeaf(useWorkspace.getState())?.id)?.focus();
}

/** Says who can see the session, so a managed one is never mistaken. */
function transportLabel(source: SessionSource, host: Host | undefined): string {
  if (source.type === "local") return "Local";
  if (source.managed || host?.session_mode === "managed") return "Managed by your server";
  if (source.tmux) return "tmux";
  return host?.session_mode === "relay" ? "SSH through your server" : "SSH";
}

interface Overlay {
  message: string;
  error?: NonNullable<Extract<SessionState, { status: "disconnected" }>["error"]>;
  progress?: boolean;
}

function overlayFor(state: SessionState | undefined, opened: boolean): Overlay | null {
  if (!state) return opened ? null : { message: "This pane was restored and is not connected." };
  switch (state.status) {
    case "connected":
    case "created":
      return null;
    case "reconnecting":
      return { message: `Connection lost. Reconnecting (attempt ${state.attempt})…`, progress: true };
    case "disconnected":
      if (state.error) return { message: state.error.message, error: state.error };
      return { message: state.exit_code ? `The shell ended with code ${state.exit_code}.` : "The session ended." };
    case "closed":
      return { message: "The session was closed." };
    default:
      return { message: `${statusLabel(state)}…`, progress: true };
  }
}

interface OverlayProps {
  overlay: Overlay;
  sessionId: string | undefined;
  pending: boolean;
  onConnect: () => void;
  reconnect: () => Promise<void>;
  onClose: () => void;
}

function PaneOverlay({ overlay, sessionId, pending, onConnect, reconnect, onClose }: OverlayProps) {
  const { error, message, progress } = overlay;
  const review = error?.host_key;
  const askPassword =
    sessionId && (error?.code === "credential_required" || error?.code === "authentication_failed");
  if (review || askPassword) {
    return (
      // Text fields keep the system's own menu.
      <div
        onContextMenu={(event) => event.stopPropagation()}
        className="absolute inset-0 flex items-center justify-center overflow-auto bg-bg p-4"
      >
        {review ? (
          <HostKeyReview details={review} onTrusted={reconnect} onCancel={onClose} />
        ) : (
          <PasswordPrompt
            sessionId={sessionId ?? ""}
            failed={error?.code === "authentication_failed"}
            onCancel={onClose}
          />
        )}
      </div>
    );
  }
  // A bar keeps earlier output readable.
  return (
    <div role="status" className="absolute inset-x-0 bottom-0 flex items-center gap-3 border-t border-line bg-raised px-3 py-2">
      <p className={cn("min-w-0 flex-1 text-body", error && "text-danger")}>{message}</p>
      {!progress && (
        <Button variant="primary" pending={pending} onClick={onConnect}>
          {sessionId ? "Reconnect" : "Connect"}
        </Button>
      )}
      <Button onClick={onClose}>{progress ? "Cancel" : "Close"}</Button>
    </div>
  );
}

function PasswordPrompt({ sessionId, failed, onCancel }: { sessionId: string; failed: boolean; onCancel: () => void }) {
  const [password, setPassword] = useState("");
  const [save, setSave] = useState(false);
  const { pending, error, run } = useAction();
  const submit = () =>
    run(() => ipc.sessions.authenticate(sessionId, password, save)).then((ok) => ok && setPassword(""));
  return (
    <div className="w-full max-w-sm rounded-dialog border border-line bg-surface pt-2">
      <FormBody submit="Connect" pending={pending} error={error?.message} disabled={!password} onSubmit={submit} onCancel={onCancel}>
        <p className={cn("text-body", failed ? "text-danger" : "text-muted")}>
          {failed ? "The host rejected these credentials." : "Enter the password for this host."}
        </p>
        <SecretField label="Host password" value={password} onChange={setPassword} />
        <Checkbox label="Save in the vault for this host" checked={save} onChange={setSave} />
      </FormBody>
    </div>
  );
}
