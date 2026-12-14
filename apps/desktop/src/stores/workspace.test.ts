import { beforeEach, expect, test } from "vitest";
import { describeLayout, leaves, useWorkspace } from "./workspace";

const store = () => useWorkspace.getState();
const tab = () => store().tabs.find((t) => t.id === store().activeTab)!;

beforeEach(() => useWorkspace.setState(useWorkspace.getInitialState(), true));

test("splitting keeps existing panes and closing one gives space to its sibling", () => {
  store().openTab("web", { type: "host", host_id: "h1" });
  const first = tab().activePane;
  store().splitPane("vertical");
  store().splitPane("horizontal");
  expect(leaves(tab().root)).toHaveLength(3);
  expect(leaves(tab().root)[0]?.id).toBe(first);
  store().closePane(tab().activePane);
  expect(leaves(tab().root)).toHaveLength(2);
  store().closePane(first);
  expect(tab().root.type).toBe("leaf");
  store().closePane(tab().activePane);
  expect(store().tabs).toHaveLength(0);
  expect(store().activeTab).toBeNull();
});

test("tabs reorder, cycle and fall back to a neighbour when closed", () => {
  for (const name of ["a", "b", "c"]) store().openTab(name, { type: "local" });
  store().moveTab(store().tabs[2]!.id, 0);
  expect(store().tabs.map((t) => t.title)).toEqual(["c", "a", "b"]);
  store().cycleTab(-1);
  expect(tab().title).toBe("b");
  store().closeTab(tab().id);
  expect(tab().title).toBe("a");
});

test("a layout survives the round trip and comes back disconnected", () => {
  store().openTab("web", { type: "host", host_id: "h1" });
  store().splitPane("vertical");
  const split = tab().root;
  store().setRatio(split.id, 0.3);
  const layout = describeLayout(store().tabs, store().activeTab, "id", "name");
  useWorkspace.setState(useWorkspace.getInitialState(), true);
  store().restore(layout, false);
  expect(describeLayout(store().tabs, store().activeTab, "id", "name")).toEqual(layout);
  expect(leaves(tab().root).every((leaf) => !leaf.autoConnect)).toBe(true);
});

test("a closed session is forgotten", () => {
  store().bindSession("pane", "s1");
  store().setState("s1", { status: "connected" });
  store().setState("s1", { status: "closed" });
  expect(store().sessions).toEqual({});
  expect(store().states).toEqual({});
});
