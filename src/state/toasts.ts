import { create } from "zustand";

// Transient notices. These replace `alert()`, which in a Tauri webview blocks
// the whole UI behind a modal the user has to dismiss before they can even see
// the note the failure was about.

export type ToastKind = "error" | "info";

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
}

/** How long a toast stays up. Errors linger — they're worth reading. */
const TTL: Record<ToastKind, number> = { error: 8000, info: 3000 };

interface ToastStore {
  toasts: Toast[];
  push: (kind: ToastKind, message: string) => void;
  dismiss: (id: number) => void;
}

let nextId = 1;

export const useToasts = create<ToastStore>((set, get) => ({
  toasts: [],
  push: (kind, message) => {
    const id = nextId++;
    set((s) => ({ toasts: [...s.toasts, { id, kind, message }] }));
    window.setTimeout(() => get().dismiss(id), TTL[kind]);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

/** Report a failure. `err` is stringified, so an unknown from a catch works. */
export function toastError(message: string, err?: unknown) {
  useToasts.getState().push("error", err === undefined ? message : `${message}: ${err}`);
}

export function toastInfo(message: string) {
  useToasts.getState().push("info", message);
}
