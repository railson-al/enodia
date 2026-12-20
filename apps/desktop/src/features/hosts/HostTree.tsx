import { IconChevronRight, IconPlus, IconServer2 } from "@tabler/icons-react";
import { useMemo, useRef, useState, type KeyboardEvent } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { SearchInput } from "@/components/shared/SearchInput";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ActionMenu, ContextActions } from "@/components/ui/Menu";
import { useLibrary } from "@/stores/library";
import { activeLeaf, useConnectedHosts, useWorkspace } from "@/stores/workspace";
import { connectHost, destination, openHost } from "./actions";
import { CustomIcon } from "./Appearance";
import { ConnectedDot, EnvironmentLabel } from "./HostsPage";
import { buildRows, type Row } from "./tree";
import { useHostActions } from "./useHostActions";
import { useHostDrag } from "./useHostDrag";

const rowId = (row: Row) => (row.type === "host" ? row.host.id : row.group.id);

/** Hosts by group next to the terminals. */
export function HostTree() {
  const { hosts, groups, loading } = useLibrary();
  const connected = useConnectedHosts();
  const shown = useWorkspace((s) => {
    const source = activeLeaf(s)?.source;
    return source?.type === "host" ? source.host_id : null;
  });
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [current, setCurrent] = useState<string | null>(null);
  const { edit, hostMenu, groupMenu, dialogs } = useHostActions();
  const drag = useHostDrag();
  const list = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => buildRows(groups, hosts, query, collapsed), [groups, hosts, query, collapsed]);
  // Follows the row itself, so moving a host keeps it selected.
  const cursor = Math.max(0, rows.findIndex((row) => rowId(row) === current));

  const toggle = (id: string) =>
    setCollapsed((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });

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
    else if (row?.type === "host" && event.key === "Enter") openHost(row.host);
    else if (row?.type === "group" && (event.key === "Enter" || event.key === (row.open ? "ArrowLeft" : "ArrowRight"))) toggle(row.group.id);
    else return;
    event.preventDefault();
  };

  return (
    <>
      <div className="flex items-center gap-1.5 p-2">
        <div className="min-w-0 flex-1">
          <SearchInput label="Filter hosts" value={query} onChange={setQuery} />
        </div>
        <IconButton label="New host" onClick={() => edit({ type: "host" })}>
          <IconPlus size={18} aria-hidden />
        </IconButton>
      </div>
      {rows.length === 0 && !loading ? (
        <EmptyState icon={IconServer2} title={query ? "No matching hosts" : "No hosts yet"}>
          {!query && <Button size="md" onClick={() => edit({ type: "host" })}>Add host</Button>}
        </EmptyState>
      ) : (
        <div
          ref={list}
          role="tree"
          aria-label="Hosts"
          tabIndex={-1}
          onKeyDown={onKeyDown}
          {...drag.listProps}
          // The space below the rows is where a host leaves its group.
          className={cn("flex min-h-0 flex-1 flex-col gap-px overflow-y-auto px-2 pb-8", drag.onList && "shadow-[inset_0_0_0_1px_var(--accent)]")}
        >
          {rows.map((row, index) => {
            const name = row.type === "host" ? row.host.name : row.group.name;
            const items = row.type === "host" ? hostMenu(row.host) : groupMenu(row.group);
            return (
              <ContextActions key={rowId(row)} items={items}>
                <div
                  {...(row.type === "host" ? drag.hostProps(row.host) : drag.groupProps(row.group))}
                  role="treeitem"
                  aria-level={row.depth + 1}
                  aria-label={name}
                  aria-description={row.type === "host" && connected.has(row.host.id) ? "Connected" : undefined}
                  aria-expanded={row.type === "group" ? row.open : undefined}
                  aria-selected={index === cursor}
                  tabIndex={index === cursor ? 0 : -1}
                  data-index={index}
                  title={row.type === "host" ? destination(row.host) : undefined}
                  onFocus={() => setCurrent(rowId(row))}
                  onClick={() => (row.type === "group" ? toggle(row.group.id) : setCurrent(row.host.id))}
                  onContextMenu={() => setCurrent(rowId(row))}
                  onDoubleClick={() => row.type === "host" && connectHost(row.host)}
                  onKeyDown={() => {}}
                  style={{ paddingLeft: 6 + row.depth * 16 }}
                  className={cn(
                    "group flex h-8 shrink-0 cursor-pointer items-center gap-2 rounded-row pr-1 text-label transition-colors duration-150 hover:bg-hover",
                    rowId(row) === shown ? "bg-selected font-medium" : rowId(row) === current && "bg-hover",
                    rowId(row) === drag.dragging && "opacity-50",
                    row.type === "group" && drag.onGroup(row.group.id) && "bg-selected shadow-[inset_0_0_0_1px_var(--accent)]",
                    row.type === "host" && drag.hostMark(row.host.id),
                  )}
                >
                  {row.type === "group" ? (
                    <IconChevronRight size={14} className={cn("shrink-0 text-muted transition-transform duration-150", row.open && "rotate-90")} aria-hidden />
                  ) : (
                    <span className="flex w-3.5 shrink-0 justify-center"><ConnectedDot on={connected.has(row.host.id)} /></span>
                  )}
                  {row.type === "host" && <CustomIcon host={row.host} />}
                  <span className="min-w-0 flex-1 truncate">{name}</span>
                  <span className="max-w-20 truncate text-meta text-muted group-focus-within:hidden group-hover:hidden">
                    {row.type === "group" ? row.count : row.host.environment === "none" ? row.host.tags[0] : <EnvironmentLabel host={row.host} />}
                  </span>
                  <ActionMenu
                    label={`Actions for ${name}`}
                    size="sm"
                    className="not-group-focus-within:not-group-hover:not-data-[state=open]:sr-only"
                    items={items}
                  />
                </div>
              </ContextActions>
            );
          })}
        </div>
      )}
      {dialogs}
    </>
  );
}
