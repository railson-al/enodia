import { expect, test } from "vitest";
import type { Group, Host } from "@/types";
import { arrangement, buildRows, buildSections, groupPath, matches, validParents } from "./tree";

const group = (id: string, parent_id: string | null = null): Group => ({ id, name: id, parent_id, sort_order: 0 });
const host = (id: string, group_id: string | null, tags: string[] = []): Host => ({
  id, name: id, address: `${id}.example`, port: 22, username: "root", identity_id: null,
  group_id, tags, notes: "", session_mode: "direct", icon: null, color: null, sort_order: 0, environment: "none",
});
const groups = [group("prod"), group("eu", "prod"), group("empty")];
const hosts = [host("web", "eu", ["nginx"]), host("solo", null), host("orphan", "deleted")];
const names = (rows: ReturnType<typeof buildRows>) =>
  rows.map((row) => `${row.depth}:${row.type === "host" ? row.host.id : row.group.id}`);

test("nests groups, keeps orphans visible and honours collapsed groups", () => {
  expect(names(buildRows(groups, hosts, "", new Set()))).toEqual(
    ["0:prod", "1:eu", "2:web", "0:empty", "0:solo", "0:orphan"]);
  expect(names(buildRows(groups, hosts, "", new Set(["prod"])))).toEqual(["0:prod", "0:empty", "0:solo", "0:orphan"]);
});

test("search opens the matching branch and hides the rest", () => {
  expect(names(buildRows(groups, hosts, "NGINX", new Set(["prod"])))).toEqual(["0:prod", "1:eu", "2:web"]);
  expect(matches(hosts[0]!, "root web")).toBe(true);
  expect(matches(hosts[0]!, "root db")).toBe(false);
});

test("a group cannot move into its own branch", () => {
  expect(validParents(groups, "prod").map((g) => g.id)).toEqual(["empty"]);
  expect(validParents([group("a", "b"), group("b", "a")], "x")).toHaveLength(2);
});

test("a host is placed in a group or next to another host", () => {
  const list = [host("a", null), host("b", null), host("c", null), host("web", "prod"), host("orphan", "deleted")];
  const arrange = (id: string, place: Parameters<typeof arrangement>[3]) => arrangement(groups, list, id, place);
  expect(arrange("a", { group: "prod" })).toEqual(["web", "a"]);
  expect(arrange("a", { group: "prod", beside: { host: "web", after: false } })).toEqual(["a", "web"]);
  // Orphans show at the top level, so they are ordered with it.
  expect(arrange("web", { group: null })).toEqual(["a", "b", "c", "orphan", "web"]);
  expect(arrange("c", { group: null, beside: { host: "a", after: false } })).toEqual(["c", "a", "b", "orphan"]);
  expect(arrange("a", { group: null, beside: { host: "b", after: true } })).toEqual(["b", "a", "c", "orphan"]);
});

test("dropping a host where it already is changes nothing", () => {
  const list = [host("a", null), host("b", null)];
  expect(arrangement(groups, list, "a", { group: null, beside: { host: "a", after: true } })).toBeNull();
  expect(arrangement(groups, list, "a", { group: null, beside: { host: "b", after: false } })).toBeNull();
  expect(arrangement(groups, list, "b", { group: null })).toBeNull();
});

test("sections name the groups around them and skip groups that only hold groups", () => {
  const show = (query: string) =>
    buildSections(groups, hosts, query).map(({ group, parents, hosts: inside }) =>
      [...parents, group?.name ?? "-", inside.map((h) => h.id).join()].join(":"));
  expect(show("")).toEqual(["prod:eu:web", "empty:", "-:solo,orphan"]);
  expect(show("nginx")).toEqual(["prod:eu:web"]);
  expect(groupPath(groups, "eu")).toBe("prod / eu");
  expect(groupPath([group("a", "b"), group("b", "a")], "a")).toContain("a");
});
