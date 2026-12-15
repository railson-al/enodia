import { IconCheck, IconSelector, type TablerIcon } from "@tabler/icons-react";
import { Select as Radix } from "radix-ui";
import { cn } from "./cn";
import { MENU_CONTENT, MENU_ITEM } from "./menuStyles";

export interface Option {
  value: string;
  label: string;
  icon?: TablerIcon;
}

interface Props {
  value: string;
  onChange: (value: string) => void;
  options: Option[];
  /** Shown while no option is chosen; without it the first one stands in. */
  placeholder?: string;
  id?: string;
  /** Toolbar height instead of form height. */
  compact?: boolean;
  "aria-label"?: string;
  "aria-describedby"?: string;
}

// Radix reserves the empty string, which forms here use for "none".
const encode = (value: string) => `=${value}`;

/**
 * Raised, with a divided arrow, so it never looks like the sunken fields
 * people type in.
 */
export function Select({ value, onChange, options, placeholder, compact, ...props }: Props) {
  const selected = options.find((option) => option.value === value) ?? (placeholder ? undefined : options[0]);
  const Icon = selected?.icon;
  return (
    <Radix.Root value={encode(value)} onValueChange={(next) => next && onChange(next.slice(1))}>
      <Radix.Trigger
        {...props}
        className={cn(
          "group flex w-full min-w-0 items-center gap-2 rounded-control border border-control bg-raised pl-2 text-left text-text transition-colors duration-100 hover:bg-selected disabled:opacity-50 data-[state=open]:bg-selected",
          compact ? "h-7 text-body" : "h-8 text-field",
        )}
      >
        {Icon && <Icon size={14} className="shrink-0 text-muted" aria-hidden />}
        <span className={cn("min-w-0 flex-1 truncate", !selected && "text-subtle")}>
          <Radix.Value>{selected?.label ?? placeholder}</Radix.Value>
        </span>
        <span className="flex w-7 shrink-0 items-center justify-center self-stretch border-l border-control text-muted" aria-hidden>
          <IconSelector size={14} />
        </span>
      </Radix.Trigger>
      <Radix.Portal>
        <Radix.Content
          position="popper"
          sideOffset={4}
          className={cn(
            MENU_CONTENT,
            "max-h-[min(320px,var(--radix-select-content-available-height))] w-(--radix-select-trigger-width) min-w-40",
          )}
        >
          <Radix.Viewport>
            {options.map((option) => (
              <Radix.Item key={option.value} value={encode(option.value)} className={MENU_ITEM}>
                {option.icon && <option.icon size={14} className="shrink-0 text-muted" aria-hidden />}
                <span className="min-w-0 flex-1 truncate">
                  <Radix.ItemText>{option.label}</Radix.ItemText>
                </span>
                <Radix.ItemIndicator className="shrink-0 text-muted">
                  <IconCheck size={14} aria-hidden />
                </Radix.ItemIndicator>
              </Radix.Item>
            ))}
          </Radix.Viewport>
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}
