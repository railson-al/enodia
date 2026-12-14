import { create } from "zustand";
import { ipc } from "@/services/ipc";
import type { Transfer } from "@/types";

interface TransferStore {
  byId: Record<string, Transfer>;
  put: (transfer: Transfer) => void;
  refresh: () => Promise<void>;
  clear: () => Promise<void>;
}

export const useTransfers = create<TransferStore>((set, get) => ({
  byId: {},
  put: (transfer) => set((s) => ({ byId: { ...s.byId, [transfer.id]: transfer } })),
  refresh: async () => {
    const all = await ipc.transfers.list();
    set({ byId: Object.fromEntries(all.map((transfer) => [transfer.id, transfer])) });
  },
  clear: async () => {
    await ipc.transfers.clear();
    await get().refresh();
  },
}));

export const isActive = ({ state }: Transfer) => state.status === "queued" || state.status === "running";
