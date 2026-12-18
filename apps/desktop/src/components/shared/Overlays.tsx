import { IconX } from "@tabler/icons-react";
import { AlertDialog } from "radix-ui";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { OVERLAY } from "@/components/ui/overlay";
import { returnFocus } from "@/components/ui/returnFocus";
import { useDialogs } from "@/stores/dialogs";

export function ConfirmDialog() {
  const request = useDialogs((s) => s.confirm);
  const answer = useDialogs((s) => s.answer);
  if (!request) return null;
  return (
    <AlertDialog.Root open onOpenChange={(open) => !open && answer(false)}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={cn(OVERLAY, "z-60")} />
        <AlertDialog.Content onCloseAutoFocus={returnFocus} className="fixed top-1/2 left-1/2 z-60 w-[min(440px,calc(100vw-32px))] -translate-x-1/2 -translate-y-1/2 rounded-dialog border border-line bg-surface p-4 shadow-xl">
          <AlertDialog.Title className="text-panel font-medium">{request.title}</AlertDialog.Title>
          <AlertDialog.Description className="mt-1 text-body text-muted">{request.description}</AlertDialog.Description>
          {request.preview !== undefined && (
            <pre className="mt-3 max-h-56 overflow-auto rounded-control border border-line bg-bg p-2 font-mono text-label whitespace-pre-wrap" data-selectable>
              {request.preview}
            </pre>
          )}
          {request.previewNote && <p className="mt-2 text-body text-warning">{request.previewNote}</p>}
          <div className="mt-4 flex justify-end gap-2">
            {/* Radix focuses Cancel first, so Enter never destroys by accident. */}
            <AlertDialog.Cancel asChild>
              <Button>Cancel</Button>
            </AlertDialog.Cancel>
            <Button variant={request.destructive ? "destructive" : "primary"} onClick={() => answer(true)}>
              {request.confirm}
            </Button>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}

export function Toasts() {
  const toasts = useDialogs((s) => s.toasts);
  const dismiss = useDialogs((s) => s.dismiss);
  return (
    <div role="status" aria-live="polite" className="fixed right-3 bottom-8 z-50 flex w-80 flex-col gap-2">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={cn(
            "flex items-start gap-2 rounded-menu border bg-raised p-2 pl-3 text-body shadow-lg",
            toast.tone === "error" ? "border-danger" : "border-line",
          )}
        >
          <p className="min-w-0 flex-1 py-1 break-words">
            {toast.tone === "error" && <span className="text-danger">Error: </span>}
            {toast.message}
          </p>
          <IconButton label="Dismiss" onClick={() => dismiss(toast.id)}>
            <IconX size={14} aria-hidden />
          </IconButton>
        </div>
      ))}
    </div>
  );
}
