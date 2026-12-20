import { useState, type ReactNode } from "react";
import type { MenuItem } from "@/components/ui/Menu";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import type { Group, Host } from "@/types";
import { browseFiles, connectHost, copySshCommand, showMonitor } from "./actions";
import { AppearanceDialog } from "./Appearance";
import { GroupDialog } from "./GroupDialog";
import { HostDialog } from "./HostDialog";
import { ImportDialog } from "./ImportDialog";
import { TmuxDialog } from "./TmuxDialog";
import { arrangement, type Place } from "./tree";

type Editing =
  | { type: "host"; host?: Host; groupId?: string }
  | { type: "group"; group?: Group }
  | { type: "import" }
  | { type: "tmux"; host: Host }
  | { type: "appearance"; host: Host };

export const report = (work: Promise<unknown>) =>
  void work.catch((error: unknown) => notify(toError(error).message, "error"));

/** Moves a host to a group or next to another host. */
export function placeHost(id: string, target: Place): void {
  const { groups, hosts } = useLibrary.getState();
  const ordered = arrangement(groups, hosts, id, target);
  if (ordered) report(ipc.hosts.arrange(target.group, ordered));
}

const groupOf = (host: Host) => useLibrary.getState().groups.find((group) => group.id === host.group_id)?.id ?? null;

function move(host: Host, step: 1 | -1): void {
  const group = groupOf(host);
  const siblings = useLibrary.getState().hosts.filter((h) => groupOf(h) === group);
  const other = siblings[siblings.findIndex((h) => h.id === host.id) + step];
  if (other) placeHost(host.id, { group, beside: { host: other.id, after: step === 1 } });
}

async function removeHost(host: Host): Promise<void> {
  const ok = await confirm({
    title: `Delete ${host.name}?`,
    description: "The host is removed from your library. Open sessions keep running.",
    confirm: "Delete host",
    destructive: true,
  });
  if (ok) await ipc.hosts.remove(host.id);
}

async function removeGroup(group: Group, withHosts: boolean): Promise<void> {
  const ok = await confirm({
    title: `Delete ${group.name}?`,
    description: withHosts
      ? "The group, its subgroups and every host inside them are deleted."
      : "Hosts and subgroups inside it move up one level and are kept.",
    confirm: withHosts ? "Delete group and hosts" : "Delete group",
    destructive: true,
  });
  if (ok) await ipc.groups.remove(group.id, withHosts);
}

interface HostActions {
  edit: (what: Editing) => void;
  hostMenu: (host: Host) => MenuItem[];
  groupMenu: (group: Group) => MenuItem[];
  /** The caller renders it once. */
  dialogs: ReactNode;
}

/** What can be done with hosts and groups, the same in every list of them. */
export function useHostActions(): HostActions {
  const [editing, edit] = useState<Editing | null>(null);
  const close = () => edit(null);
  return {
    edit,
    hostMenu: (host) => [
      { label: "Connect", onSelect: () => connectHost(host) },
      { label: "Browse files", onSelect: () => browseFiles(host) },
      { label: "Show monitor", onSelect: () => showMonitor(host) },
      ...(host.session_mode === "tmux" ? [{ label: "tmux sessions…", onSelect: () => edit({ type: "tmux", host }) }] : []),
      { label: "Edit", separated: true, onSelect: () => edit({ type: "host", host }) },
      { label: "Change icon…", onSelect: () => edit({ type: "appearance", host }) },
      { label: "Duplicate", onSelect: () => report(ipc.hosts.duplicate(host.id)) },
      { label: "Copy SSH command", onSelect: () => report(copySshCommand(host)) },
      { label: "Move up", separated: true, onSelect: () => move(host, -1) },
      { label: "Move down", onSelect: () => move(host, 1) },
      { label: "Delete", separated: true, destructive: true, onSelect: () => report(removeHost(host)) },
    ],
    groupMenu: (group) => [
      { label: "Add host here", onSelect: () => edit({ type: "host", groupId: group.id }) },
      { label: "Edit", onSelect: () => edit({ type: "group", group }) },
      { label: "Delete group", separated: true, destructive: true, onSelect: () => report(removeGroup(group, false)) },
      { label: "Delete with hosts", destructive: true, onSelect: () => report(removeGroup(group, true)) },
    ],
    dialogs: (
      <>
        {editing?.type === "host" && <HostDialog host={editing.host} groupId={editing.groupId} onClose={close} />}
        {editing?.type === "import" && <ImportDialog onClose={close} />}
        {editing?.type === "appearance" && <AppearanceDialog host={editing.host} onClose={close} />}
        {editing?.type === "tmux" && <TmuxDialog host={editing.host} onClose={close} />}
        {editing?.type === "group" && <GroupDialog group={editing.group} onClose={close} />}
      </>
    ),
  };
}
