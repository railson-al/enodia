import { IconAlertCircle, IconCircle, IconCircleCheck, IconCircleDashed, IconLoader2 } from "@tabler/icons-react";
import { cn } from "@/components/ui/cn";
import type { SessionState } from "@/types";

const LABELS: Record<SessionState["status"], string> = {
  created: "Not connected", connecting: "Connecting", verifying_host: "Verifying host",
  authenticating: "Authenticating", connected: "Connected", reconnecting: "Reconnecting",
  disconnected: "Disconnected", closed: "Closed",
};

export const statusLabel = (state?: SessionState) => LABELS[state?.status ?? "created"];

/** Shape and text carry the state, not just color. */
export function StatusDot({ state, size = 12 }: { state?: SessionState; size?: number }) {
  const label = statusLabel(state);
  const failed = state?.status === "disconnected" && state.error !== null;
  const [Icon, tone] = !state
    ? ([IconCircleDashed, "text-subtle"] as const)
    : state.status === "connected"
      ? ([IconCircleCheck, "text-success"] as const)
      : failed
        ? ([IconAlertCircle, "text-danger"] as const)
        : state.status === "disconnected" || state.status === "closed"
          ? ([IconCircle, "text-subtle"] as const)
          : ([IconLoader2, "animate-spin text-warning"] as const);
  return <Icon size={size} className={cn("shrink-0", tone)} role="img" aria-label={label} />;
}
