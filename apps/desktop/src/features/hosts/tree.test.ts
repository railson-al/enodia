import { expect, test } from "vitest";
import type { Group, Host } from "@/types";
import { buildRows, matches, validParents } from "./tree";

const group = (id: string, parent_id: string | null = null): Group => ({ id, name: id, parent_id, sort_order: 0 });
const host = (id: string, group_id: string | null, tags: string[] = []): Host => ({
  id, name: id, address: `${id}.example`, port: 22, username: "root", identity_id: null,
  group_id, tags, notes: "", session_mode: "direct", sort_order: 0,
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
