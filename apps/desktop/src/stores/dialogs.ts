import { create } from "zustand";

export interface ConfirmRequest {
  title: string;
  description: string;
  confirm: string;
  destructive?: boolean;
  /** Monospaced text to review, such as a snippet or a paste. */
  preview?: string;
}

interface Toast {
  id: number;
  message: string;
  tone: "info" | "error";
}

interface DialogState {
  confirm: (ConfirmRequest & { resolve: (ok: boolean) => void }) | null;
  toasts: Toast[];
  answer: (ok: boolean) => void;
  dismiss: (id: number) => void;
}

export const useDialogs = create<DialogState>((set, get) => ({
  confirm: null,
  toasts: [],
  answer: (ok) => {
    get().confirm?.resolve(ok);
    set({ confirm: null });
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((toast) => toast.id !== id) })),
}));

export function confirm(request: ConfirmRequest): Promise<boolean> {
  useDialogs.getState().answer(false);
  return new Promise((resolve) => useDialogs.setState({ confirm: { ...request, resolve } }));
}

let nextToast = 0;

/** Errors stay until dismissed; confirmations fade. Never pass secrets. */
export function notify(message: string, tone: Toast["tone"] = "info"): void {
  const id = nextToast++;
  useDialogs.setState((s) => ({ toasts: [...s.toasts.slice(-3), { id, message, tone }] }));
  if (tone === "info") setTimeout(() => useDialogs.getState().dismiss(id), 4000);
}
