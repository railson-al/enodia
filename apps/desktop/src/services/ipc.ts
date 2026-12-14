import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type * as T from "@/types";

export function toError(value: unknown): T.EnodiaError {
  if (typeof value === "object" && value !== null && "code" in value && "message" in value) {
    return value as T.EnodiaError;
  }
  return { code: "internal", message: "Something went wrong. Try again.", retryable: false };
}

async function call<R>(command: string, args?: Record<string, unknown>): Promise<R> {
  try {
    return await invoke<R>(command, args);
  } catch (error) {
    throw toError(error);
  }
}

export interface OutputFrame {
  cursor: number;
  gap: boolean;
  data: Uint8Array;
}

/** Layout set by `encode` in src-tauri/src/terminal.rs. */
export function decodeFrame(buffer: ArrayBuffer): OutputFrame {
  const view = new DataView(buffer);
  return {
    cursor: Number(view.getBigUint64(0, true)),
    gap: view.getUint8(8) === 1,
    data: new Uint8Array(buffer, 9),
  };
}

export const ipc = {
  vault: {
    status: () => call<T.VaultStatus>("vault_status"),
    create: (password: string | null, keychain: boolean) => call<undefined>("vault_create", { password, keychain }),
    unlock: (password: string | null) => call<undefined>("vault_unlock", { password }),
    lock: () => call<undefined>("vault_lock"),
    setPassword: (current: string | null, next: string | null) =>
      call<undefined>("vault_set_password", { current, new: next }),
    setKeychain: (enabled: boolean, password: string | null) =>
      call<undefined>("vault_set_keychain", { enabled, password }),
  },
  preferences: {
    get: () => call<T.Preferences>("preferences_get"),
    set: (preferences: T.Preferences) => call<undefined>("preferences_set", { preferences }),
  },
  hosts: {
    list: () => call<T.Host[]>("host_list"),
    save: (host: T.HostDraft) => call<T.Host>("host_save", { host }),
    duplicate: (id: string) => call<T.Host>("host_duplicate", { id }),
    remove: (id: string) => call<undefined>("host_delete", { id }),
    arrange: (groupId: string | null, ordered: string[]) => call<undefined>("host_arrange", { groupId, ordered }),
  },
  groups: {
    list: () => call<T.Group[]>("group_list"),
    save: (group: T.Group) => call<T.Group>("group_save", { group }),
    remove: (id: string, deleteHosts: boolean) => call<undefined>("group_delete", { id, deleteHosts }),
  },
  identities: {
    list: () => call<T.Identity[]>("identity_list"),
    generate: (name: string) => call<T.Identity>("identity_generate", { name }),
    import: (name: string, privateKey: string, passphrase: string | null) =>
      call<T.Identity>("identity_import", { name, privateKey, passphrase }),
    importFile: (name: string, passphrase: string | null) =>
      call<boolean>("identity_pick_key", { name, passphrase }),
    addPassword: (name: string, password: string) =>
      call<T.Identity>("identity_add_password", { name, password }),
    rename: (id: string, name: string) => call<undefined>("identity_rename", { id, name }),
    remove: (id: string) => call<undefined>("identity_delete", { id }),
    exportKey: (id: string, password: string | null) => call<boolean>("identity_export", { id, password }),
  },
  knownHosts: {
    list: () => call<T.KnownHost[]>("known_host_list"),
    trust: (details: T.HostKeyDetails) => call<undefined>("known_host_trust", { details }),
    forget: (id: string) => call<undefined>("known_host_forget", { id }),
  },
  layout: {
    load: () => call<T.WorkspaceLayout | null>("layout_load"),
    save: (layout: T.WorkspaceLayout) => call<undefined>("layout_save", { layout }),
  },
  backup: {
    export: (passphrase: string) => call<boolean>("backup_export", { passphrase }),
    restore: (passphrase: string) => call<number | null>("backup_restore", { passphrase }),
  },
  sessions: {
    list: () => call<T.SessionInfo[]>("session_list"),
    open: (source: T.SessionSource, cols: number, rows: number) =>
      call<T.SessionInfo>("session_open", { request: { source, cols, rows } }),
    subscribe: (id: string, cursor: number | null, onFrame: (frame: OutputFrame) => void) => {
      const output = new Channel<ArrayBuffer>();
      output.onmessage = (buffer) => onFrame(decodeFrame(buffer));
      return call<number>("session_subscribe", { id, cursor, output });
    },
    unsubscribe: (id: string, view: number) => call<undefined>("session_unsubscribe", { id, view }),
    ack: (id: string, view: number, cursor: number) => call<undefined>("session_ack", { id, view, cursor }),
    write: (id: string, data: string) => call<undefined>("session_write", { id, data }),
    resize: (id: string, cols: number, rows: number) => call<undefined>("session_resize", { id, cols, rows }),
    reconnect: (id: string) => call<undefined>("session_reconnect", { id }),
    authenticate: (id: string, password: string, save: boolean) =>
      call<undefined>("session_authenticate", { id, password, save }),
    close: (id: string) => call<undefined>("session_close", { id }),
  },
  onClientEvent: (handler: (event: T.ClientEvent) => void) =>
    listen<T.ClientEvent>("client-event", ({ payload }) => handler(payload)),
  onSessionState: (handler: (id: string, state: T.SessionState) => void) =>
    listen<{ id: string; state: T.SessionState }>("session-state", ({ payload }) =>
      handler(payload.id, payload.state),
    ),
};
