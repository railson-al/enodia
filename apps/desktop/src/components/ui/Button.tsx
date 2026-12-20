import { IconLoader2 } from "@tabler/icons-react";
import { Tooltip } from "radix-ui";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "./cn";

const SOLID = "transition-[opacity,scale] duration-150 enabled:hover:opacity-90 enabled:active:scale-98";
const FLAT = "bg-transparent transition-colors duration-150 enabled:hover:bg-hover";

const VARIANTS = {
  primary: `${SOLID} bg-accent text-on-accent`,
  destructive: `${SOLID} bg-danger text-on-danger`,
  secondary: `${FLAT} border border-line`,
  ghost: `${FLAT} text-muted`,
};

const SIZES = {
  lg: "h-10 rounded-control px-4",
  md: "h-9 rounded-control px-3.5",
  sm: "h-8 rounded-row px-3 text-label",
};

interface ButtonProps extends ComponentProps<"button"> {
  variant?: keyof typeof VARIANTS;
  size?: keyof typeof SIZES;
  pending?: boolean;
}

export function Button({ variant = "secondary", size = "lg", pending, disabled, className, children, ...props }: ButtonProps) {
  return (
    <button
      type="button"
      {...props}
      disabled={disabled || pending}
      aria-busy={pending || undefined}
      className={cn(
        "inline-flex shrink-0 items-center justify-center gap-2 font-medium whitespace-nowrap disabled:opacity-55",
        size !== "sm" && "text-body",
        SIZES[size],
        VARIANTS[variant],
        className,
      )}
    >
      {pending && <IconLoader2 size={16} className="animate-spin" aria-hidden />}
      {children}
    </button>
  );
}

interface IconButtonProps extends ComponentProps<"button"> {
  label: string;
  side?: "top" | "right" | "bottom" | "left";
  /** 32px, or smaller inside tabs and dense rows. */
  size?: "md" | "sm" | "xs";
  children: ReactNode;
}

const ICON_SIZES = { md: "size-8 rounded-control", sm: "size-7 rounded-row", xs: "size-5 rounded-md" };

export function IconButton({ label, side = "bottom", size = "md", className, children, ...props }: IconButtonProps) {
  return (
    <Hint label={label} side={side}>
      <button
        type="button"
        aria-label={label}
        {...props}
        className={cn(
          "inline-flex shrink-0 items-center justify-center transition-colors duration-150 enabled:hover:bg-hover disabled:opacity-45 aria-pressed:bg-selected data-[state=open]:bg-hover",
          ICON_SIZES[size],
          className,
        )}
      >
        {children}
      </button>
    </Hint>
  );
}

export function Hint({ label, side = "bottom", children }: { label: string; side?: IconButtonProps["side"]; children: ReactNode }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>{children}</Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content
          side={side}
          sideOffset={6}
          className="z-50 rounded-row border border-line bg-pane px-2.5 py-1 text-meta shadow-pop"
        >
          {label}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
