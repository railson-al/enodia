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
        <AlertDialog.Content onCloseAutoFocus={returnFocus} className="fixed top-1/2 left-1/2 z-60 w-[min(440px,calc(100vw-32px))] -translate-x-1/2 -translate-y-1/2 rounded-pane border border-line bg-pane p-6 shadow-pop">
          <AlertDialog.Title className="text-title font-semibold tracking-tight">{request.title}</AlertDialog.Title>
          <AlertDialog.Description className="mt-2 text-body text-muted">{request.description}</AlertDialog.Description>
          {request.preview !== undefined && (
            <pre className="mt-4 max-h-56 overflow-auto rounded-control border border-line bg-side p-3 font-mono text-label whitespace-pre-wrap" data-selectable>
              {request.preview}
            </pre>
          )}
          {request.previewNote && <p className="mt-2 text-body text-warning">{request.previewNote}</p>}
          <div className="mt-6 flex justify-end gap-3">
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
    <div role="status" aria-live="polite" className="fixed right-5 bottom-5 z-50 flex w-80 flex-col gap-2">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={cn(
            "flex animate-rise items-start gap-2 rounded-pane border bg-pane p-2 pl-4 text-body shadow-pop",
            toast.tone === "error" ? "border-danger" : "border-line",
          )}
        >
          <p className="min-w-0 flex-1 py-1.5 break-words">
            {toast.tone === "error" && <span className="text-danger">Error: </span>}
            {toast.message}
          </p>
          <IconButton label="Dismiss" onClick={() => dismiss(toast.id)}>
            <IconX size={16} aria-hidden />
          </IconButton>
        </div>
      ))}
    </div>
  );
}
