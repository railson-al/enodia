import { useCallback, useRef, useState } from "react";
import { toError } from "@/services/ipc";
import type { EnodiaError } from "@/types";

/** Pending and error state for one user action; ignores double submits. */
export function useAction() {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<EnodiaError | null>(null);
  const running = useRef(false);
  const run = useCallback(async (work: () => Promise<unknown>): Promise<boolean> => {
    if (running.current) return false;
    running.current = true;
    setPending(true);
    setError(null);
    try {
      await work();
      return true;
    } catch (caught) {
      setError(toError(caught));
      return false;
    } finally {
      running.current = false;
      setPending(false);
    }
  }, []);
  return { pending, error, run, setError };
}
