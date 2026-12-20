import type { Group, Host } from "@/types";

export type Row =
  | { type: "group"; group: Group; depth: number; open: boolean; count: number }
  | { type: "host"; host: Host; depth: number };

export function matches(host: Host, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const text = [host.name, host.address, host.username, ...host.tags].join("\n").toLowerCase();
  return words.every((word) => text.includes(word));
}

/** Flattens the group tree to visible rows. Searching opens every group. */
export function buildRows(groups: Group[], hosts: Host[], query: string, collapsed: ReadonlySet<string>): Row[] {
  const searching = query.trim() !== "";
  const visible = searching ? hosts.filter((host) => matches(host, query)) : hosts;
  const known = new Set(groups.map((group) => group.id));
  const countIn = (id: string): number =>
    visible.filter((host) => host.group_id === id).length +
    groups.filter((group) => group.parent_id === id).reduce((sum, group) => sum + countIn(group.id), 0);

  const level = (parent: string | null, depth: number): Row[] => {
    const rows: Row[] = [];
    for (const group of groups.filter((g) => g.parent_id === parent)) {
      const count = countIn(group.id);
      if (searching && count === 0) continue;
      const open = searching || !collapsed.has(group.id);
      rows.push({ type: "group", group, depth, open, count });
      if (open) rows.push(...level(group.id, depth + 1));
    }
    for (const host of visible) {
      const group = host.group_id && known.has(host.group_id) ? host.group_id : null;
      if (group === parent) rows.push({ type: "host", host, depth });
    }
    return rows;
  };
  return level(null, 0);
}

export interface GroupSection {
  /** Null holds the hosts outside every group. */
  group: Group | null;
  /** Names of the groups around it, outermost first. */
  parents: string[];
  hosts: Host[];
}

/**
 * The same order as the tree, one section per group. Groups that only hold
 * other groups are left out, and so are empty ones while searching.
 */
export function buildSections(groups: Group[], hosts: Host[], query: string): GroupSection[] {
  const sections: GroupSection[] = [];
  const parents: string[] = [];
  const rows = buildRows(groups, hosts, query, new Set());
  rows.forEach((row, index) => {
    if (row.type === "host") return;
    parents.splice(row.depth);
    const inside: Host[] = [];
    for (const next of rows.slice(index + 1)) {
      if (next.depth <= row.depth) break;
      if (next.type === "host" && next.depth === row.depth + 1) inside.push(next.host);
    }
    const holdsGroups = groups.some((group) => group.parent_id === row.group.id);
    if (inside.length > 0 || !holdsGroups) sections.push({ group: row.group, parents: [...parents], hosts: inside });
    parents.push(row.group.name);
  });
  const outside = rows.flatMap((row) => (row.type === "host" && row.depth === 0 ? [row.host] : []));
  if (outside.length > 0) sections.push({ group: null, parents: [], hosts: outside });
  return sections;
}

/** "Outer / Inner", for lists that do not show the tree. */
export function groupPath(groups: Group[], id: string): string {
  const names: string[] = [];
  for (let group = groups.find((g) => g.id === id); group && names.length <= groups.length; ) {
    names.unshift(group.name);
    const parent: string | null = group.parent_id;
    group = groups.find((g) => g.id === parent);
  }
  return names.join(" / ");
}

/** Groups that `id` can move into without creating a cycle. */
export function validParents(groups: Group[], id: string | null): Group[] {
  const inside = (group: Group): boolean => {
    for (let current: Group | undefined = group, steps = 0; current && steps <= groups.length; steps++) {
      if (current.id === id) return true;
      const parent: string | null = current.parent_id;
      current = groups.find((g) => g.id === parent);
    }
    return false;
  };
  return id ? groups.filter((group) => !inside(group)) : groups;
}

/** Where a host goes: into a group, at the end or next to another host. */
export interface Place {
  group: string | null;
  beside?: { host: string; after: boolean };
}

/** The group's hosts in their new order, or null when nothing changes. */
export function arrangement(groups: Group[], hosts: Host[], id: string, { group, beside }: Place): string[] | null {
  const known = new Set(groups.map((g) => g.id));
  const groupOf = (host: Host) => (host.group_id && known.has(host.group_id) ? host.group_id : null);
  const current = hosts.filter((host) => groupOf(host) === group).map((host) => host.id);
  const next = current.filter((other) => other !== id);
  const at = beside ? next.indexOf(beside.host) : -1;
  if (beside && at < 0) return null;
  next.splice(beside ? at + Number(beside.after) : next.length, 0, id);
  return next.join() === current.join() ? null : next;
}
