import { IconDotsVertical } from "@tabler/icons-react";
import { ContextMenu, DropdownMenu } from "radix-ui";
import { Fragment, type MouseEvent, type ReactElement } from "react";
import { IconButton } from "./Button";
import { cn } from "./cn";
import { MENU_CONTENT, MENU_ITEM, MENU_SEPARATOR } from "./menuStyles";

export interface MenuItem {
  label: string;
  onSelect: () => void;
  destructive?: boolean;
  disabled?: boolean;
  /** Draws a line above, to start a new set of actions. */
  separated?: boolean;
}

// React events cross portals, so without this a click in the menu also reaches
// the row it belongs to.
const contain = {
  onClick: (event: MouseEvent) => event.stopPropagation(),
  onContextMenu: (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
  },
};

type Primitives = typeof DropdownMenu | typeof ContextMenu;

/** A function is read when the menu opens, for state React does not track. */
function Items({ menu, items }: { menu: Primitives; items: MenuItem[] | (() => MenuItem[]) }) {
  return (typeof items === "function" ? items() : items).map((item) => (
    <Fragment key={item.label}>
      {item.separated && <menu.Separator className={MENU_SEPARATOR} />}
      <menu.Item
        disabled={item.disabled}
        onSelect={item.onSelect}
        className={cn(MENU_ITEM, item.destructive && "text-danger")}
      >
        {item.label}
      </menu.Item>
    </Fragment>
  ));
}

export function ActionMenu({ label, items, size, className }: { label: string; items: MenuItem[]; size?: "md" | "sm"; className?: string }) {
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger asChild>
        <IconButton label={label} size={size} className={className}>
          <IconDotsVertical size={18} aria-hidden />
        </IconButton>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content align="end" className={cn(MENU_CONTENT, "min-w-48")} {...contain}>
          <Items menu={DropdownMenu} items={items} />
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

interface ContextProps {
  items: MenuItem[] | (() => MenuItem[]);
  /** Replaces the default of returning focus to where it was. */
  onCloseAutoFocus?: (event: Event) => void;
  children: ReactElement;
}

/**
 * Opens actions on right click, or with the context menu key when the child
 * has focus. Rows with an `ActionMenu` pass it the same items.
 */
export function ContextActions({ items, onCloseAutoFocus, children }: ContextProps) {
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger asChild disabled={Array.isArray(items) && items.length === 0}>
        {children}
      </ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Content className={cn(MENU_CONTENT, "min-w-48")} onCloseAutoFocus={onCloseAutoFocus} {...contain}>
          <Items menu={ContextMenu} items={items} />
        </ContextMenu.Content>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}
