import { ipc } from "@/services/ipc";

/** The backend counts minutes; one report in this interval is enough. */
const EVERY_MS = 15_000;
const EVENTS = ["keydown", "pointerdown", "paste", "wheel"] as const;

/**
 * Reports key presses, clicks and pastes, which postpone the automatic lock.
 * Writes to a terminal do not count: the terminal also writes its answers to
 * queries of the remote host, which would keep the vault open forever.
 * Returns a function that stops listening.
 */
export function trackActivity(target: Window = window, now: () => number = Date.now): () => void {
  let last = Number.NEGATIVE_INFINITY;
  const seen = () => {
    const time = now();
    if (time - last < EVERY_MS) return;
    last = time;
    void ipc.app.activity().catch(() => {});
  };
  // Capture: the terminal stops some of these from bubbling.
  for (const event of EVENTS) target.addEventListener(event, seen, { capture: true, passive: true });
  return () => {
    for (const event of EVENTS) target.removeEventListener(event, seen, { capture: true });
  };
}
