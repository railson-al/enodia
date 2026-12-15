import { IconX } from "@tabler/icons-react";
import { Dialog as Radix } from "radix-ui";
import type { FormEvent, ReactNode } from "react";
import { Button, IconButton } from "./Button";
import { cn } from "./cn";
import { keepOpenOnTitleBar, OVERLAY } from "./overlay";
import { returnFocus } from "./returnFocus";

interface Props {
  title: string;
  description?: ReactNode;
  onClose: () => void;
  children: ReactNode;
  className?: string;
}

export function Dialog({ title, description, onClose, children, className }: Props) {
  return (
    <Radix.Root open onOpenChange={(open) => !open && onClose()}>
      <Radix.Portal>
        <Radix.Overlay className={cn(OVERLAY, "z-40")} />
        <Radix.Content
          onPointerDownOutside={keepOpenOnTitleBar}
          onCloseAutoFocus={returnFocus}
          {...(description ? {} : { "aria-describedby": undefined })}
          className={cn(
            "fixed top-1/2 left-1/2 z-40 flex max-h-[calc(100vh-48px)] w-[min(480px,calc(100vw-32px))] -translate-x-1/2 -translate-y-1/2 flex-col rounded-dialog border border-line bg-surface shadow-xl",
            className,
          )}
        >
          <header className="flex items-start justify-between gap-3 px-4 pt-4 pb-2">
            <div className="min-w-0">
              <Radix.Title className="text-panel font-medium">{title}</Radix.Title>
              {description && <Radix.Description className="mt-1 text-body text-muted">{description}</Radix.Description>}
            </div>
            <Radix.Close asChild>
              <IconButton label="Close">
                <IconX size={16} aria-hidden />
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
}

/** Form body and actions, shared by dialogs and full screens. */
export function FormBody({ submit, pending, error, onSubmit, onCancel, children, disabled, destructive }: FormProps) {
  const handle = (event: FormEvent) => {
    event.preventDefault();
    event.stopPropagation();
    if (!pending && !disabled) onSubmit();
  };
  return (
    <form onSubmit={handle} className="flex min-h-0 flex-col" noValidate>
      <div className="flex min-h-0 flex-col gap-3 overflow-y-auto px-4 py-2">{children}</div>
      {error && (
        <p role="alert" className="px-4 pt-1 text-body text-danger" data-selectable>
          {error}
        </p>
      )}
      <footer className="flex justify-end gap-2 px-4 pt-2 pb-4">
        {onCancel && <Button onClick={onCancel}>Cancel</Button>}
        <Button type="submit" variant={destructive ? "destructive" : "primary"} pending={pending} disabled={disabled}>
          {submit}
        </Button>
      </footer>
    </form>
  );
}
