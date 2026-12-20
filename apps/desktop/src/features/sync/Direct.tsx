import { IconAlertCircle, IconCircleCheck, IconCircleDashed, IconLoader2 } from "@tabler/icons-react";
import { useState } from "react";
import { Section } from "@/components/shared/Section";
import { Button } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { formatDate } from "@/features/sftp/format";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import type { Device, PeerInfo, PeersStatus } from "@/types";
import { DirectDialog } from "./PairingDialogs";

const failed = (error: unknown) => notify(toError(error).message, "error");

/** Sync between devices without a server. */
export function Direct({ status, devices }: { status: PeersStatus | null; devices: Device[] }) {
  const [enabling, setEnabling] = useState(false);
  const [editing, setEditing] = useState<PeerInfo | "relay" | null>(null);
  const name = (id: string) => devices.find((device) => device.id === id)?.name ?? "Device";
  if (!status) {
    return (
      <Section title="Direct sync">
        <p className="text-body text-muted">
          Your devices can also exchange changes with each other while both are on. Direct sync is off on this device.
        </p>
        <div>
          <Button onClick={() => setEnabling(true)}>Turn on direct sync…</Button>
        </div>
        {enabling && <DirectDialog named onClose={() => setEnabling(false)} />}
      </Section>
    );
  }
  const turnOff = async () => {
    const ok = await confirm({
      title: "Turn direct sync off?",
      description: "This device closes its network port and forgets where the others are. It stays in your group.",
      confirm: "Turn off",
    });
    if (ok) await ipc.sync.disableDirect().catch(failed);
  };
  return (
    <Section title="Direct sync">
      {status.error ? (
        <p role="alert" className="text-body text-danger">{status.error.message}</p>
      ) : (
        <p className="text-body text-muted" data-selectable>
          This device answers at <span className="font-mono text-label text-text">{status.address || "…"}</span>
        </p>
      )}
      {status.peers.length > 0 && (
        <ul aria-label="Direct connections" className="rounded-control border border-line">
          {status.peers.map((peer) => (
            <li key={peer.id} className="flex items-center gap-3 border-b border-line py-2 pr-2 pl-4 text-body last:border-0">
              <PeerIcon peer={peer} />
              <div className="min-w-0 flex-1">
                <p className="truncate">{name(peer.id)}</p>
                <p className="text-label text-muted">{describePeer(peer)}</p>
                {peer.rejected > 0 && (
                  <p className="text-label text-warning">
                    {peer.rejected} {peer.rejected === 1 ? "change was" : "changes were"} refused because it was altered,
                    repeated or came from a revoked device.
                  </p>
                )}
              </div>
              <Button size="sm" aria-label={`Address of ${name(peer.id)}`} onClick={() => setEditing(peer)}>Address…</Button>
            </li>
          ))}
        </ul>
      )}
      <p className="text-label text-muted">
        {status.relay ? (
          <>
            When devices cannot reach each other, the relay <span data-selectable>{status.relay}</span> forwards their
            traffic. It sees which devices talk and when, not what they say.
          </>
        ) : (
          "Devices on different networks need a route between them, such as a VPN, or a relay you run. None is used by default."
        )}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => void ipc.sync.now().catch(failed)}>Try all now</Button>
        <Button onClick={() => setEditing("relay")}>Relay…</Button>
        <Button onClick={() => void turnOff()}>Turn off direct sync…</Button>
      </div>
      {editing === "relay" && (
        <PlaceDialog
          title="Relay"
          description="Optional. An Iroh relay that you run or trust, used by every device that sets the same one."
          label="Relay address"
          hint="For example https://relay.example.com. Leave empty to use none."
          initial={status.relay ?? ""}
          save={(text) => ipc.sync.setRelay(text.trim() || null)}
          onClose={() => setEditing(null)}
        />
      )}
      {editing !== null && editing !== "relay" && (
        <PlaceDialog
          title={`Address of ${name(editing.id)}`}
          description="Devices learn each other’s address when they meet. Enter one if it changed while they were apart."
          label="Address"
          hint="The one it shows under Direct sync, for example 192.168.0.10:41000."
          initial={editing.address}
          save={(text) => ipc.sync.setAddress(editing.id, text)}
          onClose={() => setEditing(null)}
        />
      )}
    </Section>
  );
}

function PeerIcon({ peer }: { peer: PeerInfo }) {
  if (peer.connected && peer.syncing) return <IconLoader2 size={16} className="shrink-0 animate-spin text-muted" aria-hidden />;
  if (peer.connected) return <IconCircleCheck size={16} className="shrink-0 text-accent" aria-hidden />;
  if (peer.error?.code === "permission_denied") return <IconAlertCircle size={16} className="shrink-0 text-danger" aria-hidden />;
  return <IconCircleDashed size={16} className="shrink-0 text-muted" aria-hidden />;
}

export function describePeer(peer: PeerInfo): string {
  const last = peer.last_synced_at ? ` Last synced ${formatDate(peer.last_synced_at)}.` : "";
  if (peer.connected) return `Connected.${last}`;
  if (peer.unknown) return "Waiting for this device to connect. Its address is not known yet.";
  if (!peer.error) return "Connecting…";
  if (peer.error.code === "unreachable" || peer.error.code === "disconnected") {
    return `Peer unreachable. Local changes are saved and will sync when connected.${last}`;
  }
  return `${peer.error.message}${last}`;
}

interface PlaceProps {
  title: string;
  description: string;
  label: string;
  hint: string;
  initial: string;
  save: (text: string) => Promise<unknown>;
  onClose: () => void;
}

function PlaceDialog({ title, description, label, hint, initial, save, onClose }: PlaceProps) {
  const [text, setText] = useState(initial);
  const { pending, error, run } = useAction();
  return (
    <Dialog title={title} description={description} onClose={onClose}>
      <FormBody submit="Save" pending={pending} error={error?.message} onSubmit={() => void run(() => save(text)).then((ok) => ok && onClose())} onCancel={onClose}>
        <TextField label={label} hint={hint} value={text} onChange={setText} />
      </FormBody>
    </Dialog>
  );
}
