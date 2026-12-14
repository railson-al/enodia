import { create } from "zustand";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import type { Conflict, PairingState, SyncOverview } from "@/types";

interface SyncState {
  overview: SyncOverview | null;
  conflicts: Conflict[];
  pairing: PairingState;
  refresh: () => Promise<void>;
  refreshPairing: () => Promise<void>;
}

export const useSync = create<SyncState>((set) => ({
  overview: null,
  conflicts: [],
  pairing: { step: "idle" },
  refresh: async () => {
    // Locking clears it, like the rest of the library.
    if (useLibrary.getState().vault?.state !== "unlocked") {
      return set({ overview: null, conflicts: [], pairing: { step: "idle" } });
    }
    try {
      const overview = await ipc.sync.overview();
      set({ overview, conflicts: overview.conflicts > 0 ? await ipc.sync.conflicts() : [] });
    } catch {
      // Locked meanwhile; the next event refreshes again.
    }
  },
  refreshPairing: async () => {
    const pairing = await ipc.pairing.state().catch((): PairingState => ({ step: "idle" }));
    set({ pairing });
  },
}));

export function syncLabel(overview: SyncOverview | null): string {
  if (!overview?.server) return "Local mode";
  const { server, revoked, conflicts } = overview;
  if (revoked) return "This device was revoked";
  if (conflicts > 0) return conflicts === 1 ? "1 sync conflict" : `${conflicts} sync conflicts`;
  if (server.syncing) return "Syncing…";
  if (server.error) return server.error.code === "authentication_failed" ? "Sync refused" : "Sync offline";
  return server.last_synced_at ? "Synced" : "Sync waiting";
}
