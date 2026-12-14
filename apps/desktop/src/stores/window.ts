import { create } from "zustand";
import { ipc } from "@/services/ipc";
import type { WindowChrome } from "@/types";

interface WindowState {
  chrome: WindowChrome | null;
  maximized: boolean;
  fullscreen: boolean;
}

export const useWindow = create<WindowState>(() => ({ chrome: null, maximized: false, fullscreen: false }));

/** Follows the window; returns a function that stops. */
export function watchWindow(): () => void {
  const read = () => {
    void ipc.window.isMaximized().then((maximized) => useWindow.setState({ maximized })).catch(() => {});
    void ipc.window.isFullscreen().then((fullscreen) => useWindow.setState({ fullscreen })).catch(() => {});
  };
  // The window is transparent there, so the page rounds its own corners.
  const round = ({ chrome, maximized, fullscreen }: WindowState) =>
    document.documentElement.toggleAttribute("data-rounded", chrome?.rounded === true && !maximized && !fullscreen);
  const unsubscribe = useWindow.subscribe(round);
  void ipc.window.chrome().then((chrome) => useWindow.setState({ chrome })).catch(() => {});
  read();
  const stop = ipc.window.onResized(read);
  return () => {
    unsubscribe();
    void stop.then((unlisten) => unlisten()).catch(() => {});
  };
}
