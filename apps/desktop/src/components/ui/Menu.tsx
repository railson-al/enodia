import { EllipsisVertical } from "lucide-react";
import { DropdownMenu } from "radix-ui";
import { IconButton } from "./Button";
import { cn } from "./cn";

export interface MenuItem {
  label: string;
  onSelect: () => void;
  destructive?: boolean;
  disabled?: boolean;
}

export function ActionMenu({ label, items, className }: { label: string; items: MenuItem[]; className?: string }) {
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger asChild>
        <IconButton label={label} className={cn("size-6", className)}>
          <EllipsisVertical size={14} aria-hidden />
        </IconButton>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          align="end"
          className="z-50 min-w-40 rounded-menu border border-line bg-raised p-1 shadow-lg"
          onClick={(event) => event.stopPropagation()}
        >
          {items.map((item) => (
            <DropdownMenu.Item
              key={item.label}
              disabled={item.disabled}
              onSelect={item.onSelect}
              className={cn(
                "flex h-7 items-center rounded-control px-2 text-body outline-none data-disabled:opacity-40 data-highlighted:bg-selected",
                item.destructive && "text-danger",
              )}
            >
              {item.label}
            </DropdownMenu.Item>
          ))}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}
