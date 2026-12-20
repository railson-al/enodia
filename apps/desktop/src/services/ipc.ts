import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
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
  window: {
    chrome: () => call<T.WindowChrome>("window_chrome"),
    control: (control: T.WindowControl) => {
      const window = getCurrentWindow();
      if (control === "minimize") return window.minimize();
      return control === "maximize" ? window.toggleMaximize() : window.close();
    },
    isMaximized: () => getCurrentWindow().isMaximized(),
    isFullscreen: () => getCurrentWindow().isFullscreen(),
    onResized: (handler: () => void) => getCurrentWindow().onResized(handler),
  },
  app: {
    /** A key press, click or paste of the user. */
    activity: () => call<undefined>("user_activity"),
  },
  clipboard: {
    /** Only for an explicit paste action. */
    read: () => call<string>("clipboard_read"),
  },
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
    /** Signs in with unsaved settings. Answers in milliseconds. */
    test: (host: T.HostDraft) => call<number>("host_test", { host }),
    /** A host to connect to without adding it to the library. */
    unsaved: (username: string, address: string, port: number) =>
      call<T.Host>("host_unsaved", { username, address, port }),
    /** Seconds since the Unix epoch, by host id. */
    lastConnected: () => call<Record<string, number>>("host_last_connected"),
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
      call<T.Identity | null>("identity_pick_key", { name, passphrase }),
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
  snippets: {
    list: () => call<T.Snippet[]>("snippet_list"),
    save: (snippet: T.Snippet) => call<T.Snippet>("snippet_save", { snippet }),
    remove: (id: string) => call<undefined>("snippet_delete", { id }),
    review: (body: string) => call<T.ReviewReason[]>("snippet_review", { body }),
  },
  workspaces: {
    list: () => call<T.WorkspaceLayout[]>("workspace_list"),
    save: (layout: T.WorkspaceLayout) => call<undefined>("workspace_save", { layout }),
    remove: (id: string) => call<undefined>("workspace_delete", { id }),
  },
  tmux: {
    list: (hostId: string, password: string | null) => call<T.TmuxSession[]>("tmux_list", { hostId, password }),
    end: (hostId: string, name: string) => call<undefined>("tmux_end", { hostId, name }),
  },
  sync: {
    overview: () => call<T.SyncOverview>("sync_overview"),
    setup: (url: string, token: string, deviceName: string) => call<undefined>("sync_setup", { url, token, deviceName }),
    now: () => call<undefined>("sync_now"),
    disable: () => call<undefined>("sync_disable"),
    revoke: (id: string) => call<undefined>("device_revoke", { id }),
    enableDirect: (deviceName: string) => call<undefined>("peers_enable", { deviceName }),
    disableDirect: () => call<undefined>("peers_disable"),
    setRelay: (relay: string | null) => call<undefined>("peers_relay", { relay }),
    setAddress: (id: string, address: string) => call<undefined>("peer_address", { id, address }),
    conflicts: () => call<T.Conflict[]>("conflict_list"),
    resolve: (id: string, keep: string | null, seen: string[]) => call<undefined>("conflict_resolve", { id, keep, seen }),
  },
  pairing: {
    state: () => call<T.PairingState>("pairing_state"),
    invite: (password: string | null) => call<undefined>("pairing_invite", { password }),
    join: (address: string, code: string, deviceName: string) => call<undefined>("pairing_join", { address, code, deviceName }),
    decide: (accept: boolean) => call<undefined>("pairing_decide", { accept }),
    cancel: () => call<undefined>("pairing_cancel"),
  },
  managed: {
    list: () => call<T.ManagedSession[]>("managed_list"),
    end: (id: string) => call<undefined>("managed_end", { id }),
  },
  monitor: {
    read: (hostId: string) => call<T.HostMetrics>("host_metrics", { hostId }),
  },
  sftp: {
    open: (hostId: string, password: string | null) => call<undefined>("sftp_open", { hostId, password }),
    close: (hostId: string) => call<undefined>("sftp_close", { hostId }),
    list: (hostId: string, path: string | null) => call<T.Listing>("sftp_list", { hostId, path }),
    createDirectory: (hostId: string, directory: string, name: string) =>
      call<undefined>("sftp_create_directory", { hostId, directory, name }),
    rename: (hostId: string, directory: string, from: string, to: string) =>
      call<undefined>("sftp_rename", { hostId, directory, from, to }),
    remove: (hostId: string, directory: string, name: string) =>
      call<undefined>("sftp_delete", { hostId, directory, name }),
    upload: (hostId: string, directory: string) => call<number>("sftp_upload", { hostId, directory }),
    download: (hostId: string, directory: string, names: string[]) =>
      call<number>("sftp_download", { hostId, directory, names }),
  },
  transfers: {
    list: () => call<T.Transfer[]>("transfer_list"),
    cancel: (id: string) => call<undefined>("transfer_cancel", { id }),
    retry: (id: string, overwrite: boolean) => call<undefined>("transfer_retry", { id, overwrite }),
    clear: () => call<undefined>("transfer_clear"),
  },
  openssh: {
    preview: (choose: boolean) => call<T.ImportPreview | null>("openssh_preview", { choose }),
    includes: () => call<T.ImportPreview>("openssh_includes"),
    import: (selection: T.ImportSelection) => call<T.ImportReport>("openssh_import", { selection }),
  },
  layout: {
    load: () => call<T.WorkspaceLayout | null>("layout_load"),
    save: (layout: T.WorkspaceLayout) => call<undefined>("layout_save", { layout }),
  },
  backup: {
    export: (password: string | null, passphrase: string) => call<boolean>("backup_export", { password, passphrase }),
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
    takeControl: (id: string) => call<undefined>("session_take_control", { id }),
    close: (id: string) => call<undefined>("session_close", { id }),
  },
  onClientEvent: (handler: (event: T.ClientEvent) => void) =>
    listen<T.ClientEvent>("client-event", ({ payload }) => handler(payload)),
  onTransfer: (handler: (transfer: T.Transfer) => void) =>
    listen<T.Transfer>("transfer", ({ payload }) => handler(payload)),
  onTransfersLagged: (handler: () => void) => listen("transfers-lagged", handler),
  onSessionState: (handler: (id: string, state: T.SessionState) => void) =>
    listen<{ id: string; state: T.SessionState }>("session-state", ({ payload }) =>
      handler(payload.id, payload.state),
    ),
};
