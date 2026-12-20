import type { ITheme } from "@xterm/xterm";

const dark: ITheme = {
  background: "#1d2021", foreground: "#ecefef", cursor: "#4cc5a5", cursorAccent: "#1d2021",
  selectionBackground: "#2f5a4e",
  black: "#303537", red: "#f3a0a6", green: "#86cba0", yellow: "#f0c47b",
  blue: "#93b4f3", magenta: "#cfa8ee", cyan: "#83ccd6", white: "#cbd5e1",
  brightBlack: "#7b889b", brightRed: "#ffb8bd", brightGreen: "#a3e0ba", brightYellow: "#ffdb9c",
  brightBlue: "#b3cbff", brightMagenta: "#e0c3f8", brightCyan: "#a5e3eb", brightWhite: "#f8fafc",
};

const light: ITheme = {
  background: "#fcfdfd", foreground: "#1a1d1e", cursor: "#0b7560", cursorAccent: "#fcfdfd",
  selectionBackground: "#c3e3d9",
  black: "#1a1d1e", red: "#b91c1c", green: "#166534", yellow: "#854d0e",
  blue: "#1d4ed8", magenta: "#7e22ce", cyan: "#0e7490", white: "#64748b",
  brightBlack: "#475569", brightRed: "#dc2626", brightGreen: "#15803d", brightYellow: "#a16207",
  brightBlue: "#2563eb", brightMagenta: "#9333ea", brightCyan: "#0891b2", brightWhite: "#334155",
};

const contrast: ITheme = {
  ...dark, background: "#000000", foreground: "#ffffff", cursor: "#ffffff", cursorAccent: "#000000",
};

export const TERMINAL_THEMES: Record<string, { label: string; theme?: ITheme }> = {
  auto: { label: "Follow interface" },
  dark: { label: "Enodia Dark", theme: dark },
  light: { label: "Enodia Light", theme: light },
  contrast: { label: "High Contrast", theme: contrast },
};

export function terminalTheme(name: string, interfaceTheme: "dark" | "light"): ITheme {
  return TERMINAL_THEMES[name]?.theme ?? (interfaceTheme === "light" ? light : dark);
}
