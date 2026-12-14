import { useEffect } from "react";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import { describeLayout, useWorkspace } from "@/stores/workspace";

const LAYOUT_ID = "00000000-0000-0000-0000-000000000000";
let restored = false;

/** Restores the last layout once, disconnected, and saves later changes. */
export function useLayoutPersistence(): void {
  const unlocked = useLibrary((s) => s.vault?.state === "unlocked");
  useEffect(() => {
    if (!unlocked) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const save = () => {
      const { tabs, activeTab } = useWorkspace.getState();
      void ipc.layout.save(describeLayout(tabs, activeTab, LAYOUT_ID, "Last session")).catch(() => {});
    };
    if (restored) {
      // Tabs may have changed while the vault was locked.
      save();
    } else {
      restored = true;
      void ipc.layout.load().then(
        (layout) => {
          if (layout && useWorkspace.getState().tabs.length === 0) useWorkspace.getState().restore(layout, false);
        },
        () => {},
      );
    }
    const stop = useWorkspace.subscribe((state, previous) => {
      if (state.tabs === previous.tabs && state.activeTab === previous.activeTab) return;
      clearTimeout(timer);
      timer = setTimeout(save, 500);
    });
    return () => {
      clearTimeout(timer);
      stop();
    };
  }, [unlocked]);
}
