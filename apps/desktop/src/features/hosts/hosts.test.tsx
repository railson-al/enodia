import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test } from "vitest";
import { App } from "@/app/App";
import { useDialogs } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useUi } from "@/stores/ui";
import { leaves, useWorkspace } from "@/stores/workspace";
import { fail, mockBackend } from "@/test/backend";
import type { Host } from "@/types";
import { destination, formatAgo, parseDestination, sshCommand } from "./actions";

const HOST: Host = {
  id: "h1", name: "db", address: "db.example", port: 22, username: "root", identity_id: null, group_id: null, tags: [],
  notes: "", session_mode: "direct", environment: "production", icon: null, color: null, sort_order: 0,
};

beforeEach(() => {
  for (const store of [useUi, useLibrary, useWorkspace, useDialogs]) {
    (store.setState as (state: unknown, replace: true) => void)(store.getInitialState(), true);
  }
});
afterEach(cleanup);

test("an address is read with its port, and nothing else is taken for one", () => {
  expect(parseDestination(" root@db.example ")).toEqual({ username: "root", address: "db.example", port: 22 });
  expect(parseDestination("root@db.example:2222")?.port).toBe(2222);
  expect(parseDestination("root@::1")).toEqual({ username: "root", address: "::1", port: 22 });
  expect(parseDestination("root@[fe80::1]:2222")).toEqual({ username: "root", address: "fe80::1", port: 2222 });
  for (const text of ["", "db.example", "root@", "@db", "a b@db", "root@db:0", "root@db:70000", "root@db; rm"]) {
    expect(parseDestination(text)).toBeNull();
  }
});

test("a copied command cannot smuggle options or shell syntax", () => {
  const command = (username: string, address: string, port = 22) => sshCommand({ username, address, port });
  expect(command("root", "db.example")).toBe("ssh root@db.example");
  expect(command("root", "db.example", 2222)).toBe("ssh -p 2222 root@db.example");
  expect(command("-oProxyCommand=x", "db")).toBe("ssh -- '-oProxyCommand=x@db'");
  expect(command("a;id", "db")).toBe("ssh 'a;id@db'");
  expect(command("it's", "db")).toBe(`ssh 'it'\\''s@db'`);
  expect(destination({ username: "root", address: "::1", port: 2222 })).toBe("root@[::1]:2222");
});

test("the last connection is told by day", () => {
  const now = new Date(2026, 5, 15, 9, 0);
  const at = (...date: [number, number, number, number]) => formatAgo(new Date(...date, 0).getTime() / 1000, now);
  expect(at(2026, 5, 15, 8)).toMatch(/^Today, /);
  expect(at(2026, 5, 14, 23)).toMatch(/^Yesterday, /);
  expect(at(2026, 5, 12, 23)).toBe("3 days ago");
  expect(at(2026, 4, 25, 8)).toBe("3 weeks ago");
});

test("an address connects without saving the host, and a saved one is reused", async () => {
  const unsaved = { ...HOST, id: "u1", name: "new.example", address: "new.example", environment: "none" };
  const calls = mockBackend({ host_list: [HOST], host_unsaved: unsaved, session_open: fail({ code: "unreachable" }) });
  render(<App />);
  const search = await screen.findByRole("searchbox", { name: "Search or connect" });
  await userEvent.type(search, "root@new.example{Enter}");
  await waitFor(() => expect(useUi.getState().view).toBe("terminal"));
  expect(calls).toHaveBeenCalledWith("host_unsaved", { username: "root", address: "new.example", port: 22 });
  expect(calls).not.toHaveBeenCalledWith("host_save", expect.anything());
  expect(useWorkspace.getState().tabs.flatMap((tab) => leaves(tab.root)).map((pane) => pane.source)).toEqual([
    { type: "host", host_id: "u1" },
  ]);

  await userEvent.click(screen.getByRole("button", { name: "Hosts" }));
  await userEvent.type(await screen.findByRole("searchbox", { name: "Search or connect" }), "root@db.example{Enter}");
  await waitFor(() => expect(useWorkspace.getState().tabs).toHaveLength(2));
  expect(calls.mock.calls.filter(([command]) => command === "host_unsaved")).toHaveLength(1);
});

test("a connection test reports without saving and is forgotten after an edit", async () => {
  const calls = mockBackend({ host_list: [HOST], host_test: 42 });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Actions for db" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: "Edit" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Edit host" }));
  await userEvent.click(dialog.getByRole("button", { name: "Test connection" }));
  expect(await dialog.findByText("Connected in 42 ms.")).toBeTruthy();
  expect(calls).not.toHaveBeenCalledWith("host_save", expect.anything());
  await userEvent.type(dialog.getByLabelText("Address"), "x");
  expect(dialog.queryByText("Connected in 42 ms.")).toBeNull();
});

test("a connected host opens its terminal instead of a second one", async () => {
  mockBackend({ host_list: [HOST] });
  render(<App />);
  await screen.findByRole("button", { name: "Connect to db" });
  act(() => {
    const pane = { type: "leaf" as const, id: "p1", source: { type: "host" as const, host_id: "h1" }, autoConnect: false };
    useWorkspace.setState({
      tabs: [{ id: "t1", title: "db", root: pane, activePane: "p1" }], activeTab: "t1",
      sessions: { p1: "s1" }, states: { s1: { status: "connected" } },
    });
  });
  await userEvent.click(screen.getByRole("button", { name: "Open db" }));
  expect(useUi.getState().view).toBe("terminal");
  expect(useWorkspace.getState().tabs).toHaveLength(1);
});
