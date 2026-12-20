import { IconCheck, IconChevronDown, type TablerIcon } from "@tabler/icons-react";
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
 * Looks like the fields people type in, told apart by its arrow.
 */
export function Select({ value, onChange, options, placeholder, compact, ...props }: Props) {
  const selected = options.find((option) => option.value === value) ?? (placeholder ? undefined : options[0]);
  const Icon = selected?.icon;
  return (
    <Radix.Root value={encode(value)} onValueChange={(next) => next && onChange(next.slice(1))}>
      <Radix.Trigger
        {...props}
        className={cn(
          "flex w-full min-w-0 items-center gap-2 rounded-control border border-line bg-pane px-3 text-left text-body transition-colors duration-150 enabled:hover:bg-hover disabled:opacity-55 data-[state=open]:bg-hover",
          compact ? "h-9" : "h-10",
        )}
      >
        {Icon && <Icon size={16} className="shrink-0 text-muted" aria-hidden />}
        <span className={cn("min-w-0 flex-1 truncate", !selected && "text-muted")}>
          <Radix.Value>{selected?.label ?? placeholder}</Radix.Value>
        </span>
        <IconChevronDown size={16} className="shrink-0 text-muted" aria-hidden />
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
                {option.icon && <option.icon size={16} className="shrink-0 text-muted" aria-hidden />}
                <span className="min-w-0 flex-1 truncate">
                  <Radix.ItemText>{option.label}</Radix.ItemText>
                </span>
                <Radix.ItemIndicator className="shrink-0 text-muted">
                  <IconCheck size={16} aria-hidden />
                </Radix.ItemIndicator>
              </Radix.Item>
            ))}
          </Radix.Viewport>
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}
