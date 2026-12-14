import {
  IconChevronDown, IconChevronRight, IconFileDownload, IconFolder, IconFolderPlus, IconPlus, IconServer2,
  IconTerminal2,
} from "@tabler/icons-react";
import { useMemo, useRef, useState, type DragEvent, type KeyboardEvent } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { SearchInput, SidebarHeader } from "@/components/shared/SidebarHeader";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ActionMenu, ContextActions, type MenuItem } from "@/components/ui/Menu";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useUi } from "@/stores/ui";
import { useWorkspace } from "@/stores/workspace";
import type { Group, Host } from "@/types";
import { AppearanceDialog, HostIcon } from "./Appearance";
import { GroupDialog } from "./GroupDialog";
import { HostDialog } from "./HostDialog";
import { ImportDialog } from "./ImportDialog";
import { TmuxDialog } from "./TmuxDialog";
import { arrangement, buildRows, type Place, type Row } from "./tree";

type Editing =
  | { type: "host"; host?: Host; groupId?: string }
  | { type: "group"; group?: Group }
  | { type: "import" }
  | { type: "tmux"; host: Host }
  | { type: "appearance"; host: Host }
  | null;

export const HOST_SEARCH_LABEL = "Search hosts";

const rowId = (row: Row) => (row.type === "host" ? row.host.id : row.group.id);

const report = (work: Promise<unknown>) => work.catch((error: unknown) => notify(toError(error).message, "error"));

export function HostsSidebar() {
  const { hosts, groups, loading } = useLibrary();
  const openTab = useWorkspace((s) => s.openTab);
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [current, setCurrent] = useState<string | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [drop, setDrop] = useState<Place | null>(null);
  const [editing, setEditing] = useState<Editing>(null);
  const list = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => buildRows(groups, hosts, query, collapsed), [groups, hosts, query, collapsed]);
  // Follows the row itself, so moving a host keeps it selected.
  const cursor = Math.max(0, rows.findIndex((row) => rowId(row) === current));

  const connect = (host: Host) => openTab(host.name, { type: "host", host_id: host.id });
  const toggle = (id: string) =>
    setCollapsed((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  const activate = (row: Row) => (row.type === "host" ? connect(row.host) : toggle(row.group.id));

  const place = (id: string, target: Place) => {
    const ordered = arrangement(groups, hosts, id, target);
    if (ordered) void report(ipc.hosts.arrange(target.group, ordered));
  };

  const groupOf = (host: Host) => groups.find((group) => group.id === host.group_id)?.id ?? null;

  const move = (host: Host, step: 1 | -1) => {
    const group = groupOf(host);
    const siblings = hosts.filter((h) => groupOf(h) === group);
    const other = siblings[siblings.indexOf(host) + step];
    if (other) place(host.id, { group, beside: { host: other.id, after: step === 1 } });
  };

  const onDragStart = (event: DragEvent, host: Host) => {
    // A private type, so text fields and the terminal do not accept it.
    event.dataTransfer.setData("application/x-enodia-host", host.id);
    event.dataTransfer.effectAllowed = "move";
    setDragging(host.id);
  };

  const placeAt = (event: DragEvent, row: Row): Place => {
    if (row.type === "group") return { group: row.group.id };
    const box = event.currentTarget.getBoundingClientRect();
    return { group: groupOf(row.host), beside: { host: row.host.id, after: event.clientY > box.top + box.height / 2 } };
  };

  const onDragOver = (event: DragEvent, target: Place) => {
    if (!dragging) return;
    event.preventDefault();
    event.stopPropagation();
    event.dataTransfer.dropEffect = "move";
    // Fires many times a second; render only when there is something to show or change.
    const next = arrangement(groups, hosts, dragging, target) ? target : null;
    if (JSON.stringify(next) !== JSON.stringify(drop)) setDrop(next);
  };

  const endDrag = () => {
    setDragging(null);
    setDrop(null);
  };

  const onDrop = (event: DragEvent) => {
    if (!dragging) return;
    event.preventDefault();
    if (drop) place(dragging, drop);
    endDrag();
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

  const groupMenu = (group: Group): MenuItem[] => [
    { label: "Add host here", onSelect: () => setEditing({ type: "host", groupId: group.id }) },
    { label: "Edit", onSelect: () => setEditing({ type: "group", group }) },
    { label: "Delete group", destructive: true, onSelect: () => void removeGroup(group, false) },
    { label: "Delete with hosts", destructive: true, onSelect: () => void removeGroup(group, true) },
  ];

  const hostMenu = (host: Host): MenuItem[] => [
    { label: "Connect", onSelect: () => connect(host) },
    { label: "Browse files", onSelect: () => useUi.setState({ view: "sftp", filesHost: host.id }) },
    ...(host.session_mode === "tmux"
      ? [{ label: "tmux sessions…", onSelect: () => setEditing({ type: "tmux", host }) }]
      : []),
    { label: "Edit", onSelect: () => setEditing({ type: "host", host }) },
    { label: "Change icon…", onSelect: () => setEditing({ type: "appearance", host }) },
    { label: "Duplicate", onSelect: () => void report(ipc.hosts.duplicate(host.id)) },
    { label: "Move up", onSelect: () => move(host, -1) },
    { label: "Move down", onSelect: () => move(host, 1) },
    { label: "Delete", destructive: true, onSelect: () => void removeHost(host) },
  ];

  const onKeyDown = (event: KeyboardEvent) => {
    const row = rows[cursor];
    const focus = (index: number) => {
      const next = Math.max(0, Math.min(rows.length - 1, index));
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
          <IconTerminal2 size={16} aria-hidden />
        </IconButton>
        <IconButton label="Import SSH config" onClick={() => setEditing({ type: "import" })}>
          <IconFileDownload size={16} aria-hidden />
        </IconButton>
        <IconButton label="New group" onClick={() => setEditing({ type: "group" })}>
          <IconFolderPlus size={16} aria-hidden />
        </IconButton>
        <IconButton label="New host" onClick={() => setEditing({ type: "host" })}>
          <IconPlus size={16} aria-hidden />
        </IconButton>
      </SidebarHeader>
      <SearchInput label={HOST_SEARCH_LABEL} value={query} onChange={setQuery} />
      {rows.length === 0 && !loading ? (
        query ? (
          <EmptyState icon={IconServer2} title="No matching hosts" />
        ) : (
          <EmptyState icon={IconServer2} title="No hosts yet" description="Add a host or import your SSH config.">
            <Button variant="primary" onClick={() => setEditing({ type: "host" })}>
              Add host
            </Button>
            <Button onClick={() => setEditing({ type: "import" })}>Import</Button>
          </EmptyState>
        )
      ) : (
        <div
          ref={list}
          role="tree"
          aria-label="Hosts"
          tabIndex={-1}
          onKeyDown={onKeyDown}
          // WebKitGTK may send only the enter event before a drop.
          onDragEnter={(event) => onDragOver(event, { group: null })}
          onDragOver={(event) => onDragOver(event, { group: null })}
          onDragLeave={(event) => {
            // Also fires between rows; only leaving the list counts.
            const box = event.currentTarget.getBoundingClientRect();
            const { clientX: x, clientY: y } = event;
            if (x <= box.left || x >= box.right || y <= box.top || y >= box.bottom) setDrop(null);
          }}
          onDrop={onDrop}
          // The space below the rows is where a host leaves its group.
          className={cn("min-h-0 flex-1 overflow-y-auto pb-8", drop && !drop.group && !drop.beside && "shadow-[inset_0_0_0_1px_var(--accent)]")}
        >
          {rows.map((row, index) => {
            const name = row.type === "host" ? row.host.name : row.group.name;
            const items = row.type === "host" ? hostMenu(row.host) : groupMenu(row.group);
            return (
              <ContextActions key={rowId(row)} items={items}>
                <div
                  role="treeitem"
                  aria-level={row.depth + 1}
                  aria-label={name}
                  aria-expanded={row.type === "group" ? row.open : undefined}
                  aria-selected={index === cursor}
                  tabIndex={index === cursor ? 0 : -1}
                  data-index={index}
                  onFocus={() => setCurrent(rowId(row))}
                  onClick={() => (row.type === "group" ? toggle(row.group.id) : setCurrent(row.host.id))}
                  onContextMenu={() => setCurrent(rowId(row))}
                  draggable={row.type === "host"}
                  onDragStart={(event) => row.type === "host" && onDragStart(event, row.host)}
                  onDragEnd={endDrag}
                  onDragEnter={(event) => onDragOver(event, placeAt(event, row))}
                  onDragOver={(event) => onDragOver(event, placeAt(event, row))}
                  onDoubleClick={() => row.type === "host" && connect(row.host)}
                  onKeyDown={() => {}}
                  style={{ paddingLeft: 8 + row.depth * 14 }}
                  className={cn(
                    "group flex h-7 items-center gap-1.5 pr-1 text-body",
                    index === cursor ? "bg-selected" : "hover:bg-raised",
                    rowId(row) === dragging && "opacity-50",
                    row.type === "group" && drop?.group === row.group.id && !drop.beside && "bg-selected shadow-[inset_0_0_0_1px_var(--accent)]",
                    row.type === "host" && drop?.beside?.host === row.host.id &&
                      (drop.beside.after ? "shadow-[inset_0_-2px_0_var(--accent)]" : "shadow-[inset_0_2px_0_var(--accent)]"),
                  )}
                >
                  {row.type === "group" ? (
                    <>
                      {row.open ? <IconChevronDown size={14} aria-hidden /> : <IconChevronRight size={14} aria-hidden />}
                      <IconFolder size={14} className="shrink-0 text-subtle" aria-hidden />
                      <span className="min-w-0 flex-1 truncate">{name}</span>
                      <span className="text-meta text-subtle group-focus-within:hidden group-hover:hidden">{row.count}</span>
                      <ActionMenu
                        label={`Actions for ${name}`}
                        className="opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus:opacity-100 data-[state=open]:opacity-100"
                        items={items}
                      />
                    </>
                  ) : (
                    <>
                      <HostIcon host={row.host} className="ml-3" />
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
                        items={items}
                      />
                    </>
                  )}
                </div>
              </ContextActions>
            );
          })}
        </div>
      )}
      {editing?.type === "host" && (
        <HostDialog host={editing.host} groupId={editing.groupId} onClose={() => setEditing(null)} />
      )}
      {editing?.type === "import" && <ImportDialog onClose={() => setEditing(null)} />}
      {editing?.type === "appearance" && <AppearanceDialog host={editing.host} onClose={() => setEditing(null)} />}
      {editing?.type === "tmux" && <TmuxDialog host={editing.host} onClose={() => setEditing(null)} />}
      {editing?.type === "group" && <GroupDialog group={editing.group} onClose={() => setEditing(null)} />}
    </>
  );
}
