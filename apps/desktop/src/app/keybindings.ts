export type Action =
  | "palette" | "new-terminal" | "close-pane" | "next-tab" | "previous-tab"
  | "split-vertical" | "split-horizontal" | "next-pane" | "previous-pane"
  | "toggle-sidebar" | "toggle-tree" | "toggle-panel" | "search-hosts" | "lock-vault" | "copy";

interface Binding {
  label: string;
  keys: string;
  /** Works while a terminal has focus. Others are left to the shell. */
  inTerminal: boolean;
}

export const IS_MAC = navigator.userAgent.includes("Mac OS");

/** `Mod` is Cmd on macOS and Ctrl elsewhere. */
export const BINDINGS: Record<Action, Binding> = {
  palette: { label: "Command palette", keys: "Mod+Shift+P", inTerminal: true },
  "new-terminal": { label: "New local terminal", keys: "Mod+Shift+T", inTerminal: true },
  "close-pane": { label: "Close pane or tab", keys: "Mod+Shift+W", inTerminal: true },
  "next-tab": { label: "Next tab", keys: "Mod+PageDown", inTerminal: true },
  "previous-tab": { label: "Previous tab", keys: "Mod+PageUp", inTerminal: true },
  "split-vertical": { label: "Split right", keys: "Mod+Shift+\\", inTerminal: true },
  "split-horizontal": { label: "Split down", keys: "Mod+Shift+-", inTerminal: true },
  "next-pane": { label: "Focus next pane", keys: "Mod+Shift+ArrowRight", inTerminal: true },
  "previous-pane": { label: "Focus previous pane", keys: "Mod+Shift+ArrowLeft", inTerminal: true },
  "toggle-sidebar": { label: "Toggle navigation names", keys: "Mod+B", inTerminal: false },
  "toggle-tree": { label: "Toggle host list", keys: "Mod+Shift+B", inTerminal: true },
  "toggle-panel": { label: "Toggle panel", keys: "Mod+Shift+J", inTerminal: true },
  "search-hosts": { label: "Search hosts", keys: "Mod+Shift+F", inTerminal: true },
  "lock-vault": { label: "Lock vault", keys: "Mod+Shift+L", inTerminal: true },
  copy: { label: "Copy terminal selection", keys: IS_MAC ? "Mod+C" : "Mod+Shift+C", inTerminal: true },
};

/** Physical keys, so shifted symbols and layouts do not matter. */
const CODES: Record<string, string> = {
  Backslash: "\\", IntlBackslash: "\\", Minus: "-", Equal: "=", Slash: "/", Comma: ",", Period: ".",
  BracketLeft: "[", BracketRight: "]", Semicolon: ";", Quote: "'", Backquote: "`",
};

type KeyLike = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">;

export function describe(event: KeyLike, mac = IS_MAC): string | null {
  if (["Control", "Shift", "Alt", "Meta"].includes(event.key)) return null;
  const parts: string[] = [];
  if (mac ? event.metaKey : event.ctrlKey) parts.push("Mod");
  if (mac ? event.ctrlKey : event.metaKey) parts.push(mac ? "Ctrl" : "Meta");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  const letter = /^Key([A-Z])$/.exec(event.code)?.[1] ?? /^Digit(\d)$/.exec(event.code)?.[1];
  parts.push(CODES[event.code] ?? letter ?? event.key);
  return parts.join("+");
}

export function bindingFor(action: Action, custom: Record<string, string>): string {
  return custom[action] ?? BINDINGS[action].keys;
}

export function matchAction(event: KeyLike, custom: Record<string, string>, inTerminal: boolean, mac = IS_MAC): Action | null {
  const pressed = describe(event, mac);
  // The palette keeps Mod+K outside terminals, where shells use Ctrl+K.
  if (!inTerminal && pressed === "Mod+K") return "palette";
  const actions = Object.keys(BINDINGS) as Action[];
  return (
    actions.find((action) => bindingFor(action, custom) === pressed && (BINDINGS[action].inTerminal || !inTerminal)) ?? null
  );
}

export function prettyKeys(keys: string): string {
  return keys
    .replace("Mod", IS_MAC ? "⌘" : "Ctrl")
    .replace("ArrowRight", "→")
    .replace("ArrowLeft", "←");
}
