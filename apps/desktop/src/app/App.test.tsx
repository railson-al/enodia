import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { SIDEBAR, useUi } from "@/stores/ui";
import { App } from "./App";
import { resolveTheme } from "./theme";

beforeEach(() => useUi.setState(useUi.getInitialState(), true));

test("activity bar switches and collapses the sidebar", async () => {
  render(<App />);
  await userEvent.click(screen.getByRole("button", { name: "Snippets" }));
  expect(screen.getByRole("button", { name: "Snippets" }).getAttribute("aria-current")).toBe("page");
  await userEvent.click(screen.getByRole("button", { name: "Snippets" }));
  expect(screen.queryByRole("complementary")).toBeNull();
});

test("the sidebar resizes from the keyboard within its limits", async () => {
  render(<App />);
  const handle = screen.getByRole("separator", { name: "Resize sidebar" });
  handle.focus();
  await userEvent.keyboard("{ArrowRight}");
  expect(useUi.getState().sidebarWidth).toBe(SIDEBAR.initial + 16);
  await userEvent.keyboard("{ArrowRight>20/}");
  expect(useUi.getState().sidebarWidth).toBe(SIDEBAR.max);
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
