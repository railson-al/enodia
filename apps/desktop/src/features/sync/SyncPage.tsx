import { IconAlertCircle, IconCircleCheck, IconDeviceDesktop, IconRefresh } from "@tabler/icons-react";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { Section } from "@/components/shared/Section";
import { Button } from "@/components/ui/Button";
import { formatDate } from "@/features/sftp/format";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useSync } from "@/stores/sync";
import { useUi } from "@/stores/ui";
import { useWorkspace } from "@/stores/workspace";
import type { Device, EnodiaError, ManagedSession, ServerStatus } from "@/types";
import { Conflicts } from "./Conflicts";
import { Direct } from "./Direct";
import { DirectDialog, InviteDialog, JoinDialog, PairingDialog, SetupDialog } from "./PairingDialogs";

const failed = (error: unknown) => notify(toError(error).message, "error");

export function SyncPage() {
  const overview = useSync((s) => s.overview);
  const pairing = useSync((s) => s.pairing);
  const [dialog, setDialog] = useState<"setup" | "direct" | "join" | null>(null);
  const refresh = useSync((s) => s.refresh);
  useEffect(() => void refresh(), [refresh]);
  if (!overview) return <p className="p-6 text-body text-muted">Loading…</p>;

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex max-w-2xl flex-col gap-8 p-6">
        <h1 className="text-screen font-medium">Sync &amp; Devices</h1>
        {overview.revoked && (
          <Notice tone="danger">
            This device was revoked by another one. It keeps what it already had but gets nothing new. Turn sync off here
            and pair again to come back.
          </Notice>
        )}
        {overview.enabled ? (
          <>
            <Conflicts />
            {overview.server && <Server server={overview.server} />}
            {!overview.revoked && <Direct status={overview.peers} devices={overview.devices} />}
            <Devices devices={overview.devices} canChange={!overview.revoked} canAdd={overview.server !== null || overview.peers !== null} />
            {overview.server?.managed_sessions && <ManagedSessions />}
            {!overview.server && !overview.revoked && (
              <Section title="Server">
                <p className="text-body text-muted">
                  Your own server keeps changes for devices that are never on at the same time.
                </p>
                <div>
                  <Button onClick={() => setDialog("setup")}>Connect to a new server…</Button>
                </div>
              </Section>
            )}
            <TurnOff />
          </>
        ) : (
          <Section title="Sync">
            <p className="text-body text-muted">
              Enodia works only on this computer until you decide otherwise. To share hosts, identities and snippets
              between your computers, run your own Enodia server or let your devices talk to each other. Everything is
              encrypted before it leaves this device, and a server cannot read it.
            </p>
            <div className="flex flex-wrap gap-2">
              <Button variant="primary" onClick={() => setDialog("setup")}>Connect to a new server…</Button>
              <Button onClick={() => setDialog("direct")}>Sync without a server…</Button>
              <Button onClick={() => setDialog("join")}>Join my other device…</Button>
            </div>
          </Section>
        )}
      </div>
      {dialog === "direct" && <DirectDialog onClose={() => setDialog(null)} />}
      {dialog === "setup" && <SetupDialog named={overview.enabled} onClose={() => setDialog(null)} />}
      {dialog === "join" && pairing.step === "idle" && <JoinDialog onClose={() => setDialog(null)} />}
      {pairing.step !== "idle" && (
        <PairingDialog
          state={pairing}
          onClose={() => {
            setDialog(null);
            void ipc.pairing.cancel().catch(failed);
          }}
        />
      )}
    </div>
  );
}

function Notice({ tone, children }: { tone: "warning" | "danger"; children: ReactNode }) {
  return (
    <p role="status" className={`flex items-start gap-2 rounded-control border p-3 text-body ${tone === "danger" ? "border-danger" : "border-warning"}`}>
      <IconAlertCircle size={16} className={`mt-0.5 shrink-0 ${tone === "danger" ? "text-danger" : "text-warning"}`} aria-hidden />
      <span>{children}</span>
    </p>
  );
}

function describeError(error: EnodiaError): string {
  return error.code === "authentication_failed"
    ? "Your server does not accept this device. If it was revoked, turn sync off here and pair it again. Your library stays on this computer."
    : `${error.message} Your changes are saved here and will sync later.`;
}

function Server({ server }: { server: ServerStatus }) {
  const sync = () => void ipc.sync.now().catch(() => {});
  return (
    <Section title="Server">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <p className="truncate text-body" data-selectable>{server.url}</p>
          <p role="status" className={`text-label ${server.error ? "text-danger" : "text-muted"}`}>
            {server.syncing
              ? "Syncing…"
              : server.error
                ? describeError(server.error)
                : server.last_synced_at
                  ? `Last synced ${formatDate(server.last_synced_at)}`
                  : "Not synced yet"}
          </p>
        </div>
        <Button pending={server.syncing} onClick={sync}>
          {!server.syncing && <IconRefresh size={14} aria-hidden />} Sync now
        </Button>
      </div>
      {server.rejected > 0 && (
        <Notice tone="warning">
          {server.rejected === 1 ? "1 change was refused" : `${server.rejected} changes were refused`} because it was
          altered, repeated or came from a revoked device. Nothing in your library was touched.
        </Notice>
      )}
      {server.rewound && (
        <Notice tone="warning">
          The server lost recent data, for example after restoring a backup. This device sent its copy again. If you did
          not restore the server, check it.
        </Notice>
      )}
      {server.waiting > 0 && (
        <p className="text-label text-muted">
          {server.waiting} {server.waiting === 1 ? "change waits" : "changes wait"} for another device to sync or for a
          newer version of Enodia.
        </p>
      )}
      <ul className="flex flex-col gap-2 text-body">
        <Feature on title="Sync Only" text="Stores encrypted changes. The server cannot read them." />
        <Feature
          on={server.relay}
          title="Relay"
          text="Forwards SSH to the hosts you listed on the server. SSH stays encrypted between this computer and the host."
        />
        <Feature
          on={server.managed_sessions}
          title="Managed Sessions"
          text="Keeps sessions open on the server, which receives the credential and can read the terminal. Chosen host by host."
        />
      </ul>
    </Section>
  );
}

function Feature({ on, title, text }: { on: boolean; title: string; text: string }) {
  return (
    <li className="flex items-start gap-2">
      {on ? <IconCircleCheck size={14} className="mt-0.5 shrink-0 text-success" aria-hidden /> : <span className="w-3.5 shrink-0" />}
      <span>
        {title} <span className="text-label text-subtle">({on ? "available" : "off on this server"})</span>
        <span className="block text-label text-muted">{text}</span>
      </span>
    </li>
  );
}

function Devices({ devices, canChange, canAdd }: { devices: Device[]; canChange: boolean; canAdd: boolean }) {
  const needsPassword = useLibrary((s) => s.vault?.has_password ?? true);
  const [inviting, setInviting] = useState(false);
  const invite = () => (needsPassword ? setInviting(true) : void ipc.pairing.invite(null).catch(failed));
  const revoke = async (device: Device) => {
    const ok = await confirm({
      title: `Revoke ${device.name}?`,
      description:
        "It gets no new changes and its own are refused. What it already downloaded cannot be erased: if the device was lost, also change the passwords and keys it had.",
      confirm: "Revoke device",
      destructive: true,
    });
    if (ok) await ipc.sync.revoke(device.id).catch(failed);
  };
  return (
    <Section title="Devices">
      <ul className="rounded-control border border-line">
        {devices.map((device) => (
          <li key={device.id} className="flex h-10 items-center gap-2 border-b border-line pr-1.5 pl-3 text-body last:border-0">
            <IconDeviceDesktop size={14} className="shrink-0 text-muted" aria-hidden />
            <span className={`min-w-0 flex-1 truncate ${device.revoked ? "text-subtle" : ""}`}>{device.name}</span>
            {device.is_this && <span className="text-label text-muted">This device</span>}
            {device.revoked && <span className="text-label text-danger">Revoked</span>}
            {!device.is_this && !device.revoked && canChange && (
              <Button aria-label={`Revoke ${device.name}`} onClick={() => void revoke(device)}>Revoke</Button>
            )}
          </li>
        ))}
      </ul>
      {canChange && canAdd && (
        <div>
          <Button onClick={invite}>Add a device…</Button>
        </div>
      )}
      {inviting && <InviteDialog onClose={() => setInviting(false)} />}
    </Section>
  );
}

function ManagedSessions() {
  const [sessions, setSessions] = useState<ManagedSession[] | null>(null);
  const [error, setError] = useState<EnodiaError | null>(null);
  const hosts = useLibrary((s) => s.hosts);
  const load = useCallback(
    () =>
      ipc.managed.list().then(
        (found) => {
          setSessions(found);
          setError(null);
        },
        (caught: unknown) => setError(toError(caught)),
      ),
    [],
  );
  useEffect(() => void load(), [load]);

  const end = async (session: ManagedSession) => {
    const ok = await confirm({
      title: `End ${session.title}?`,
      description: "Programs running in it are stopped, for every device.",
      confirm: "End session",
      destructive: true,
    });
    if (!ok) return;
    await ipc.managed.end(session.id).catch(failed);
    void load();
  };
  const attach = (session: ManagedSession) => {
    const host = hosts.find((h) => h.address === session.target.host && h.port === session.target.port && h.username === session.username);
    if (!host) return notify("The host of this session is not in your library.", "error");
    useWorkspace.getState().openTab(host.name, { type: "host", host_id: host.id, managed: session.id });
    useUi.setState({ view: "hosts" });
  };

  return (
    <Section title="Sessions on your server">
      {error ? (
        <p role="alert" className="text-body text-danger">{error.message}</p>
      ) : !sessions ? (
        <p className="text-body text-muted">Loading…</p>
      ) : sessions.length === 0 ? (
        <p className="text-body text-muted">No sessions are running. They end when the server restarts.</p>
      ) : (
        <ul className="rounded-control border border-line">
          {sessions.map((session) => (
            <li key={session.id} className="flex items-center gap-2 border-b border-line px-3 py-1.5 text-body last:border-0">
              <div className="min-w-0 flex-1">
                <p className="truncate">{session.title}</p>
                <p className="truncate text-meta text-subtle">
                  {session.username}@{session.target.host}:{session.target.port},{" "}
                  {session.expires_in_seconds === null
                    ? `${session.attached} attached`
                    : `ends in ${Math.max(1, Math.round(session.expires_in_seconds / 3600))} h without use`}
                </p>
              </div>
              <Button onClick={() => void end(session)}>End</Button>
              <Button variant="primary" onClick={() => attach(session)}>Attach</Button>
            </li>
          ))}
        </ul>
      )}
      <div>
        <Button variant="ghost" onClick={() => void load()}>Refresh</Button>
      </div>
    </Section>
  );
}

function TurnOff() {
  const turnOff = async () => {
    const ok = await confirm({
      title: "Turn sync off on this device?",
      description:
        "Your library stays on this computer and stops receiving changes. To sync again you pair this device as a new one. Unresolved conflicts keep the version in use here.",
      confirm: "Turn off sync",
      destructive: true,
    });
    if (ok) await ipc.sync.disable().catch(failed);
  };
  return (
    <Section title="Leave">
      <div>
        <Button onClick={() => void turnOff()}>Turn off sync…</Button>
      </div>
    </Section>
  );
}
