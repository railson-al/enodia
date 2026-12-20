import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Tooltip } from "radix-ui";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useMonitor } from "@/stores/monitor";
import { useUi } from "@/stores/ui";
import { useWorkspace } from "@/stores/workspace";
import { fail, mockBackend } from "@/test/backend";
import type { HostMetrics } from "@/types";
import { BottomPanel } from "./BottomPanel";
import { formatUptime } from "./MonitorView";

const HOST = {
  id: "h1", name: "db", address: "db.example.com", port: 22, username: "root", identity_id: null, group_id: null,
  tags: [], notes: "", sort_order: 0, session_mode: "direct" as const, icon: null, color: null, environment: "none" as const,
};
const METRICS: HostMetrics = {
  taken_at: 1, ssh_rtt_ms: 4.2, cpu_percent: null, memory: { used: 1024, total: 4096, percent: 25 },
  disks: [{ mount: "/", used: 512, total: 1024, percent: 50 }], load: [0.5, 0.25, 0.1], uptime_seconds: 93_784,
};

const show = () => render(<Tooltip.Provider><BottomPanel /></Tooltip.Provider>);
const reads = (calls: ReturnType<typeof mockBackend>) => calls.mock.calls.filter(([command]) => command === "host_metrics").length;
const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  useMonitor.setState({ byHost: {} });
  useUi.setState({ panelTab: "monitor" });
  useLibrary.setState({ hosts: [HOST] });
  useWorkspace.setState({ tabs: [], activeTab: null, sessions: {}, states: {} });
  useWorkspace.getState().openTab("db", { type: "host", host_id: "h1" });
  const pane = useWorkspace.getState().tabs[0]?.activePane ?? "";
  useWorkspace.getState().bindSession(pane, "s1");
  useWorkspace.getState().setState("s1", { status: "connected" });
});
afterEach(() => void vi.useRealTimers());

test("unknown values are never shown as zero and old ones are marked", async () => {
  let reply: () => unknown = () => METRICS;
  const calls = mockBackend({ host_metrics: () => reply() });
  show();
  expect(await screen.findByText("Measuring…")).toBeTruthy();
  expect(screen.getAllByText("—").length).toBeGreaterThan(0);
  expect(screen.queryByText("0%")).toBeNull();
  expect(screen.getAllByText("25%")).toHaveLength(2);
  expect(screen.getByText("1 d 2 h")).toBeTruthy();

  // The second reading follows soon, because only it can tell the CPU usage.
  reply = () => ({ ...METRICS, cpu_percent: 12.4 });
  await advance(1100);
  expect(screen.getAllByText("12%")).toHaveLength(2);
  expect(reads(calls)).toBe(2);

  reply = fail({ code: "timeout", message: "The host did not answer in time." });
  await advance(5100);
  expect(screen.getByRole("status").textContent).toContain("Outdated");
  // The summary has nothing current to say.
  expect(screen.getAllByText("12%")).toHaveLength(1);
});

test("a host is read only while it is visible and connected", async () => {
  const calls = mockBackend({ host_metrics: { ...METRICS, cpu_percent: 1 } });
  const view = show();
  await screen.findByText("Since the previous reading");
  expect(reads(calls)).toBe(1);
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  await advance(20_000);
  expect(reads(calls)).toBe(1);
  hidden.mockRestore();
  act(() => void document.dispatchEvent(new Event("visibilitychange")));
  await advance(10);
  expect(reads(calls)).toBe(2);
  act(() => useWorkspace.getState().setState("s1", { status: "disconnected", exit_code: 0, error: null }));
  expect(screen.getByText("Metrics appear once the session is connected.")).toBeTruthy();
  await advance(20_000);
  view.unmount();
  await advance(20_000);
  expect(reads(calls)).toBe(2);
});

test("messages stay in the log and the views work with the keyboard", async () => {
  mockBackend({ host_metrics: METRICS });
  act(() => notify("Could not delete the file.", "error"));
  show();
  const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
  await user.click(screen.getByRole("tab", { name: "Monitor" }));
  await user.keyboard("{ArrowLeft}");
  expect(screen.getByRole("tab", { name: "Logs" }).getAttribute("aria-selected")).toBe("true");
  expect(screen.getByText("Could not delete the file.")).toBeTruthy();
  expect(formatUptime(null)).toBe("—");
});
