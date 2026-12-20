import { useRef, type KeyboardEvent, type PointerEvent } from "react";
import { cn } from "@/components/ui/cn";

interface Props {
  /** Orientation of the divider line itself. */
  orientation: "vertical" | "horizontal";
  label: string;
  value: number;
  min: number;
  max: number;
  /** Keyboard step, in the same unit as `value`. */
  step: number;
  onChange: (value: number) => void;
  /** Converts a pointer position to a value. */
  fromPointer: (event: PointerEvent) => number;
  invertKeys?: boolean;
}

/** 1px divider with a wider hit area, draggable and keyboard operable. */
export function ResizeHandle(props: Props) {
  const { orientation, label, value, min, max, step, onChange, fromPointer, invertKeys } = props;
  const dragging = useRef(false);
  const vertical = orientation === "vertical";

  const onKeyDown = (event: KeyboardEvent) => {
    const decrease = vertical ? "ArrowLeft" : "ArrowUp";
    const increase = vertical ? "ArrowRight" : "ArrowDown";
    const sign = invertKeys ? -1 : 1;
    if (event.key === decrease) onChange(value - step * sign);
    else if (event.key === increase) onChange(value + step * sign);
    else return;
    event.preventDefault();
  };

  return (
    // A focusable separator is the ARIA window-splitter pattern.
    /* eslint-disable jsx-a11y/no-noninteractive-element-interactions, jsx-a11y/no-noninteractive-tabindex */
    <div
      role="separator"
      tabIndex={0}
      aria-label={label}
      aria-orientation={orientation}
      aria-valuenow={Math.round(value)}
      aria-valuemin={min}
      aria-valuemax={max}
      onKeyDown={onKeyDown}
      onPointerDown={(event) => {
        dragging.current = true;
        event.currentTarget.setPointerCapture(event.pointerId);
      }}
      onPointerMove={(event) => dragging.current && onChange(fromPointer(event))}
      onPointerUp={() => (dragging.current = false)}
      onPointerCancel={() => (dragging.current = false)}
      className={cn(
        "relative z-10 shrink-0 touch-none bg-line transition-colors duration-150 hover:bg-accent focus-visible:bg-accent",
        vertical
          ? "w-px cursor-col-resize before:absolute before:inset-y-0 before:-left-1 before:w-[9px]"
          : "h-px cursor-row-resize before:absolute before:inset-x-0 before:-top-1 before:h-[9px]",
      )}
    />
    /* eslint-enable jsx-a11y/no-noninteractive-element-interactions, jsx-a11y/no-noninteractive-tabindex */
  );
}
