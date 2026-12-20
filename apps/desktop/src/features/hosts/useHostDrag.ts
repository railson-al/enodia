import { useState, type DragEvent } from "react";
import { useLibrary } from "@/stores/library";
import type { Group, Host } from "@/types";
import { arrangement, type Place } from "./tree";
import { placeHost } from "./useHostActions";

/** Drag and drop of hosts between groups. The menu has the keyboard way. */
export function useHostDrag() {
  const [dragging, setDragging] = useState<string | null>(null);
  const [drop, setDrop] = useState<Place | null>(null);

  const over = (event: DragEvent, target: Place) => {
    if (!dragging) return;
    event.preventDefault();
    event.stopPropagation();
    event.dataTransfer.dropEffect = "move";
    // Fires many times a second; render only when there is something to show or change.
    const { groups, hosts } = useLibrary.getState();
    const next = arrangement(groups, hosts, dragging, target) ? target : null;
    if (JSON.stringify(next) !== JSON.stringify(drop)) setDrop(next);
  };

  const end = () => {
    setDragging(null);
    setDrop(null);
  };

  // WebKitGTK may send only the enter event before a drop.
  const target = (at: (event: DragEvent) => Place) => ({
    onDragEnter: (event: DragEvent) => over(event, at(event)),
    onDragOver: (event: DragEvent) => over(event, at(event)),
  });

  return {
    dragging,
    /** For the element around every target. Dropping outside them leaves the group. */
    listProps: {
      ...target(() => ({ group: null })),
      onDragLeave: (event: DragEvent) => {
        // Also fires between rows; only leaving the list counts.
        const box = event.currentTarget.getBoundingClientRect();
        const { clientX: x, clientY: y } = event;
        if (x <= box.left || x >= box.right || y <= box.top || y >= box.bottom) setDrop(null);
      },
      onDrop: (event: DragEvent) => {
        if (!dragging) return;
        event.preventDefault();
        if (drop) placeHost(dragging, drop);
        end();
      },
    },
    groupProps: (group: Group | null) => target(() => ({ group: group?.id ?? null })),
    hostProps: (host: Host) => ({
      draggable: true,
      onDragStart: (event: DragEvent) => {
        // A private type, so text fields and the terminal do not accept it.
        event.dataTransfer.setData("application/x-enodia-host", host.id);
        event.dataTransfer.effectAllowed = "move";
        setDragging(host.id);
      },
      onDragEnd: end,
      ...target((event) => {
        const box = event.currentTarget.getBoundingClientRect();
        const group = useLibrary.getState().groups.find((g) => g.id === host.group_id)?.id ?? null;
        return { group, beside: { host: host.id, after: event.clientY > box.top + box.height / 2 } };
      }),
    }),
    /** Where the host would go: on the list itself, a group, or a side of a host. */
    onList: drop !== null && !drop.group && !drop.beside,
    onGroup: (id: string | null) => drop !== null && drop.group === id && !drop.beside,
    hostMark: (id: string) =>
      drop?.beside?.host !== id
        ? undefined
        : drop.beside.after
          ? "shadow-[inset_0_-2px_0_var(--accent)]"
          : "shadow-[inset_0_2px_0_var(--accent)]",
  };
}
