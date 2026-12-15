import {
  IconArrowRight, IconCopy, IconFolder, IconFolderMinus, IconKey, IconLayout, IconMessageQuestion, IconPassword,
  IconPlugConnected, IconPlus, IconRoute, IconServer2, IconServerCog, type TablerIcon,
} from "@tabler/icons-react";
import { useId, useState, type ReactNode } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { SegmentedField, SelectField, TextArea, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { AddIdentity } from "@/features/identities/AddIdentity";
import { copyPublicKey } from "@/features/identities/actions";
import { ipc } from "@/services/ipc";
import { confirm } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import type { Host, HostDraft, Identity } from "@/types";
import { AppearanceButton } from "./Appearance";

const NONE = "";

const SESSION_HINTS: Record<HostDraft["session_mode"], string | undefined> = {
  direct: undefined,
  tmux: "Keeps running on the host after you disconnect. tmux must be installed there.",
  relay: "Your server forwards the encrypted connection and cannot read it. The server must allow this host.",
  managed: "Keeps running on your server, which can read the session. Another of your devices can continue it.",
};

interface Props {
  host?: Host;
  groupId?: string | null;
  onClose: () => void;
}

export function HostDialog({ host, groupId = null, onClose }: Props) {
  const { groups, identities } = useLibrary();
  const [draft, setDraft] = useState<HostDraft>(
    host ?? {
      id: null, name: "", address: "", port: 22, username: "", identity_id: null,
      group_id: groupId, tags: [], notes: "", session_mode: "direct", icon: null, color: null,
    },
  );
  const [port, setPort] = useState(String(draft.port));
  const [tags, setTags] = useState(draft.tags.join(", "));
  const { pending, error, run } = useAction();

  // Each way to sign in remembers its own choice, so trying the other loses nothing.
  const saved = identities.find(({ id }) => id === draft.identity_id);
  const [auth, setAuth] = useState<Identity["kind"]>(saved?.kind ?? "password");
  const [chosen, setChosen] = useState({ password: draft.identity_id, key: draft.identity_id });
  const [adding, setAdding] = useState(false);
  const usable = identities.filter(({ kind }) => kind === auth);
  const identity = usable.find(({ id }) => id === chosen[auth]);
  const choose = (id: string) => setChosen((current) => ({ ...current, [auth]: id || null }));
  const set = (patch: Partial<HostDraft>) => setDraft((current) => ({ ...current, ...patch }));
  const portNumber = Number(port);
  const portValid = /^\d+$/.test(port) && portNumber >= 1 && portNumber <= 65535;

  const chooseMode = async (session_mode: HostDraft["session_mode"]) => {
    if (session_mode === "managed" && draft.session_mode !== "managed") {
      const ok = await confirm({
        title: "Let your server open this session?",
        description:
          "SSH ends on your server. It receives the credential of this host when you connect, and whoever controls the server can read and change everything in the terminal. Use it only with a server you trust as much as this computer.",
        confirm: "Trust my server",
      });
      if (!ok) return;
    }
    set({ session_mode });
  };
  const save = () =>
    run(() => ipc.hosts.save({ ...draft, identity_id: identity?.id ?? null, port: portNumber, tags: tags.split(",") })).then((ok) => ok && onClose());

  return (
    <Dialog title={host ? "Edit host" : "New host"} onClose={onClose} className="w-[min(800px,calc(100vw-32px))]">
      <FormBody
        submit="Save"
        pending={pending}
        error={error?.message}
        disabled={!draft.address.trim() || !draft.username.trim() || !portValid || (auth === "key" && !identity)}
        onSubmit={save}
        onCancel={onClose}
      >
        <div className="grid gap-x-8 gap-y-5 min-[720px]:grid-cols-2">
          <div className="flex min-w-0 flex-col gap-5">
            <FormSection title="Host" icon={IconServer2}>
              <div className="flex gap-3">
                <TextField label="Address" className="flex-1" value={draft.address} onChange={(address) => set({ address })} />
                <TextField
                  label="Port"
                  className="w-20"
                  inputMode="numeric"
                  aria-invalid={!portValid}
                  value={port}
                  onChange={setPort}
                />
              </div>
              <TextField label="Username" value={draft.username} onChange={(username) => set({ username })} />
              <div className="flex items-start gap-2">
                <AppearanceButton value={draft} onChange={set} />
                <TextField
                  label="Name"
                  hint="Defaults to the address."
                  className="flex-1"
                  value={draft.name}
                  onChange={(name) => set({ name })}
                />
              </div>
            </FormSection>
            <FormSection title="Sign-in" icon={IconKey}>
              <SegmentedField
                label="Sign in with"
                value={auth}
                onChange={setAuth}
                options={[
                  { value: "password", label: "Password", icon: IconPassword },
                  { value: "key", label: "SSH key", icon: IconKey },
                ]}
              />
              {auth === "password" ? (
                <SelectField
                  key="password"
                  label="Password"
                  hint={identity ? undefined : "You can save it when you connect."}
                  value={identity?.id ?? NONE}
                  onChange={choose}
                  options={[
                    { value: NONE, label: "Ask when connecting", icon: IconMessageQuestion },
                    ...usable.map(({ id, name }) => ({ value: id, label: name, icon: IconPassword })),
                  ]}
                  actions={
                    <Button className="h-8" onClick={() => setAdding(true)}>
                      <IconPlus size={14} aria-hidden /> Save new
                    </Button>
                  }
                />
              ) : (
                <SelectField
                  key="key"
                  label="Key"
                  hint={keyHint(usable.length, identity)}
                  placeholder={usable.length ? "Choose a key" : "No keys yet"}
                  value={identity?.id ?? NONE}
                  onChange={choose}
                  options={usable.map(({ id, name }) => ({ value: id, label: name, icon: IconKey }))}
                  actions={
                    <>
                      {identity?.public_key && (
                        <IconButton label="Copy public key" className="size-8" onClick={() => void copyPublicKey(identity)}>
                          <IconCopy size={14} aria-hidden />
                        </IconButton>
                      )}
                      <Button className="h-8" onClick={() => setAdding(true)}>
                        <IconPlus size={14} aria-hidden /> New key
                      </Button>
                    </>
                  }
                />
              )}
            </FormSection>
          </div>
          <div className="flex min-w-0 flex-col gap-5">
            <FormSection title="Connection" icon={IconPlugConnected}>
              <SelectField
                label="Session"
                hint={SESSION_HINTS[draft.session_mode]}
                value={draft.session_mode}
                onChange={(mode) => void chooseMode(mode as HostDraft["session_mode"])}
                options={[
                  { value: "direct", label: "Direct SSH", icon: IconArrowRight },
                  { value: "tmux", label: "Direct SSH with tmux", icon: IconLayout },
                  { value: "relay", label: "SSH through your server (relay)", icon: IconRoute },
                  { value: "managed", label: "Managed by your server", icon: IconServerCog },
                ]}
              />
            </FormSection>
            <FormSection title="Organization" icon={IconFolder}>
              <SelectField
                label="Group"
                value={draft.group_id ?? NONE}
                onChange={(id) => set({ group_id: id || null })}
                options={[
                  { value: NONE, label: "No group", icon: IconFolderMinus },
                  ...groups.map(({ id, name }) => ({ value: id, label: name, icon: IconFolder })),
                ]}
              />
              <TextField label="Tags" hint="Separated by commas." value={tags} onChange={setTags} />
              <TextArea label="Notes" rows={5} value={draft.notes} onChange={(notes) => set({ notes })} />
            </FormSection>
          </div>
        </div>
      </FormBody>
      {adding && (
        <AddIdentity
          kind={auth}
          initialName={draft.name.trim() || draft.address.trim()}
          onCreated={(created) => void useLibrary.getState().refresh().then(() => choose(created.id))}
          onClose={() => setAdding(false)}
        />
      )}
    </Dialog>
  );
}

function keyHint(available: number, identity: Identity | undefined): string {
  if (identity) return identity.fingerprint ?? "";
  return available ? "Choose the key this host accepts." : "Create or import a key to continue.";
}

function FormSection({ title, icon: Icon, children }: { title: string; icon: TablerIcon; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <h3 id={id} className="flex items-center gap-2 border-b border-line pb-1.5 text-body font-medium">
        <Icon size={14} className="text-subtle" aria-hidden /> {title}
      </h3>
      {children}
    </section>
  );
}
