import { cn } from "@/components/ui/cn";
import type { SessionState } from "@/types";

const LABELS: Record<SessionState["status"], string> = {
  created: "Not connected", connecting: "Connecting", verifying_host: "Verifying host",
  authenticating: "Authenticating", connected: "Connected", reconnecting: "Reconnecting",
  disconnected: "Disconnected", closed: "Closed",
};

export const statusLabel = (state?: SessionState) => LABELS[state?.status ?? "created"];

/** Filled, hollow, pulsing or square: the shape tells the state, not just the color. */
export function StatusDot({ state }: { state?: SessionState }) {
  const status = state?.status ?? "created";
  const failed = state?.status === "disconnected" && state.error !== null;
  return (
    <span
      role="img"
      aria-label={statusLabel(state)}
      title={statusLabel(state)}
      className={cn(
        "size-2 shrink-0 border-[1.5px]",
        failed ? "rounded-[2px] border-danger bg-danger" : "rounded-full",
        status === "connected" && "border-accent bg-accent",
        !failed && ["created", "disconnected", "closed"].includes(status) && "border-idle",
        ["connecting", "verifying_host", "authenticating", "reconnecting"].includes(status) && "animate-pulse border-warning",
      )}
    />
  );
}
