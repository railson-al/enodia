import { IconArrowDown, IconArrowUp, IconX } from "@tabler/icons-react";
import { useMemo } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { ipc, toError } from "@/services/ipc";
import { notify } from "@/stores/dialogs";
import { isActive, useTransfers } from "@/stores/transfers";
import type { Transfer } from "@/types";
import { formatSize } from "./format";

const report = (work: Promise<unknown>) => work.catch((error: unknown) => notify(toError(error).message, "error"));

export function TransferQueue({ embedded = false }: { embedded?: boolean }) {
  const byId = useTransfers((s) => s.byId);
  const clear = useTransfers((s) => s.clear);
  const transfers = useMemo(
    () => Object.values(byId).sort((a, b) => Number(isActive(b)) - Number(isActive(a))),
    [byId],
  );
  if (transfers.length === 0) return embedded ? <p className="p-4 text-body text-muted">No transfers in this session.</p> : null;
  const active = transfers.filter(isActive).length;
  return (
    <section aria-label="Transfers" className={embedded ? "flex h-full flex-col" : "flex max-h-48 shrink-0 flex-col border-t border-line"}>
      <header className="flex h-10 shrink-0 items-center justify-between pr-2 pl-4">
        <h2 className="text-label font-medium">Transfers {active > 0 && `(${active} active)`}</h2>
        <Button variant="ghost" size="sm" disabled={active === transfers.length} onClick={() => void report(clear())}>
          Clear finished
        </Button>
      </header>
      <ul className="min-h-0 overflow-y-auto">
        {transfers.map((transfer) => (
          <Row key={transfer.id} transfer={transfer} />
        ))}
      </ul>
    </section>
  );
}

function Row({ transfer }: { transfer: Transfer }) {
  const { state, done, total, name, direction, id } = transfer;
  const percent = total ? Math.min(100, Math.round((done / total) * 100)) : null;
  const Icon = direction === "download" ? IconArrowDown : IconArrowUp;
  const retry = (overwrite: boolean) => void report(ipc.transfers.retry(id, overwrite));
  return (
    <li className="flex items-center min-h-10 gap-3 border-t border-line py-1 pr-2 pl-4 text-body">
      <Icon size={16} className="shrink-0 text-muted" role="img" aria-label={direction === "download" ? "Download" : "Upload"} />
      <span className="min-w-0 flex-1 truncate" title={transfer.remote}>
        {name}
      </span>
      {state.status === "running" && (
        <>
          <progress aria-label={`Progress of ${name}`} value={percent ?? undefined} max={100} className="h-1.5 w-32 accent-(--accent)" />
          <span className="w-36 text-right text-label text-muted">
            {formatSize(done)} {total !== null && `of ${formatSize(total)}`}
          </span>
        </>
      )}
      {state.status === "queued" && <span className="text-muted">Waiting</span>}
      {state.status === "completed" && <span className="text-accent">Completed, {formatSize(done)}</span>}
      {state.status === "cancelled" && <span className="text-muted">Cancelled</span>}
      {state.status === "failed" && (
        <span role="alert" className="truncate text-danger">
          {state.error.message}
        </span>
      )}
      {isActive(transfer) ? (
        <IconButton label={`Cancel ${name}`} onClick={() => void report(ipc.transfers.cancel(id))}>
          <IconX size={16} aria-hidden />
        </IconButton>
      ) : state.status === "failed" && state.error.code === "already_exists" ? (
        <Button size="sm" onClick={() => retry(true)}>Replace</Button>
      ) : state.status !== "completed" ? (
        <Button size="sm" onClick={() => retry(false)}>Retry</Button>
      ) : null}
    </li>
  );
}
