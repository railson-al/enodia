import { useEffect } from "react";
import { create } from "zustand";
import { ipc, toError } from "@/services/ipc";
import type { EnodiaError, HostMetrics } from "@/types";

export const WINDOW = 60;
/** The first reading has no interval to measure the processor over. */
const FIRST = 1000;

export interface Reading {
  /** The last one that worked. It is outdated while `error` is set. */
  metrics: HostMetrics | null;
  error: EnodiaError | null;
  cpu: (number | null)[];
  memory: (number | null)[];
}

const EMPTY: Reading = { metrics: null, error: null, cpu: [], memory: [] };

export const useMonitor = create<{ byHost: Record<string, Reading> }>(() => ({ byHost: {} }));

const push = (list: (number | null)[], value: number | null) => [...list.slice(1 - WINDOW), value];

async function read(hostId: string): Promise<Reading> {
  const before = useMonitor.getState().byHost[hostId] ?? EMPTY;
  let reading: Reading;
  try {
    const metrics = await ipc.monitor.read(hostId);
    reading = {
      metrics,
      error: null,
      cpu: push(before.cpu, metrics.cpu_percent),
      memory: push(before.memory, metrics.memory?.percent ?? null),
    };
  } catch (error) {
    // A gap in the lines, so that nothing suggests the host was measured.
    reading = { ...before, error: toError(error), cpu: push(before.cpu, null), memory: push(before.memory, null) };
  }
  useMonitor.setState((s) => ({ byHost: { ...s.byHost, [hostId]: reading } }));
  return reading;
}

/** Reads a host while the caller is mounted and the window is visible. */
export function usePolling(hostId: string | null, seconds: number): void {
  useEffect(() => {
    if (!hostId) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopped = false;
    let reading = false;
    const tick = async () => {
      if (stopped || reading || document.hidden) return;
      reading = true;
      const { metrics, error } = await read(hostId);
      reading = false;
      const soon = !error && metrics?.cpu_percent === null;
      if (!stopped) timer = setTimeout(() => void tick(), soon ? FIRST : seconds * 1000);
    };
    const onVisible = () => {
      clearTimeout(timer);
      void tick();
    };
    void tick();
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      stopped = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [hostId, seconds]);
}
