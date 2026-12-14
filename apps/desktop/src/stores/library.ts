import { create } from "zustand";
import { ipc, toError } from "@/services/ipc";
import type { EnodiaError, Group, Host, Identity, KnownHost, Snippet, VaultStatus, WorkspaceLayout } from "@/types";

interface LibraryState {
  vault: VaultStatus | null;
  hosts: Host[];
  groups: Group[];
  identities: Identity[];
  knownHosts: KnownHost[];
  snippets: Snippet[];
  workspaces: WorkspaceLayout[];
  loading: boolean;
  error: EnodiaError | null;
  refreshVault: () => Promise<void>;
  refresh: () => Promise<void>;
}

const EMPTY = { hosts: [], groups: [], identities: [], knownHosts: [], snippets: [], workspaces: [] };

/** Read-only view of what Rust holds. It never contains secrets. */
export const useLibrary = create<LibraryState>((set, get) => ({
  vault: null,
  ...EMPTY,
  loading: true,
  error: null,
  refreshVault: async () => {
    try {
      const vault = await ipc.vault.status();
      set({ vault });
      // Locking also clears the copies shown in the interface.
      if (vault.state === "unlocked") await get().refresh();
      else set({ ...EMPTY, loading: false, error: null });
    } catch (error) {
      set({ error: toError(error), loading: false });
    }
  },
  refresh: async () => {
    if (get().vault?.state !== "unlocked") return;
    try {
      const [hosts, groups, identities, knownHosts, snippets, workspaces] = await Promise.all([
        ipc.hosts.list(),
        ipc.groups.list(),
        ipc.identities.list(),
        ipc.knownHosts.list(),
        ipc.snippets.list(),
        ipc.workspaces.list(),
      ]);
      set({ hosts, groups, identities, knownHosts, snippets, workspaces, loading: false, error: null });
    } catch (error) {
      set({ error: toError(error), loading: false });
    }
  },
}));
