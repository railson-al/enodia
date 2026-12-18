import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test } from "vitest";
import { ConfirmDialog } from "@/components/shared/Overlays";
import { HostDialog } from "@/features/hosts/HostDialog";
import { useLibrary } from "@/stores/library";
import { syncLabel, useSync } from "@/stores/sync";
import { mockBackend, UNLOCKED } from "@/test/backend";
import type { Conflict, PeerInfo, SyncOverview } from "@/types";
import { SyncPage } from "./SyncPage";
import { Tooltip } from "radix-ui";

const SERVER = {
  url: "https://enodia.example.com", syncing: false, error: null, last_synced_at: 1, rejected: 0,
  waiting: 0, rewound: false, relay: false, managed_sessions: false,
};
const OVERVIEW: SyncOverview = {
  enabled: true, revoked: false, conflicts: 0, server: SERVER, peers: null,
  devices: [
    { id: "a", name: "Laptop", is_this: true, revoked: false },
    { id: "b", name: "Desktop", is_this: false, revoked: false },
  ],
};

const show = () =>
  render(
    <Tooltip.Provider>
      <SyncPage />
      <ConfirmDialog />
    </Tooltip.Provider>,
  );

beforeEach(() => {
  useLibrary.setState({ vault: UNLOCKED, hosts: [] });
  useSync.setState({ overview: null, conflicts: [], pairing: { step: "idle" } });
});

test("a first device connects with the setup token", async () => {
  const calls = mockBackend();
  show();
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Connect to a new server…" }));
  await user.type(screen.getByLabelText("Server address"), "https://enodia.example.com");
  expect(screen.getByLabelText("Setup token").getAttribute("type")).toBe("password");
  await user.type(screen.getByLabelText("Setup token"), "token");
  await user.type(screen.getByLabelText("Name of this device"), "Laptop");
  await user.click(screen.getByRole("button", { name: "Connect" }));
  expect(calls).toHaveBeenCalledWith("sync_setup", {
    url: "https://enodia.example.com", token: "token", deviceName: "Laptop",
  });
});

test("a new device is accepted only after comparing the numbers", async () => {
  const calls = mockBackend({ sync_overview: OVERVIEW });
  useSync.setState({ pairing: { step: "compare", short_code: "123 456", device: "Phone" } });
  show();
  const dialog = await screen.findByRole("dialog", { name: "Add a device" });
  expect(within(dialog).getByText("123 456")).toBeTruthy();
  await userEvent.click(within(dialog).getByRole("button", { name: "They match, accept" }));
  expect(calls).toHaveBeenCalledWith("pairing_decide", { accept: true });
});

test("adding a device needs the master password", async () => {
  const calls = mockBackend({ sync_overview: OVERVIEW });
  show();
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Add a device…" }));
  const dialog = await screen.findByRole("dialog", { name: "Add a device" });
  const field = within(dialog).getByLabelText("Master password");
  expect(field.getAttribute("type")).toBe("password");
  expect(calls).not.toHaveBeenCalledWith("pairing_invite", expect.anything());
  await user.type(field, "secret");
  await user.click(within(dialog).getByRole("button", { name: "Continue" }));
  expect(calls).toHaveBeenCalledWith("pairing_invite", { password: "secret" });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Add a device" })).toBeNull());
});

test("revoking explains its limits first", async () => {
  const calls = mockBackend({ sync_overview: OVERVIEW });
  show();
  await userEvent.click(await screen.findByRole("button", { name: "Revoke Desktop" }));
  expect(screen.getByText(/already downloaded cannot be erased/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(calls).not.toHaveBeenCalledWith("device_revoke", expect.anything());
  await userEvent.click(screen.getByRole("button", { name: "Revoke Desktop" }));
  await userEvent.click(screen.getByRole("button", { name: "Revoke device" }));
  expect(calls).toHaveBeenCalledWith("device_revoke", { id: "b" });
});

test("both versions of a conflict are compared before one is kept", async () => {
  const conflict: Conflict = {
    id: "h", kind: "known_host", title: "db:22", sensitive: true,
    current: { op_id: null, device: null, deleted: false, fields: [{ label: "Fingerprint", value: "SHA256:old" }] },
    others: [{ op_id: "o", device: "Desktop", deleted: false, fields: [{ label: "Fingerprint", value: "SHA256:new" }] }],
  };
  const calls = mockBackend({ sync_overview: { ...OVERVIEW, conflicts: 1 }, conflict_list: [conflict] });
  show();
  expect(await screen.findByText("SHA256:old")).toBeTruthy();
  expect(screen.getByRole("columnheader", { name: "From Desktop" })).toBeTruthy();
  const keep = screen.getAllByRole("button", { name: "Keep this version" })[1];
  if (!keep) throw new Error("no second version");
  await userEvent.click(keep);
  expect(calls).not.toHaveBeenCalledWith("conflict_resolve", expect.anything());
  await userEvent.click(screen.getByRole("button", { name: "Use this version" }));
  await waitFor(() => expect(calls).toHaveBeenCalledWith("conflict_resolve", { id: "h", keep: "o", seen: ["o"] }));
});

test("a managed host needs an explicit decision to trust the server", async () => {
  mockBackend();
  render(
    <Tooltip.Provider>
      <HostDialog onClose={() => {}} />
      <ConfirmDialog />
    </Tooltip.Provider>,
  );
  const session = screen.getByLabelText("Session");
  const chooseManaged = async () => {
    await userEvent.click(session);
    await userEvent.click(await screen.findByRole("option", { name: "Managed by your server" }));
  };
  await chooseManaged();
  const warning = await screen.findByRole("alertdialog");
  expect(warning.textContent).toContain("can read and change everything");
  await userEvent.click(within(warning).getByRole("button", { name: "Cancel" }));
  expect(session.textContent).toBe("Direct SSH");
  await chooseManaged();
  await userEvent.click(await screen.findByRole("button", { name: "Trust my server" }));
  await waitFor(() => expect(session.textContent).toBe("Managed by your server"));
});

test("the status bar names what needs attention", () => {
  expect(syncLabel(null)).toBe("Local mode");
  expect(syncLabel(OVERVIEW)).toBe("Synced");
  expect(syncLabel({ ...OVERVIEW, conflicts: 2 })).toBe("2 sync conflicts");
  expect(syncLabel({ ...OVERVIEW, revoked: true })).toBe("This device was revoked");
});

const PEER: PeerInfo = {
  id: "b", address: "", unknown: false, connected: false, syncing: false, error: null, last_synced_at: null, rejected: 0, waiting: 0,
};
const direct = (peer: Partial<PeerInfo>): SyncOverview => ({
  ...OVERVIEW, server: null,
  peers: { listening: true, error: null, address: "192.168.0.10:41000", relay: null, peers: [{ ...PEER, ...peer }] },
});

test("devices can sync without any server", async () => {
  const calls = mockBackend();
  show();
  await userEvent.click(await screen.findByRole("button", { name: "Sync without a server…" }));
  await userEvent.type(screen.getByLabelText("Name of this device"), "Laptop");
  await userEvent.click(screen.getByRole("button", { name: "Turn on" }));
  expect(calls).toHaveBeenCalledWith("peers_enable", { deviceName: "Laptop" });
});

test("an unreachable peer is explained and can get an address", async () => {
  const overview = direct({ error: { code: "unreachable", message: "Peer unreachable.", retryable: true } });
  const calls = mockBackend({ sync_overview: overview });
  expect(syncLabel(overview)).toBe("Devices unreachable");
  expect(syncLabel(direct({ connected: true }))).toBe("1 of 1 devices connected");
  show();
  expect(await screen.findByText("Peer unreachable. Local changes are saved and will sync when connected.")).toBeTruthy();
  expect(screen.getByText("192.168.0.10:41000")).toBeTruthy();
  expect(screen.getByText(/None is used by default/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Address of Desktop" }));
  await userEvent.type(screen.getByLabelText("Address"), "10.0.0.2:41000");
  await userEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(calls).toHaveBeenCalledWith("peer_address", { id: "b", address: "10.0.0.2:41000" });
});
