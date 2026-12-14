import type { ITheme } from "@xterm/xterm";

const dark: ITheme = {
  background: "#15181e", foreground: "#e2e8f0", cursor: "#a6c5ff", cursorAccent: "#15181e",
  selectionBackground: "#3b4a63",
  black: "#2b313d", red: "#f3a0a6", green: "#86cba0", yellow: "#f0c47b",
  blue: "#93b4f3", magenta: "#cfa8ee", cyan: "#83ccd6", white: "#cbd5e1",
  brightBlack: "#7b889b", brightRed: "#ffb8bd", brightGreen: "#a3e0ba", brightYellow: "#ffdb9c",
  brightBlue: "#b3cbff", brightMagenta: "#e0c3f8", brightCyan: "#a5e3eb", brightWhite: "#f8fafc",
};

const light: ITheme = {
  background: "#f8fafc", foreground: "#172033", cursor: "#1d4ed8", cursorAccent: "#f8fafc",
  selectionBackground: "#bfd3f7",
  black: "#172033", red: "#b91c1c", green: "#166534", yellow: "#854d0e",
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
