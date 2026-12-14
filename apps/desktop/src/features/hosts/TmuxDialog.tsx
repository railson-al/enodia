import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { formatDate } from "@/features/sftp/format";
import { ConnectGate } from "@/features/sftp/ConnectGate";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useWorkspace } from "@/stores/workspace";
import type { EnodiaError, Host, TmuxSession } from "@/types";

export function TmuxDialog({ host, onClose }: { host: Host; onClose: () => void }) {
  const [sessions, setSessions] = useState<TmuxSession[] | null>(null);
  const [error, setError] = useState<EnodiaError | null>(null);
  const [pending, setPending] = useState(true);
  const load = useCallback(
    (password: string | null) =>
      ipc.tmux
        .list(host.id, password)
        .then(
          (found) => {
            setSessions(found);
            setError(null);
          },
          (caught: unknown) => setError(toError(caught)),
        )
        .finally(() => setPending(false)),
    [host.id],
  );
  useEffect(() => void load(null), [load]);

  const attach = (session: TmuxSession) => {
    useWorkspace.getState().openTab(host.name, { type: "host", host_id: host.id, tmux: session.name });
    onClose();
  };
  const end = async (session: TmuxSession) => {
    const ok = await confirm({
      title: "End this tmux session?",
      description: "Programs running in it are stopped on the host.",
      confirm: "End session",
      destructive: true,
    });
    if (!ok) return;
    try {
      await ipc.tmux.end(host.id, session.name);
    } catch (caught) {
      notify(toError(caught).message, "error");
    }
    void load(null);
  };

  return (
    <Dialog title={`tmux sessions on ${host.name}`} description="Only sessions started by Enodia are listed." onClose={onClose}>
      <div className="min-h-32 overflow-y-auto px-4 pb-4">
        {error ? (
          <ConnectGate
            error={error}
            pending={pending}
            onConnect={(password) => {
              setPending(true);
              void load(password);
            }}
            onCancel={onClose}
          />
        ) : !sessions ? (
          <p className="text-body text-muted">Connecting…</p>
        ) : sessions.length === 0 ? (
          <p className="py-6 text-center text-body text-muted">No sessions are running.</p>
        ) : (
          <ul className="rounded-control border border-line">
            {sessions.map((session) => (
              <li key={session.name} className="flex items-center gap-2 border-b border-line px-3 py-1.5 text-body last:border-0">
                <div className="min-w-0 flex-1">
                  <p className="truncate font-mono text-label">{session.name}</p>
                  <p className="text-meta text-subtle">
                    Started {formatDate(session.created)}
                    {session.attached && ", attached"}
                  </p>
                </div>
                <Button onClick={() => void end(session)}>End</Button>
                <Button variant="primary" onClick={() => attach(session)}>
                  Attach
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Dialog>
  );
}
