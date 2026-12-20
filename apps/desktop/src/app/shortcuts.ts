import { useEffect } from "react";
import { closePane } from "@/features/terminal/actions";
import { existingController } from "@/features/terminal/controller";
import { openLocal } from "@/features/hosts/actions";
import { HOST_SEARCH_LABEL } from "@/features/hosts/HostsPage";
import { ipc } from "@/services/ipc";
import { usePreferences } from "@/stores/preferences";
import { useUi } from "@/stores/ui";
import { activeLeaf, useWorkspace } from "@/stores/workspace";
import { matchAction, type Action } from "./keybindings";

export function focusActiveTerminal(): void {
  existingController(activeLeaf(useWorkspace.getState())?.id)?.focus();
}

export function perform(action: Action): void {
  const workspace = useWorkspace.getState();
  const pane = activeLeaf(workspace);
  switch (action) {
    case "palette":
      return useUi.setState({ paletteOpen: true });
    case "new-terminal":
      return openLocal();
    case "close-pane":
      return void (pane && closePane(pane.id));
    case "next-tab":
      return workspace.cycleTab(1);
    case "previous-tab":
      return workspace.cycleTab(-1);
    case "split-vertical":
      return workspace.splitPane("vertical");
    case "split-horizontal":
      return workspace.splitPane("horizontal");
    case "next-pane":
      return workspace.cyclePane(1);
    case "previous-pane":
      return workspace.cyclePane(-1);
    case "toggle-sidebar":
      return useUi.getState().toggleNav();
    case "toggle-panel":
      // From another screen the user wants to see it, not to close it.
      if (useUi.getState().view !== "terminal") return useUi.setState({ view: "terminal", panelOpen: true });
      return useUi.getState().togglePanel();
    case "toggle-tree":
      return useUi.getState().toggleTree();
    case "search-hosts":
      useUi.setState({ view: "hosts" });
      return void requestAnimationFrame(() =>
        document.querySelector<HTMLInputElement>(`input[aria-label="${HOST_SEARCH_LABEL}"]`)?.focus(),
      );
    case "lock-vault":
      return void ipc.vault.lock();
    case "copy":
      return void existingController(pane?.id)?.copy();
  }
}

export function useShortcuts(): void {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      // Dialogs own the keyboard while they are open.
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
      const inTerminal = event.target instanceof Element && event.target.closest(".xterm") !== null;
      const action = matchAction(event, usePreferences.getState().value.keybindings, inTerminal);
      if (!action || (action === "copy" && !inTerminal)) return;
      event.preventDefault();
      perform(action);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
