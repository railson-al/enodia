import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ConfirmDialog } from "@/components/shared/Overlays";
import { useLibrary } from "@/stores/library";
import { useWorkspace } from "@/stores/workspace";
import { mockBackend } from "@/test/backend";
import type { Environment, Host } from "@/types";
import { runSnippet } from "./actions";

const run = vi.hoisted(() => vi.fn());
vi.mock("@/features/terminal/controller", () => ({ existingController: () => ({ writable: true, run }) }));

const SNIPPET = { id: "s1", title: "Uptime", description: "", body: "uptime", tags: [] };
const host = (environment: Environment): Host => ({
  id: "h1", name: "db", address: "db.example", port: 22, username: "root", identity_id: null, group_id: null, tags: [],
  notes: "", session_mode: "direct", environment, icon: null, color: null, sort_order: 0,
});

beforeEach(() => {
  run.mockClear();
  mockBackend({ snippet_review: [] });
  useWorkspace.setState({ tabs: [], activeTab: null });
  useWorkspace.getState().openTab("db", { type: "host", host_id: "h1" });
});
afterEach(cleanup);

test("a harmless snippet still asks on a production host", async () => {
  useLibrary.setState({ hosts: [host("production")] });
  render(<ConfirmDialog />);
  const work = runSnippet(SNIPPET);
  expect((await screen.findByRole("alertdialog", { name: "Run on db?" })).textContent).toContain("This is a production host.");
  expect(run).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await work;
  expect(run).not.toHaveBeenCalled();
});

test("and runs at once elsewhere", async () => {
  useLibrary.setState({ hosts: [host("staging")] });
  await runSnippet(SNIPPET);
  await waitFor(() => expect(run).toHaveBeenCalledWith("uptime"));
});
