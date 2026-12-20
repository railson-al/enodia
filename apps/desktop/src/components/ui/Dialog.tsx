import { IconX } from "@tabler/icons-react";
import { Dialog as Radix } from "radix-ui";
import type { FormEvent, ReactNode } from "react";
import { useWindow } from "@/stores/window";
import { Button, IconButton } from "./Button";
import { cn } from "./cn";
import { keepOpenOnTitleBar, OVERLAY } from "./overlay";
import { returnFocus } from "./returnFocus";

interface Props {
  title: string;
  description?: ReactNode;
  onClose: () => void;
  children: ReactNode;
  /** Slides in from the right with the height of the window, for longer forms. */
  sheet?: boolean;
  /** Any CSS width; the dialog never exceeds the window. */
  width?: number;
}

export function Dialog({ title, description, onClose, children, sheet, width = sheet ? 440 : 480 }: Props) {
  // The window controls stay above dialogs, so a sheet leaves them their strip.
  const controls = useWindow((s) => (s.chrome?.right.length ?? 0) > 0);
  return (
    <Radix.Root open onOpenChange={(open) => !open && onClose()}>
      <Radix.Portal>
        <Radix.Overlay className={cn(OVERLAY, "z-40")} />
        <Radix.Content
          onPointerDownOutside={keepOpenOnTitleBar}
          onCloseAutoFocus={returnFocus}
          {...(description ? {} : { "aria-describedby": undefined })}
          style={{ width: `min(${width}px, calc(100vw - ${sheet ? 16 : 32}px))` }}
          className={cn(
            "fixed z-40 flex flex-col overflow-hidden rounded-pane border border-line bg-pane",
            sheet
              ? "inset-y-2 right-2 animate-slide"
              : "top-1/2 left-1/2 max-h-[calc(100vh-48px)] -translate-x-1/2 -translate-y-1/2 shadow-pop",
            sheet && controls && "pt-8",
          )}
        >
          <header className="flex items-start justify-between gap-3 pt-5 pr-4 pb-3 pl-6">
            <div className="min-w-0">
              <Radix.Title className="text-title font-semibold tracking-tight">{title}</Radix.Title>
              {description && <Radix.Description className="mt-1 text-body text-muted">{description}</Radix.Description>}
            </div>
            <Radix.Close asChild>
              <IconButton label="Close">
                <IconX size={18} aria-hidden />
              </IconButton>
            </Radix.Close>
          </header>
          {children}
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}

interface FormProps {
  submit: string;
  pending: boolean;
  error?: string | null;
  onSubmit: () => void;
  onCancel?: () => void;
  children: ReactNode;
  disabled?: boolean;
  destructive?: boolean;
  /** An action at the other end of the footer. */
  aside?: ReactNode;
  /** A message above the actions. */
  note?: ReactNode;
}

/** Form body and actions, shared by dialogs and full screens. */
export function FormBody({ submit, pending, error, onSubmit, onCancel, children, disabled, destructive, aside, note }: FormProps) {
  const handle = (event: FormEvent) => {
    event.preventDefault();
    event.stopPropagation();
    if (!pending && !disabled) onSubmit();
  };
  return (
    <form onSubmit={handle} className="flex min-h-0 flex-1 flex-col" noValidate>
      <div className="flex min-h-0 flex-1 flex-col gap-4.5 overflow-y-auto px-6 pt-1 pb-6">{children}</div>
      <footer className="flex shrink-0 flex-col gap-3 border-t border-line px-6 py-4">
        {error && (
          <p role="alert" className="text-label text-danger" data-selectable>
            {error}
          </p>
        )}
        {note}
        <div className="flex justify-end gap-3">
          {aside && <div className="mr-auto">{aside}</div>}
          {onCancel && <Button onClick={onCancel}>Cancel</Button>}
          <Button type="submit" variant={destructive ? "destructive" : "primary"} pending={pending} disabled={disabled}>
            {submit}
          </Button>
        </div>
      </footer>
    </form>
  );
}
