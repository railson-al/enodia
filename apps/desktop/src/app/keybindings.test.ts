import { expect, test } from "vitest";
import { describe as describeKeys, matchAction } from "./keybindings";

const key = (code: string, k: string, mods: Partial<Record<"ctrlKey" | "metaKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
  code, key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods,
});

test("the shell keeps its control keys while a terminal has focus", () => {
  for (const [code, k] of [["KeyC", "c"], ["KeyK", "k"], ["KeyB", "b"], ["KeyL", "l"], ["KeyR", "r"], ["KeyW", "w"], ["KeyP", "p"]] as const) {
    expect(matchAction(key(code, k, { ctrlKey: true }), {}, true, false)).toBeNull();
  }
  expect(matchAction(key("Tab", "Tab"), {}, true, false)).toBeNull();
  expect(matchAction(key("KeyK", "k", { ctrlKey: true }), {}, false, false)).toBe("palette");
  expect(matchAction(key("KeyB", "b", { ctrlKey: true }), {}, false, false)).toBe("toggle-sidebar");
});

test("matches physical keys, platform modifiers and custom shortcuts", () => {
  expect(describeKeys(key("Backslash", "|", { ctrlKey: true, shiftKey: true }), false)).toBe("Mod+Shift+\\");
  expect(matchAction(key("KeyP", "P", { metaKey: true, shiftKey: true }), {}, true, true)).toBe("palette");
  const custom = { palette: "Alt+Shift+Z" };
  expect(matchAction(key("KeyZ", "Z", { altKey: true, shiftKey: true }), custom, true, false)).toBe("palette");
  expect(matchAction(key("KeyP", "P", { ctrlKey: true, shiftKey: true }), custom, true, false)).toBeNull();
  expect(describeKeys(key("ControlLeft", "Control", { ctrlKey: true }), false)).toBeNull();
});
