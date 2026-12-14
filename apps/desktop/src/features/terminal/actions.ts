import { confirm } from "@/stores/dialogs";
import { leaves, useWorkspace, type Leaf } from "@/stores/workspace";
import { disposeController } from "./controller";

const LIVE = new Set(["connecting", "verifying_host", "authenticating", "connected", "reconnecting"]);

async function canClose(panes: Leaf[]): Promise<boolean> {
  const { sessions, states } = useWorkspace.getState();
  const live = panes.filter((pane) => LIVE.has(states[sessions[pane.id] ?? ""]?.status ?? "")).length;
  if (live === 0) return true;
  const all = (kind: "tmux" | "managed") => panes.every(({ source }) => source.type === "host" && source[kind]);
  return confirm({
    title: live === 1 ? "Close active session?" : `Close ${live} active sessions?`,
    description: all("tmux")
      ? "The tmux session keeps running on the host. Attach again from the host's menu."
      : all("managed")
        ? "The session keeps running on your server. Attach again from Sync & Devices."
        : "Programs running in the terminal may be stopped.",
    confirm: "Close",
    destructive: true,
  });
}

export async function closePane(paneId: string): Promise<void> {
  const pane = useWorkspace.getState().tabs.flatMap((tab) => leaves(tab.root)).find((leaf) => leaf.id === paneId);
  if (!pane || !(await canClose([pane]))) return;
  useWorkspace.getState().closePane(paneId);
  disposeController(paneId);
}

/** Asks once for all of them. */
export async function closeTabs(ids: string[]): Promise<void> {
  const tabs = useWorkspace.getState().tabs.filter((tab) => ids.includes(tab.id));
  const panes = tabs.flatMap((tab) => leaves(tab.root));
  if (tabs.length === 0 || !(await canClose(panes))) return;
  tabs.forEach((tab) => useWorkspace.getState().closeTab(tab.id));
  panes.forEach((pane) => disposeController(pane.id));
}

export const closeTab = (id: string) => closeTabs([id]);
