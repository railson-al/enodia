import { IconLoader2 } from "@tabler/icons-react";
import { Tooltip } from "radix-ui";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "./cn";

const VARIANTS = {
  primary: "bg-accent-solid text-on-accent hover:brightness-110",
  secondary: "border border-control bg-surface text-text hover:bg-raised",
  ghost: "text-muted hover:bg-raised hover:text-text",
  destructive: "bg-danger-solid text-on-accent hover:brightness-110",
};

interface ButtonProps extends ComponentProps<"button"> {
  variant?: keyof typeof VARIANTS;
  pending?: boolean;
}

export function Button({ variant = "secondary", pending, disabled, className, children, ...props }: ButtonProps) {
  return (
    <button
      type="button"
      {...props}
      disabled={disabled || pending}
      aria-busy={pending || undefined}
      className={cn(
        "inline-flex h-7 shrink-0 items-center justify-center gap-1.5 rounded-control px-3 text-body whitespace-nowrap transition-colors duration-100 disabled:opacity-50",
        VARIANTS[variant],
        className,
      )}
    >
      {pending && <IconLoader2 size={14} className="animate-spin" aria-hidden />}
      {children}
    </button>
  );
}

interface IconButtonProps extends ComponentProps<"button"> {
  label: string;
  side?: "top" | "right" | "bottom" | "left";
  children: ReactNode;
}

export function IconButton({ label, side = "bottom", className, children, ...props }: IconButtonProps) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>
        <button
          type="button"
          aria-label={label}
          {...props}
          className={cn(
            "inline-flex size-7 shrink-0 items-center justify-center rounded-control text-muted transition-colors duration-100 hover:bg-raised hover:text-text disabled:opacity-40",
            className,
          )}
        >
          {children}
        </button>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content
          side={side}
          sideOffset={4}
          className="z-50 rounded-control border border-line bg-raised px-2 py-1 text-meta text-text"
        >
          {label}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
