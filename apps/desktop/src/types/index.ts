// Mirrors the serde types of enodia-core and enodia-client.

export type ErrorCode =
  | "invalid_input" | "not_found" | "conflict" | "vault_locked" | "vault_unavailable"
  | "wrong_password" | "host_key_unknown" | "host_key_changed" | "authentication_failed"
  | "credential_required" | "passphrase_required" | "unreachable" | "timeout" | "cancelled"
  | "disconnected" | "unsupported" | "permission_denied" | "already_exists"
  | "limit_exceeded" | "storage" | "internal";

export interface HostKeyDetails {
  address: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  public_key: string;
  previous_fingerprint: string | null;
}

export interface EnodiaError {
  code: ErrorCode;
  message: string;
  retryable: boolean;
  host_key?: HostKeyDetails;
}

export type WindowControl = "minimize" | "maximize" | "close";

export interface WindowChrome {
  platform: "linux" | "macos" | "windows";
  left: WindowControl[];
  right: WindowControl[];
  rounded: boolean;
}

export type SessionMode = "direct" | "tmux" | "relay" | "managed";

export type Environment = "none" | "staging" | "production";

export interface HostDraft {
  id: string | null;
  name: string;
  address: string;
  port: number;
  username: string;
  identity_id: string | null;
  group_id: string | null;
  tags: string[];
  notes: string;
  session_mode: SessionMode;
  environment: Environment;
  /** Names from `features/hosts/hostIcons.ts`; unknown ones show the default. */
  icon: string | null;
  color: string | null;
}

export interface Host extends HostDraft {
  id: string;
  sort_order: number;
}

export interface Group {
  id: string;
  name: string;
  parent_id: string | null;
  sort_order: number;
}

export interface Identity {
  id: string;
  name: string;
  kind: "password" | "key";
  algorithm: string | null;
  fingerprint: string | null;
  public_key: string | null;
  host_count: number;
}

export interface KnownHost {
  id: string;
  address: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  public_key: string;
}

export interface VaultStatus {
  state: "uninitialized" | "locked" | "unlocked";
  keychain_available: boolean;
  has_password: boolean;
  has_keychain: boolean;
}

export interface Preferences {
  theme: "dark" | "light" | "system";
  terminal_theme: string;
  terminal_font: string;
  terminal_font_size: number;
  terminal_scrollback: number;
  shell: string;
  confirm_multiline_paste: boolean;
  reconnect_attempts: number;
  vault_timeout_minutes: number;
  close_sessions_on_lock: boolean;
  monitor_interval_seconds: number;
  keybindings: Record<string, string>;
}

export type SessionSource = { type: "local" } | { type: "host"; host_id: string; tmux?: string; managed?: string };

export type SessionState =
  | { status: "created" | "connecting" | "verifying_host" | "authenticating" | "connected" | "closed" }
  | { status: "reconnecting"; attempt: number; error: EnodiaError | null }
  | { status: "disconnected"; exit_code: number | null; error: EnodiaError | null };

export interface SessionInfo {
  id: string;
  title: string;
  source: SessionSource;
  state: SessionState;
  /** Another device types in this managed session. */
  observing: boolean;
}

export type SplitDirection = "horizontal" | "vertical";

export type PaneLayout =
  | { type: "leaf"; source: SessionSource }
  | { type: "split"; direction: SplitDirection; ratio: number; first: PaneLayout; second: PaneLayout };

export interface WorkspaceLayout {
  id: string;
  name: string;
  tabs: { title: string; root: PaneLayout }[];
  active_tab: number;
}

export type ClientEvent = {
  type: "vault_changed" | "library_changed" | "sessions_changed" | "sync_changed" | "pairing_changed" | "sync_requested";
};

export interface Device {
  id: string;
  name: string;
  is_this: boolean;
  revoked: boolean;
}

export interface ServerStatus {
  url: string;
  syncing: boolean;
  error: EnodiaError | null;
  last_synced_at: number | null;
  rejected: number;
  waiting: number;
  rewound: boolean;
  relay: boolean;
  managed_sessions: boolean;
}

export interface PeerInfo {
  id: string;
  address: string;
  /** Nobody told where it is yet. */
  unknown: boolean;
  connected: boolean;
  syncing: boolean;
  error: EnodiaError | null;
  last_synced_at: number | null;
  rejected: number;
  waiting: number;
}

export interface PeersStatus {
  listening: boolean;
  error: EnodiaError | null;
  address: string;
  relay: string | null;
  peers: PeerInfo[];
}

export interface Usage {
  used: number;
  total: number;
  percent: number;
}

/** Absent values are unknown, never zero. */
export interface HostMetrics {
  taken_at: number;
  ssh_rtt_ms: number | null;
  cpu_percent: number | null;
  memory: Usage | null;
  disks: (Usage & { mount: string })[];
  load: [number, number, number] | null;
  uptime_seconds: number | null;
}

export interface SyncOverview {
  enabled: boolean;
  revoked: boolean;
  devices: Device[];
  server: ServerStatus | null;
  peers: PeersStatus | null;
  conflicts: number;
}

export type PairingState =
  | { step: "idle" | "starting" | "finished" }
  | { step: "waiting"; address: string; code: string }
  | { step: "compare"; short_code: string; device: string | null }
  | { step: "failed"; error: EnodiaError };

export interface ConflictVersion {
  op_id: string | null;
  device: string | null;
  deleted: boolean;
  fields: { label: string; value: string }[];
}

export interface Conflict {
  id: string;
  kind: "host" | "group" | "identity" | "known_host" | "snippet" | "workspace";
  title: string;
  sensitive: boolean;
  current: ConflictVersion;
  others: ConflictVersion[];
}

export interface ManagedSession {
  id: string;
  title: string;
  target: { host: string; port: number };
  username: string;
  attached: number;
  expires_in_seconds: number | null;
}

export interface Snippet {
  id: string;
  title: string;
  description: string;
  body: string;
  tags: string[];
}

export type ReviewReason = "multiline" | "potentially_destructive" | "control_characters";

export interface TmuxSession {
  name: string;
  created: number;
  attached: boolean;
}

export interface RemoteEntry {
  name: string;
  kind: "file" | "directory" | "symlink" | "other";
  size: number | null;
  modified: number | null;
  mode: number | null;
  usable: boolean;
}

export interface Listing {
  path: string;
  entries: RemoteEntry[];
  truncated: boolean;
}

export type TransferState =
  | { status: "queued" | "running" | "completed" | "cancelled" }
  | { status: "failed"; error: EnodiaError };

export interface Transfer {
  id: string;
  host_id: string;
  direction: "download" | "upload";
  name: string;
  remote: string;
  done: number;
  total: number | null;
  state: TransferState;
}

export interface PreviewHost {
  alias: string;
  address: string;
  port: number;
  username: string;
  identity_file: string | null;
  unsupported: string[];
  duplicate: boolean;
  problem: string | null;
}

export interface ImportPreview {
  hosts: PreviewHost[];
  warnings: { file: string; line: number; message: string }[];
  includes: string[];
  has_known_hosts: boolean;
}

export interface ImportSelection {
  aliases: string[];
  default_username: string;
  keys: boolean;
  known_hosts: boolean;
}

export interface ImportReport {
  hosts: number;
  keys: number;
  known_hosts: number;
  skipped_keys: string[];
}
