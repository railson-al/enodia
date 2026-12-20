import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Tooltip } from "radix-ui";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { HostKeyReview } from "@/features/terminal/HostKeyReview";
import { useDialogs } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { TREE, useUi } from "@/stores/ui";
import { useWorkspace } from "@/stores/workspace";
import { fail, mockBackend, UNLOCKED } from "@/test/backend";
import type { Host } from "@/types";
import { App } from "./App";
import { resolveTheme } from "./theme";

beforeEach(() => {
  for (const store of [useUi, useLibrary, useWorkspace, useDialogs]) {
    (store.setState as (state: unknown, replace: true) => void)(store.getInitialState(), true);
  }
});
afterEach(cleanup);

const HOST: Host = {
  id: "h1", name: "Production", address: "prod.example", port: 22, username: "deploy", identity_id: null,
  group_id: null, tags: [], notes: "", session_mode: "direct", icon: null, color: null, sort_order: 0, environment: "none",
};

const showTerminal = async () => userEvent.click(await screen.findByRole("button", { name: "Terminal" }));

test("first run requires a matching master password without a key store", async () => {
  const calls = mockBackend({ vault_status: { ...UNLOCKED, state: "uninitialized", has_password: false } });
  render(<App />);
  const start = await screen.findByRole<HTMLButtonElement>("button", { name: "Start in local mode" });
  expect(start.disabled).toBe(true);
  await userEvent.type(screen.getByLabelText("Master password"), "correct horse");
  expect(start.disabled).toBe(true);
  await userEvent.type(screen.getByLabelText("Repeat master password"), "correct horse");
  await userEvent.click(start);
  expect(calls).toHaveBeenCalledWith("vault_create", { password: "correct horse", keychain: false });
});

test("a locked vault shows no library data and reports a wrong password", async () => {
  mockBackend({
    vault_status: { ...UNLOCKED, state: "locked" },
    vault_unlock: fail({ code: "wrong_password", message: "The password is incorrect." }),
  });
  render(<App />);
  await userEvent.type(await screen.findByLabelText("Master password"), "nope{Enter}");
  expect((await screen.findByRole("alert")).textContent).toBe("The password is incorrect.");
  expect(screen.queryByRole("tree")).toBeNull();
});

test("a host is created from the keyboard", async () => {
  const calls = mockBackend();
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Add host" }));
  await userEvent.type(screen.getByLabelText("Address"), "db.example");
  await userEvent.type(screen.getByLabelText("Username"), "admin");
  await userEvent.clear(screen.getByLabelText("Port"));
  await userEvent.type(screen.getByLabelText("Port"), "70000");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save" }).disabled).toBe(true);
  await userEvent.clear(screen.getByLabelText("Port"));
  await userEvent.type(screen.getByLabelText("Port"), "2222{Enter}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(calls).toHaveBeenCalledWith("host_save", {
    host: expect.objectContaining({ address: "db.example", port: 2222, username: "admin" }) as unknown,
  });
});

test("a host signs in with a key created on the spot", async () => {
  const key = {
    id: "k1", name: "db.example", kind: "key", algorithm: "ssh-ed25519", fingerprint: "SHA256:abc", public_key: "ssh-ed25519 AAAA", host_count: 0,
  };
  const password = { ...key, id: "p1", name: "shared", kind: "password", algorithm: null, fingerprint: null, public_key: null };
  const identities = [password];
  const calls = mockBackend({
    identity_list: () => [...identities],
    identity_generate: () => {
      identities.push(key as never);
      return key;
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Add host" }));
  await userEvent.type(screen.getByLabelText("Address"), "db.example");
  await userEvent.type(screen.getByLabelText("Username"), "admin");
  expect(screen.getByRole("combobox", { name: "Password" }).textContent).toBe("Ask when connecting");
  await userEvent.click(screen.getByRole("radio", { name: "SSH key" }));
  expect(screen.getByRole("combobox", { name: "Key" }).textContent).toBe("No keys yet");
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save" });
  expect(save.disabled).toBe(true);

  await userEvent.click(screen.getByRole("button", { name: "New key" }));
  const dialog = within(await screen.findByRole("dialog", { name: "New key" }));
  expect(dialog.getByLabelText<HTMLInputElement>("Identity name").value).toBe("db.example");
  await userEvent.click(dialog.getByRole("button", { name: "Generate key" }));
  await waitFor(() => expect(screen.getByRole("combobox", { name: "Key" }).textContent).toBe("db.example"));
  expect(calls).not.toHaveBeenCalledWith("host_save", expect.anything());

  // Going back to the password keeps the key for later, but does not save it.
  await userEvent.click(screen.getByRole("radio", { name: "Password" }));
  expect(screen.getByRole("combobox", { name: "Password" }).textContent).toBe("Ask when connecting");
  await userEvent.click(screen.getByRole("radio", { name: "SSH key" }));
  await userEvent.click(save);
  expect(calls).toHaveBeenCalledWith("host_save", { host: expect.objectContaining({ identity_id: "k1" }) as unknown });
});

test("deleting a host asks first and focuses Cancel", async () => {
  const calls = mockBackend({ host_list: [HOST] });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Actions for Production" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: "Delete" }));
  const dialog = await screen.findByRole("alertdialog");
  expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Cancel" }));
  await userEvent.keyboard("{Enter}");
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(calls).not.toHaveBeenCalledWith("host_delete", expect.anything());
});

test("right click on a host opens its actions", async () => {
  mockBackend({ host_list: [HOST] });
  render(<App />);
  await showTerminal();
  const row = await screen.findByRole("treeitem", { name: "Production" });
  await userEvent.pointer({ keys: "[MouseRight]", target: row });
  const menu = await screen.findByRole("menu");
  const labels = within(menu).getAllByRole("menuitem").map((item) => item.textContent);
  expect(labels).toEqual([
    "Connect", "Browse files", "Show monitor", "Edit", "Change icon…", "Duplicate", "Copy SSH command", "Move up", "Move down", "Delete",
  ]);
  await userEvent.click(within(menu).getByRole("menuitem", { name: "Edit" }));
  expect(await screen.findByRole("dialog", { name: "Edit host" })).toBeTruthy();
});

test("a host gets its own icon and color", async () => {
  const calls = mockBackend({ host_list: [HOST] });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Actions for Production" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: "Change icon…" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Icon for Production" }));
  expect(dialog.getByRole("radio", { name: "Server" }).getAttribute("aria-checked")).toBe("true");
  // Only one choice across icons and logos, and a logo brings its own color.
  await userEvent.click(dialog.getByRole("radio", { name: "PostgreSQL" }));
  expect(dialog.getByRole("radio", { name: "Server" }).getAttribute("aria-checked")).toBe("false");
  expect(dialog.getByRole("radio", { name: "Default color" }).getAttribute("aria-checked")).toBe("true");
  await userEvent.click(dialog.getByRole("radio", { name: "Docker" }));
  await userEvent.click(dialog.getByRole("radio", { name: "Red" }));
  await userEvent.click(dialog.getByRole("button", { name: "Save" }));
  expect(calls).toHaveBeenCalledWith("host_save", { host: { ...HOST, icon: "logo-docker", color: "red" } });
});

test("a host is dragged into a group", async () => {
  const group = { id: "g1", name: "Servers", parent_id: null, sort_order: 0 };
  const calls = mockBackend({ host_list: [HOST], group_list: [group] });
  render(<App />);
  await showTerminal();
  const row = await screen.findByRole("treeitem", { name: "Production" });
  const target = screen.getByRole("treeitem", { name: "Servers" });
  const dataTransfer = { setData: vi.fn() };
  fireEvent.dragOver(target, { dataTransfer });
  fireEvent.drop(target, { dataTransfer });
  expect(calls).not.toHaveBeenCalledWith("host_arrange", expect.anything());
  fireEvent.dragStart(row, { dataTransfer });
  fireEvent.dragOver(target, { dataTransfer });
  fireEvent.drop(target, { dataTransfer });
  expect(calls).toHaveBeenCalledWith("host_arrange", { groupId: "g1", ordered: [HOST.id] });
});

test("tabs are renamed and closed from their menu", async () => {
  mockBackend({ host_list: [HOST] });
  useWorkspace.setState({ tabs: [], activeTab: null });
  render(<App />);
  await showTerminal();
  await screen.findByRole("treeitem", { name: "Production" });
  act(() => {
    const tab = (id: string) => ({
      id, title: id, root: { type: "leaf" as const, id: `pane-${id}`, source: { type: "local" as const }, autoConnect: false }, activePane: `pane-${id}`,
    });
    useWorkspace.setState({ tabs: [tab("one"), tab("two"), tab("three")], activeTab: "one" });
  });
  const choose = async (tab: string, item: string) => {
    await userEvent.pointer({ keys: "[MouseRight]", target: screen.getByRole("tab", { name: new RegExp(tab) }) });
    await userEvent.click(await screen.findByRole("menuitem", { name: item }));
  };
  await choose("two", "Rename");
  const field = await screen.findByRole("textbox", { name: "Tab name" });
  await waitFor(() => expect(document.activeElement).toBe(field));
  await userEvent.keyboard("renamed{Enter}");
  expect(screen.getByRole("tab", { name: /renamed/ })).toBeTruthy();
  await choose("renamed", "Close others");
  await waitFor(() => expect(useWorkspace.getState().tabs.map((tab) => tab.title)).toEqual(["renamed"]));
  await userEvent.pointer({ keys: "[MouseRight]", target: screen.getByText("Local terminal") });
  const paste = await screen.findByRole("menuitem", { name: "Paste" });
  expect(paste.hasAttribute("data-disabled")).toBe(true);
  await userEvent.click(screen.getByRole("menuitem", { name: "Split right" }));
  expect(await screen.findAllByText("Local terminal")).toHaveLength(2);
  act(() => useWorkspace.setState({ tabs: [], activeTab: null }));
});

test("tabs sit next to the window controls, which stay usable behind a dialog", async () => {
  const calls = mockBackend({
    host_list: [HOST],
    window_chrome: { platform: "linux", left: ["close", "minimize"], right: ["maximize"], rounded: true },
  });
  render(<App />);
  await showTerminal();
  await screen.findByRole("treeitem", { name: "Production" });
  const bar = within(screen.getAllByRole("banner")[0]!);
  await userEvent.click(await screen.findByRole("button", { name: "Minimize" }));
  expect(calls).toHaveBeenCalledWith("plugin:window|minimize", expect.anything());
  expect(bar.getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual([
    "Hide host list", "New local terminal", "Toggle panel", "Workspaces", "Maximize",
  ]);
  expect(document.documentElement.hasAttribute("data-rounded")).toBe(true);

  // The window stays movable and closable behind a dialog, without closing it.
  await userEvent.click(screen.getAllByRole("button", { name: "New host" })[0]!);
  const behind = screen.getByRole("button", { name: "Minimize", hidden: true });
  // Its style allows the click; jsdom loads no stylesheet.
  await userEvent.setup({ pointerEventsCheck: 0 }).click(behind);
  expect(screen.getByRole("dialog", { name: "New host" })).toBeTruthy();

  await userEvent.click(screen.getByRole("button", { name: "Close" }));
  await userEvent.click(bar.getByRole("button", { name: "Hide host list" }));
  expect(screen.queryByRole("tree")).toBeNull();
});

test("a changed host key cannot be accepted without an explicit check", async () => {
  const calls = mockBackend();
  const trusted = vi.fn(() => Promise.resolve());
  const details = {
    address: "prod.example", port: 22, algorithm: "ssh-ed25519", fingerprint: "SHA256:new",
    public_key: "key", previous_fingerprint: "SHA256:old",
  };
  render(
    <Tooltip.Provider>
      <HostKeyReview details={details} onTrusted={trusted} onCancel={() => {}} />
    </Tooltip.Provider>,
  );
  expect(screen.getByText("SHA256:old")).toBeTruthy();
  const replace = screen.getByRole<HTMLButtonElement>("button", { name: "Replace trusted key" });
  expect(replace.disabled).toBe(true);
  await userEvent.click(screen.getByRole("checkbox"));
  await userEvent.click(replace);
  expect(calls).toHaveBeenCalledWith("known_host_trust", { details });
  expect(trusted).toHaveBeenCalledOnce();
});

test("the host list resizes from the keyboard and the navigation shrinks to icons", async () => {
  mockBackend();
  render(<App />);
  await showTerminal();
  const handle = await screen.findByRole("separator", { name: "Resize host list" });
  handle.focus();
  await userEvent.keyboard("{ArrowRight}");
  expect(useUi.getState().treeWidth).toBe(TREE.initial + 16);
  await userEvent.keyboard("{ArrowRight>20/}");
  expect(useUi.getState().treeWidth).toBe(TREE.max);
  expect(screen.getByText("Enodia")).toBeTruthy();
  act(() => useUi.getState().toggleNav());
  expect(screen.queryByText("Enodia")).toBeNull();
  expect(screen.getByRole("button", { name: "Hosts" })).toBeTruthy();
});

test("system theme resolves from the OS preference", () => {
  const matchMedia = vi.spyOn(window, "matchMedia");
  matchMedia.mockReturnValue({ matches: false } as MediaQueryList);
  expect(resolveTheme("light")).toBe("light");
  expect(resolveTheme("system")).toBe("dark");
  matchMedia.mockReturnValue({ matches: true } as MediaQueryList);
  expect(resolveTheme("system")).toBe("light");
  matchMedia.mockRestore();
});
