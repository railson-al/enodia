import { ChevronDown, ChevronRight, FileDown, Folder, FolderPlus, Plus, Server, SquareTerminal } from "lucide-react";
import { useMemo, useRef, useState, type KeyboardEvent } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { SearchInput, SidebarHeader } from "@/components/shared/SidebarHeader";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ActionMenu } from "@/components/ui/Menu";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useUi } from "@/stores/ui";
import { useWorkspace } from "@/stores/workspace";
import type { Group, Host } from "@/types";
import { GroupDialog } from "./GroupDialog";
import { HostDialog } from "./HostDialog";
import { ImportDialog } from "./ImportDialog";
import { TmuxDialog } from "./TmuxDialog";
import { buildRows, type Row } from "./tree";

type Editing =
  | { type: "host"; host?: Host; groupId?: string }
  | { type: "group"; group?: Group }
  | { type: "import" }
  | { type: "tmux"; host: Host }
  | null;

export const HOST_SEARCH_LABEL = "Search hosts";

const report = (work: Promise<unknown>) => work.catch((error: unknown) => notify(toError(error).message, "error"));

export function HostsSidebar() {
  const { hosts, groups, loading } = useLibrary();
  const openTab = useWorkspace((s) => s.openTab);
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [cursor, setCursor] = useState(0);
  const [editing, setEditing] = useState<Editing>(null);
  const list = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => buildRows(groups, hosts, query, collapsed), [groups, hosts, query, collapsed]);

  const connect = (host: Host) => openTab(host.name, { type: "host", host_id: host.id });
  const toggle = (id: string) =>
    setCollapsed((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  const activate = (row: Row) => (row.type === "host" ? connect(row.host) : toggle(row.group.id));

  const move = (host: Host, step: 1 | -1) => {
    const siblings = hosts.filter((h) => h.group_id === host.group_id).map((h) => h.id);
    const from = siblings.indexOf(host.id);
    const to = from + step;
    if (to < 0 || to >= siblings.length) return;
    siblings.splice(from, 1);
    siblings.splice(to, 0, host.id);
    void report(ipc.hosts.arrange(host.group_id, siblings));
  };

  const removeHost = async (host: Host) => {
    const ok = await confirm({
      title: `Delete ${host.name}?`,
      description: "The host is removed from your library. Open sessions keep running.",
      confirm: "Delete host",
      destructive: true,
    });
    if (ok) await report(ipc.hosts.remove(host.id));
  };

  const removeGroup = async (group: Group, withHosts: boolean) => {
    const ok = await confirm({
      title: `Delete ${group.name}?`,
      description: withHosts
        ? "The group, its subgroups and every host inside them are deleted."
        : "Hosts and subgroups inside it move up one level and are kept.",
      confirm: withHosts ? "Delete group and hosts" : "Delete group",
      destructive: true,
    });
    if (ok) await report(ipc.groups.remove(group.id, withHosts));
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const row = rows[cursor];
    const focus = (index: number) => {
      const next = Math.max(0, Math.min(rows.length - 1, index));
      setCursor(next);
      list.current?.querySelector<HTMLElement>(`[data-index="${next}"]`)?.focus();
    };
    if (event.target !== event.currentTarget && !(event.target as HTMLElement).dataset.index) return;
    if (event.key === "ArrowDown") focus(cursor + 1);
    else if (event.key === "ArrowUp") focus(cursor - 1);
    else if (event.key === "Home") focus(0);
    else if (event.key === "End") focus(rows.length - 1);
    else if (row && event.key === "Enter") activate(row);
    else if (row?.type === "group" && event.key === (row.open ? "ArrowLeft" : "ArrowRight")) toggle(row.group.id);
    else return;
    event.preventDefault();
  };

  return (
    <>
      <SidebarHeader title="Hosts">
        <IconButton label="New local terminal" onClick={() => openTab("Local", { type: "local" })}>
          <SquareTerminal size={16} aria-hidden />
        </IconButton>
        <IconButton label="Import SSH config" onClick={() => setEditing({ type: "import" })}>
          <FileDown size={16} aria-hidden />
        </IconButton>
        <IconButton label="New group" onClick={() => setEditing({ type: "group" })}>
          <FolderPlus size={16} aria-hidden />
        </IconButton>
        <IconButton label="New host" onClick={() => setEditing({ type: "host" })}>
          <Plus size={16} aria-hidden />
        </IconButton>
      </SidebarHeader>
      <SearchInput label={HOST_SEARCH_LABEL} value={query} onChange={setQuery} />
      {rows.length === 0 && !loading ? (
        query ? (
          <EmptyState icon={Server} title="No matching hosts" />
        ) : (
          <EmptyState icon={Server} title="No hosts yet" description="Add a host or import your SSH config.">
            <Button variant="primary" onClick={() => setEditing({ type: "host" })}>
              Add host
            </Button>
            <Button onClick={() => setEditing({ type: "import" })}>Import</Button>
          </EmptyState>
        )
      ) : (
        <div ref={list} role="tree" aria-label="Hosts" tabIndex={-1} onKeyDown={onKeyDown} className="min-h-0 flex-1 overflow-y-auto pb-2">
          {rows.map((row, index) => {
            const name = row.type === "host" ? row.host.name : row.group.name;
            return (
              <div
                key={row.type === "host" ? row.host.id : row.group.id}
                role="treeitem"
                aria-level={row.depth + 1}
                aria-label={name}
                aria-expanded={row.type === "group" ? row.open : undefined}
                aria-selected={index === cursor}
                tabIndex={index === Math.min(cursor, rows.length - 1) ? 0 : -1}
                data-index={index}
                onFocus={() => setCursor(index)}
                onClick={() => (row.type === "group" ? toggle(row.group.id) : setCursor(index))}
                onDoubleClick={() => row.type === "host" && connect(row.host)}
                onKeyDown={() => {}}
                style={{ paddingLeft: 8 + row.depth * 14 }}
                className={cn(
                  "group flex h-7 items-center gap-1.5 pr-1 text-body",
                  index === cursor ? "bg-selected" : "hover:bg-raised",
                )}
              >
                {row.type === "group" ? (
                  <>
                    {row.open ? <ChevronDown size={14} aria-hidden /> : <ChevronRight size={14} aria-hidden />}
                    <Folder size={14} className="shrink-0 text-subtle" aria-hidden />
                    <span className="min-w-0 flex-1 truncate">{name}</span>
                    <span className="text-meta text-subtle group-focus-within:hidden group-hover:hidden">{row.count}</span>
                    <ActionMenu
                      label={`Actions for ${name}`}
                      className="opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus:opacity-100 data-[state=open]:opacity-100"
                      items={[
                        { label: "Add host here", onSelect: () => setEditing({ type: "host", groupId: row.group.id }) },
                        { label: "Edit", onSelect: () => setEditing({ type: "group", group: row.group }) },
                        { label: "Delete group", destructive: true, onSelect: () => void removeGroup(row.group, false) },
                        { label: "Delete with hosts", destructive: true, onSelect: () => void removeGroup(row.group, true) },
                      ]}
                    />
                  </>
                ) : (
                  <>
                    <Server size={14} className="ml-3.5 shrink-0 text-subtle" aria-hidden />
                    <span className="min-w-0 flex-1 truncate" title={`${row.host.username}@${row.host.address}:${row.host.port}`}>
                      {name}
                    </span>
                    {row.host.tags[0] && (
                      <span className="max-w-16 truncate rounded-control bg-raised px-1 text-meta text-muted" title={row.host.tags.join(", ")}>
                        {row.host.tags[0]}
                      </span>
                    )}
                    <ActionMenu
                      label={`Actions for ${name}`}
                      className="opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus:opacity-100 data-[state=open]:opacity-100"
                      items={[
                        { label: "Connect", onSelect: () => connect(row.host) },
                        { label: "Browse files", onSelect: () => useUi.setState({ view: "sftp", filesHost: row.host.id }) },
                        ...(row.host.session_mode === "tmux"
                          ? [{ label: "tmux sessions…", onSelect: () => setEditing({ type: "tmux", host: row.host }) }]
                          : []),
                        { label: "Edit", onSelect: () => setEditing({ type: "host", host: row.host }) },
                        { label: "Duplicate", onSelect: () => void report(ipc.hosts.duplicate(row.host.id)) },
                        { label: "Move up", onSelect: () => move(row.host, -1) },
                        { label: "Move down", onSelect: () => move(row.host, 1) },
                        { label: "Delete", destructive: true, onSelect: () => void removeHost(row.host) },
                      ]}
                    />
                  </>
                )}
              </div>
            );
          })}
        </div>
      )}
      {editing?.type === "host" && (
        <HostDialog host={editing.host} groupId={editing.groupId} onClose={() => setEditing(null)} />
      )}
      {editing?.type === "import" && <ImportDialog onClose={() => setEditing(null)} />}
      {editing?.type === "tmux" && <TmuxDialog host={editing.host} onClose={() => setEditing(null)} />}
      {editing?.type === "group" && <GroupDialog group={editing.group} onClose={() => setEditing(null)} />}
    </>
  );
}
