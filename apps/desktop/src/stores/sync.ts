import { create } from "zustand";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import type { Conflict, PairingState, PeersStatus, SyncOverview } from "@/types";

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
  if (!overview?.enabled) return "Local mode";
  const { server, peers, revoked, conflicts } = overview;
  if (revoked) return "This device was revoked";
  if (conflicts > 0) return conflicts === 1 ? "1 sync conflict" : `${conflicts} sync conflicts`;
  if (!server) return peers ? peersLabel(peers) : "Sync not connected";
  if (server.syncing) return "Syncing…";
  if (server.error) return server.error.code === "authentication_failed" ? "Sync refused" : "Sync offline";
  return server.last_synced_at ? "Synced" : "Sync waiting";
}

function peersLabel({ peers, listening }: PeersStatus): string {
  if (!listening) return "Direct sync offline";
  if (peers.length === 0) return "No other device yet";
  if (peers.some((peer) => peer.syncing && peer.connected)) return "Syncing…";
  const connected = peers.filter((peer) => peer.connected).length;
  return connected === 0 ? "Devices unreachable" : `${connected} of ${peers.length} devices connected`;
}

export function syncIsOffline(overview: SyncOverview | null): boolean {
  if (overview?.server) return overview.server.error !== null;
  return overview?.enabled === true && !overview.peers?.peers.some((peer) => peer.connected);
}
