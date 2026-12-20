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
  /** Seconds since the Unix epoch, by host id. Only of this device. */
  lastConnected: Record<string, number>;
  /** Hosts opened by address in this run, which are not in the library. */
  unsaved: Host[];
  loading: boolean;
  error: EnodiaError | null;
  refreshVault: () => Promise<void>;
  refresh: () => Promise<void>;
  refreshLastConnected: () => Promise<void>;
}

const EMPTY = { hosts: [], groups: [], identities: [], knownHosts: [], snippets: [], workspaces: [], lastConnected: {} };

/** Read-only view of what Rust holds. It never contains secrets. */
export const useLibrary = create<LibraryState>((set, get) => ({
  vault: null,
  ...EMPTY,
  unsaved: [],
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
      const [hosts, groups, identities, knownHosts, snippets, workspaces, lastConnected] = await Promise.all([
        ipc.hosts.list(),
        ipc.groups.list(),
        ipc.identities.list(),
        ipc.knownHosts.list(),
        ipc.snippets.list(),
        ipc.workspaces.list(),
        ipc.hosts.lastConnected(),
      ]);
      set({ hosts, groups, identities, knownHosts, snippets, workspaces, lastConnected, loading: false, error: null });
    } catch (error) {
      set({ error: toError(error), loading: false });
    }
  },
  refreshLastConnected: async () => {
    if (get().vault?.state !== "unlocked") return;
    const lastConnected = await ipc.hosts.lastConnected().catch(() => null);
    if (lastConnected && get().vault?.state === "unlocked") set({ lastConnected });
  },
}));

type Hosts = Pick<LibraryState, "hosts" | "unsaved">;

/** A host of the library, or one opened by address. */
export const findHost = ({ hosts, unsaved }: Hosts, id: string | null | undefined): Host | undefined =>
  hosts.find((host) => host.id === id) ?? unsaved.find((host) => host.id === id);
