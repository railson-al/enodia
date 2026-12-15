import type { ComponentType, CSSProperties } from "react";

/** What places that take any icon rely on: an interface icon or a logo. */
export type IconType = ComponentType<{
  size?: number | string;
  className?: string;
  style?: CSSProperties;
  "aria-hidden"?: boolean;
}>;
