import { ipc, toError } from "@/services/ipc";
import { notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useUi } from "@/stores/ui";
import { connectedHosts, useWorkspace } from "@/stores/workspace";
import type { Environment, Host, SessionSource } from "@/types";

export const ENVIRONMENTS: Record<Environment, string> = { none: "", staging: "Staging", production: "Production" };

/** Opens a tab and shows it, wherever the user is. */
export function openSession(title: string, source: SessionSource): void {
  useWorkspace.getState().openTab(title, source);
  useUi.setState({ view: "terminal" });
}

export const openLocal = () => openSession("Local", { type: "local" });

export const connectHost = (host: Host) => openSession(host.name, { type: "host", host_id: host.id });

/** Goes to the terminal that is connected to the host, or connects one. */
export function openHost(host: Host): void {
  const workspace = useWorkspace.getState();
  const open = connectedHosts(workspace).get(host.id);
  if (!open) return connectHost(host);
  workspace.activateTab(open.tab);
  workspace.focusPane(open.pane);
  useUi.setState({ view: "terminal" });
}

export const browseFiles = (host: Host) => useUi.setState({ view: "files", filesHost: host.id });

export const showMonitor = (host: Host) => useUi.setState({ view: "monitor", monitorHost: host.id });

export interface Destination {
  username: string;
  address: string;
  port: number;
}

/** Reads `user@address` and `user@address:port`. Rust validates the parts. */
export function parseDestination(text: string): Destination | null {
  const parts = /^([^\s@]+)@(\[[^\s\]]+\]|[^\s:@]+|[0-9a-f:%.]*:[0-9a-f:%.]*:[0-9a-z:%.]*)(?::(\d{1,5}))?$/i.exec(text.trim());
  if (!parts?.[1] || !parts[2]) return null;
  const port = Number(parts[3] ?? 22);
  if (port < 1 || port > 65535) return null;
  return { username: parts[1], address: parts[2].replace(/^\[|\]$/g, ""), port };
}

/** Connects to an address; it enters the library only if the user saves it. */
export async function connectTo({ username, address, port }: Destination): Promise<void> {
  const { hosts } = useLibrary.getState();
  const saved = hosts.find((h) => h.username === username && h.address === address && h.port === port);
  if (saved) return openHost(saved);
  try {
    const host = await ipc.hosts.unsaved(username, address, port);
    useLibrary.setState((s) => ({ unsaved: [...s.unsaved.filter((h) => h.id !== host.id), host] }));
    openHost(host);
  } catch (error) {
    notify(toError(error).message, "error");
  }
}

const quote = (word: string) => (/^[\w.@%:+-]+$/.test(word) ? word : `'${word.replaceAll("'", `'\\''`)}'`);

export function sshCommand({ username, address, port }: Destination): string {
  const destination = `${username}@${address}`;
  return [
    "ssh",
    ...(port === 22 ? [] : ["-p", String(port)]),
    // A name that starts with a dash would be read as an option.
    ...(destination.startsWith("-") ? ["--"] : []),
    quote(destination),
  ].join(" ");
}

export async function copySshCommand(host: Host): Promise<void> {
  await navigator.clipboard.writeText(sshCommand(host));
  notify("SSH command copied.");
}

/** The address as people write it, with the port only when it is unusual. */
export const destination = ({ username, address, port }: Destination) =>
  `${username}@${port === 22 ? address : address.includes(":") ? `[${address}]:${port}` : `${address}:${port}`}`;

const DAY = 86_400_000;

/** "Today, 18:42", "3 days ago", then the date. */
export function formatAgo(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000);
  const midnight = (day: Date) => new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();
  const days = Math.max(0, Math.round((midnight(now) - midnight(date)) / DAY));
  const time = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (days === 0) return `Today, ${time}`;
  if (days === 1) return `Yesterday, ${time}`;
  if (days < 14) return `${days} days ago`;
  if (days < 60) return `${Math.floor(days / 7)} weeks ago`;
  return date.toLocaleDateString();
}
