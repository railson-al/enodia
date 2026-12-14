import { confirm } from "@/stores/dialogs";
import { leaves, useWorkspace, type Leaf } from "@/stores/workspace";
import { disposeController } from "./controller";

const LIVE = new Set(["connecting", "verifying_host", "authenticating", "connected", "reconnecting"]);

async function canClose(panes: Leaf[]): Promise<boolean> {
  const { sessions, states } = useWorkspace.getState();
  const live = panes.filter((pane) => LIVE.has(states[sessions[pane.id] ?? ""]?.status ?? "")).length;
  if (live === 0) return true;
  const persistent = panes.every((pane) => pane.source.type === "host" && pane.source.tmux);
  return confirm({
    title: live === 1 ? "Close active session?" : `Close ${live} active sessions?`,
    description: persistent
      ? "The tmux session keeps running on the host. Attach again from the host's menu."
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

export async function closeTab(tabId: string): Promise<void> {
  const tab = useWorkspace.getState().tabs.find((t) => t.id === tabId);
  if (!tab) return;
  const panes = leaves(tab.root);
  if (!(await canClose(panes))) return;
  useWorkspace.getState().closeTab(tabId);
  panes.forEach((pane) => disposeController(pane.id));
}
