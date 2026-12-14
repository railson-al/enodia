import { Check, ChevronDown } from "lucide-react";
import { Select as Radix } from "radix-ui";
import { cn } from "./cn";
import { MENU_CONTENT, MENU_ITEM } from "./menuStyles";

interface Props {
  value: string;
  onChange: (value: string) => void;
  options: { value: string; label: string }[];
  id?: string;
  /** Toolbar height instead of form height. */
  compact?: boolean;
  "aria-label"?: string;
  "aria-describedby"?: string;
}

// Radix reserves the empty string, which forms here use for "none".
const encode = (value: string) => `=${value}`;

export function Select({ value, onChange, options, compact, ...props }: Props) {
  const selected = options.find((option) => option.value === value) ?? options[0];
  return (
    <Radix.Root value={encode(value)} onValueChange={(next) => next && onChange(next.slice(1))}>
      <Radix.Trigger
        {...props}
        className={cn(
          "flex w-full items-center justify-between gap-2 rounded-control border border-control bg-bg px-2 text-left text-text disabled:opacity-50",
          compact ? "h-7 text-body" : "h-8 text-field",
        )}
      >
        <span className="min-w-0 truncate">
          <Radix.Value>{selected?.label}</Radix.Value>
        </span>
        <ChevronDown size={14} className="shrink-0 text-muted" aria-hidden />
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
              <Radix.Item key={option.value} value={encode(option.value)} className={cn(MENU_ITEM, "justify-between")}>
                <span className="min-w-0 truncate">
                  <Radix.ItemText>{option.label}</Radix.ItemText>
                </span>
                <Radix.ItemIndicator className="shrink-0 text-muted">
                  <Check size={14} aria-hidden />
                </Radix.ItemIndicator>
              </Radix.Item>
            ))}
          </Radix.Viewport>
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}
