import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { matchAction } from "@/app/keybindings";
import { resolveTheme } from "@/app/theme";
import { ipc, toError, type OutputFrame } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { usePreferences } from "@/stores/preferences";
import { useWorkspace } from "@/stores/workspace";
import { terminalTheme } from "@/styles/terminal-themes";
import type { Preferences, SessionSource } from "@/types";

/** Acknowledge in steps: cheap, and well under the 1 MiB pause threshold. */
const ACK_STEP = 256 * 1024;
const MAX_INPUT = 64 * 1024;
/** Characters of a paste shown for review. */
const PASTE_PREVIEW = 5000;

/**
 * Owns one xterm instance and its session, outside React. Components only
 * lend it a place in the DOM, so switching tabs or splits never rebuilds it.
 */
export class TerminalController {
  readonly element = document.createElement("div");
  private readonly term: Terminal;
  private readonly fitAddon = new FitAddon();
  private sessionId: string | null = null;
  private view: number | null = null;
  private acked = 0;
  private opened = false;
  private disposed = false;
  private input: Promise<void> = Promise.resolve();

  constructor(
    private readonly paneId: string,
    private readonly source: SessionSource,
  ) {
    this.element.className = "h-full w-full";
    const { value } = usePreferences.getState();
    this.term = new Terminal({
      ...options(value),
      allowProposedApi: false,
      // Links in remote output (OSC 8) must not open anything.
      linkHandler: { activate: () => {} },
    });
    this.term.loadAddon(this.fitAddon);
    this.term.onData((data) => this.send(data));
    this.term.onBinary((data) => this.send(data));
    this.term.onResize(({ cols, rows }) => {
      if (this.sessionId) void ipc.sessions.resize(this.sessionId, cols, rows).catch(() => {});
    });
    this.term.attachCustomKeyEventHandler((event) => {
      // Application shortcuts bubble to the window; the rest is the shell's.
      const { keybindings } = usePreferences.getState().value;
      const paste = event.ctrlKey && event.shiftKey && event.code === "KeyV";
      return !paste && matchAction(event, keybindings, true) === null;
    });
    this.element.addEventListener("paste", (event) => this.onPaste(event), { capture: true });
  }

  attach(container: HTMLElement): void {
    container.appendChild(this.element);
    if (!this.opened) {
      this.term.open(this.element);
      this.opened = true;
    }
    this.fit();
  }

  detach(): void {
    this.element.remove();
  }

  fit(): void {
    // Hidden panes have no size; fitting them would shrink the session.
    if (this.element.clientWidth > 0 && this.element.clientHeight > 0) this.fitAddon.fit();
  }

  focus(): void {
    this.term.focus();
  }

  hasSelection(): boolean {
    return this.term.hasSelection();
  }

  async copy(): Promise<void> {
    if (this.term.hasSelection()) await navigator.clipboard.writeText(this.term.getSelection());
  }

  /** For menus, which get no paste event. Asks like any other paste. */
  async pasteClipboard(): Promise<void> {
    try {
      await this.paste(await ipc.clipboard.read());
    } catch (error) {
      notify(toError(error).message, "error");
    }
  }

  selectAll(): void {
    this.term.selectAll();
  }

  /** Drops the scrollback and keeps the current line. */
  clear(): void {
    this.term.clear();
  }

  /** Whether the program on screen, such as vim or tmux, handles clicks itself. */
  get capturesMouse(): boolean {
    return this.term.modes.mouseTrackingMode !== "none";
  }

  applyPreferences(value: Preferences): void {
    Object.assign(this.term.options, options(value));
    this.fit();
  }

  /** Text as if pasted: brackets it when the shell supports that. */
  insert(text: string): void {
    this.term.paste(withoutControls(text));
    this.focus();
  }

  /** Inserts and submits. Callers must have the user's explicit consent. */
  run(text: string): void {
    this.insert(text.replace(/[\r\n]+$/, ""));
    this.term.input("\r", true);
  }

  get writable(): boolean {
    return this.sessionId !== null && useWorkspace.getState().states[this.sessionId]?.status === "connected";
  }

  async connect(): Promise<void> {
    if (this.sessionId) return ipc.sessions.reconnect(this.sessionId);
    const session = await ipc.sessions.open(this.source, this.term.cols, this.term.rows);
    if (this.disposed) return ipc.sessions.close(session.id);
    this.sessionId = session.id;
    // State events can overtake this reply; theirs is newer.
    const { states, setState, bindSession } = useWorkspace.getState();
    if (!states[session.id]) setState(session.id, session.state);
    bindSession(this.paneId, session.id, session.source);
    this.view = await ipc.sessions.subscribe(session.id, null, (frame) => this.receive(frame));
  }

  dispose(): void {
    this.disposed = true;
    if (this.sessionId) void ipc.sessions.close(this.sessionId).catch(() => {});
    this.term.dispose();
    this.element.remove();
  }

  private receive(frame: OutputFrame): void {
    if (this.disposed) return;
    if (frame.gap) this.term.write("\r\n\x1b[0;7m[output was skipped]\x1b[0m\r\n");
    const end = frame.cursor + frame.data.length;
    // Called once xterm parsed the data, which is what paces the session.
    this.term.write(frame.data, () => {
      if (end - this.acked < ACK_STEP || !this.sessionId || this.view === null) return;
      this.acked = end;
      void ipc.sessions.ack(this.sessionId, this.view, end).catch(() => {});
    });
  }

  private send(data: string): void {
    const id = this.sessionId;
    if (!id || useWorkspace.getState().states[id]?.status !== "connected") return;
    // One write at a time keeps the order; chunks keep big pastes bounded.
    for (let start = 0; start < data.length; start += MAX_INPUT) {
      const chunk = data.slice(start, start + MAX_INPUT);
      this.input = this.input.then(() => ipc.sessions.write(id, chunk)).catch(() => {});
    }
  }

  private onPaste(event: ClipboardEvent): void {
    event.preventDefault();
    event.stopPropagation();
    const text = event.clipboardData?.getData("text/plain") ?? "";
    void this.paste(text).catch((error: unknown) => notify(toError(error).message, "error"));
  }

  private async paste(text: string): Promise<void> {
    if (!text) return;
    const { confirm_multiline_paste } = usePreferences.getState().value;
    if (confirm_multiline_paste && /[\r\n]/.test(text) && !(await confirmPaste(text))) return this.focus();
    this.insert(text);
  }
}

export interface PastePreview {
  /** The start of what is pasted, with line breaks as the terminal gets them. */
  text: string;
  hiddenCharacters: number;
  hiddenLines: number;
}

/** What the paste confirmation shows, and how much it leaves out. */
export function pastePreview(text: string, limit = PASTE_PREVIEW): PastePreview {
  const pasted = withoutControls(text);
  const hidden = pasted.slice(limit);
  return {
    // A lone carriage return would show as a space, yet it runs the line.
    text: pasted.slice(0, limit).replace(/\r\n?/g, "\n"),
    hiddenCharacters: hidden.length,
    hiddenLines: hidden.match(/\r\n|\r|\n/g)?.length ?? 0,
  };
}

/**
 * Asks before a paste of several lines. Text beyond the preview is never
 * pasted on the first answer: the user confirms again that it was not seen.
 */
export async function confirmPaste(text: string): Promise<boolean> {
  const preview = pastePreview(text);
  const count = preview.hiddenCharacters;
  const hidden = count
    ? `${count.toLocaleString("en")} more character${count === 1 ? "" : "s"}` +
      (preview.hiddenLines
        ? `, with ${preview.hiddenLines.toLocaleString("en")} more line break${preview.hiddenLines === 1 ? "" : "s"},`
        : "")
    : "";
  const ok = await confirm({
    title: "Paste multiple lines?",
    description: "Each line may run as a command in the terminal.",
    confirm: "Paste",
    preview: preview.text,
    previewNote: count ? `… and ${hidden} not shown here. They are pasted too.` : undefined,
  });
  if (!ok || !count) return ok;
  return confirm({
    title: "Paste text you have not seen?",
    description: `${hidden.charAt(0).toUpperCase()}${hidden.slice(1)} were not shown and may run as commands. Paste them only if you trust where this text came from.`,
    confirm: "Paste everything",
    destructive: true,
  });
}

/** Escape sequences in pasted text could end the bracketed paste early. */
export function withoutControls(text: string): string {
  // eslint-disable-next-line no-control-regex
  return text.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/g, "");
}

function options(value: Preferences) {
  return {
    fontFamily: `"${value.terminal_font.replaceAll('"', "")}", "JetBrains Mono", monospace`,
    fontSize: value.terminal_font_size,
    scrollback: value.terminal_scrollback,
    lineHeight: 1.2,
    cursorBlink: true,
    screenReaderMode: false,
    theme: terminalTheme(value.terminal_theme, resolveTheme(value.theme)),
  };
}

const controllers = new Map<string, TerminalController>();

export function controllerFor(paneId: string, source: SessionSource): TerminalController {
  let controller = controllers.get(paneId);
  if (!controller) {
    controller = new TerminalController(paneId, source);
    controllers.set(paneId, controller);
  }
  return controller;
}

export const existingController = (paneId: string | undefined) => (paneId ? controllers.get(paneId) : undefined);

export function disposeController(paneId: string): void {
  controllers.get(paneId)?.dispose();
  controllers.delete(paneId);
}

export function eachController(visit: (controller: TerminalController) => void): void {
  controllers.forEach(visit);
}
