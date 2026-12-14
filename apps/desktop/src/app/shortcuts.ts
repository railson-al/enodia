import { useEffect } from "react";
import { closePane } from "@/features/terminal/actions";
import { existingController } from "@/features/terminal/controller";
import { HOST_SEARCH_LABEL } from "@/features/hosts/HostsSidebar";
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
      useUi.setState({ view: "hosts" });
      return workspace.openTab("Local", { type: "local" });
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
      return useUi.getState().toggleSidebar();
    case "toggle-panel":
      useUi.setState({ view: "hosts" });
      return useUi.getState().togglePanel();
    case "search-hosts":
      useUi.setState({ view: "hosts", sidebarOpen: true });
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
