import { IconCopy, IconPlus } from "@tabler/icons-react";
import { useState } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { SegmentedField, SelectField, TextArea, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { AddIdentity } from "@/features/identities/AddIdentity";
import { copyPublicKey } from "@/features/identities/actions";
import { ipc, toError } from "@/services/ipc";
import { confirm } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import type { Environment, EnodiaError, Host, HostDraft, Identity } from "@/types";
import { AppearanceButton } from "./Appearance";
import { groupPath } from "./tree";

const NONE = "";

const SESSION_HINTS: Record<HostDraft["session_mode"], string | undefined> = {
  direct: undefined,
  tmux: "Keeps running on the host after you disconnect. tmux must be installed there.",
  relay: "Your server forwards the encrypted connection and cannot read it. The server must allow this host.",
  managed: "Keeps running on your server, which can read the session. Another of your devices can continue it.",
};

interface Props {
  host?: Host;
  /** Fills in a new host, such as one opened by address. */
  from?: Host;
  groupId?: string | null;
  onClose: () => void;
}

const EMPTY: HostDraft = {
  id: null, name: "", address: "", port: 22, username: "", identity_id: null, group_id: null, tags: [], notes: "",
  session_mode: "direct", environment: "none", icon: null, color: null,
};

export function HostDialog({ host, from, groupId = null, onClose }: Props) {
  const { groups, identities } = useLibrary();
  const [draft, setDraft] = useState<HostDraft>(host ?? (from ? { ...from, id: null } : { ...EMPTY, group_id: groupId }));
  const [port, setPort] = useState(String(draft.port));
  const [tags, setTags] = useState(draft.tags.join(", "));
  const { pending, error, run } = useAction();
  const [test, setTest] = useState<{ text: string; ok?: boolean } | null>(null);

  // Each way to sign in remembers its own choice, so trying the other loses nothing.
  const keys = identities.filter(({ kind }) => kind === "key");
  const saved = identities.find(({ id }) => id === draft.identity_id);
  const [auth, setAuth] = useState<Identity["kind"]>(saved?.kind ?? (!host && keys.length > 0 ? "key" : "password"));
  const [chosen, setChosen] = useState({
    password: draft.identity_id,
    key: draft.identity_id ?? (keys.length === 1 ? (keys[0]?.id ?? null) : null),
  });
  const [adding, setAdding] = useState(false);
  const usable = identities.filter(({ kind }) => kind === auth);
  const identity = usable.find(({ id }) => id === chosen[auth]);
  // A result belongs to the settings that were tested.
  const changed = <T,>(apply: (value: T) => void) => (value: T) => {
    setTest(null);
    apply(value);
  };
  const choose = changed((id: string) => setChosen((current) => ({ ...current, [auth]: id || null })));
  const set = changed((patch: Partial<HostDraft>) => setDraft((current) => ({ ...current, ...patch })));
  const portNumber = Number(port);
  const portValid = /^\d+$/.test(port) && portNumber >= 1 && portNumber <= 65535;
  const complete = draft.address.trim() !== "" && draft.username.trim() !== "" && portValid && (auth === "password" || identity !== undefined);
  const result = (): HostDraft => ({ ...draft, identity_id: identity?.id ?? null, port: portNumber, tags: tags.split(",") });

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
  const save = () => run(() => ipc.hosts.save(result())).then((ok) => ok && onClose());

  const [testing, setTesting] = useState(false);
  const tryConnection = async () => {
    setTesting(true);
    setTest({ text: "Connecting…" });
    const tested = await ipc.hosts.test(result()).then(
      (ms) => ({ text: `Connected in ${ms} ms.`, ok: true }),
      (caught: unknown) => ({ text: describeTest(toError(caught)) }),
    );
    setTesting(false);
    // Anything edited meanwhile already cleared the message.
    setTest((current) => current && tested);
  };

  const extra = draft.session_mode !== "direct" || tags !== "" || draft.notes !== "" || Boolean(draft.icon ?? draft.color);
  const [extraOpen] = useState(extra);

  return (
    <Dialog title={host ? "Edit host" : "New host"} onClose={onClose} sheet>
      <FormBody
        submit="Save"
        pending={pending}
        error={error?.message}
        disabled={!complete}
        onSubmit={save}
        note={test && <p role="status" className={`text-label ${test.ok ? "text-accent" : "text-muted"}`}>{test.text}</p>}
        aside={
          <Button
            pending={testing}
            disabled={!complete || draft.session_mode === "managed"}
            title={draft.session_mode === "managed" ? "Your server opens this connection, so it cannot be tested from here." : undefined}
            onClick={() => void tryConnection()}
          >
            Test connection
          </Button>
        }
      >
        <TextField label="Name" placeholder="Defaults to the address" value={draft.name} onChange={(name) => set({ name })} />
        <div className="flex gap-3">
          <TextField label="Address" placeholder="IP or domain" className="flex-1" value={draft.address} onChange={(address) => set({ address })} />
          <TextField label="Port" className="w-22" inputMode="numeric" aria-invalid={!portValid} value={port} onChange={changed(setPort)} />
        </div>
        <TextField label="Username" value={draft.username} onChange={(username) => set({ username })} />
        <SegmentedField
          label="Sign in with"
          value={auth}
          onChange={changed(setAuth)}
          options={[
            { value: "key", label: "SSH key" },
            { value: "password", label: "Password" },
          ]}
        />
        {auth === "password" ? (
          <SelectField
            key="password"
            label="Password"
            hint={identity ? undefined : "You can save it when you connect."}
            value={identity?.id ?? NONE}
            onChange={choose}
            options={[{ value: NONE, label: "Ask when connecting" }, ...usable.map(({ id, name }) => ({ value: id, label: name }))]}
            actions={
              <Button onClick={() => setAdding(true)}>
                <IconPlus size={16} aria-hidden /> Save new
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
            options={usable.map(({ id, name }) => ({ value: id, label: name }))}
            actions={
              <>
                {identity?.public_key && (
                  <IconButton label="Copy public key" className="size-10" onClick={() => void copyPublicKey(identity)}>
                    <IconCopy size={16} aria-hidden />
                  </IconButton>
                )}
                <Button onClick={() => setAdding(true)}>
                  <IconPlus size={16} aria-hidden /> New key
                </Button>
              </>
            }
          />
        )}
        <SelectField
          label="Group"
          value={draft.group_id ?? NONE}
          onChange={(id) => set({ group_id: id || null })}
          options={[{ value: NONE, label: "No group" }, ...groups.map(({ id }) => ({ value: id, label: groupPath(groups, id) }))]}
        />
        <SegmentedField<Environment>
          label="Environment"
          hint={
            draft.environment === "production"
              ? "Snippets ask for confirmation before they run here."
              : "In production, snippets ask for confirmation before they run."
          }
          value={draft.environment}
          onChange={(environment) => set({ environment })}
          options={[
            { value: "none", label: "None" },
            { value: "staging", label: "Staging" },
            { value: "production", label: "Production" },
          ]}
        />
        <details open={extraOpen} className="group border-t border-line pt-4">
          <summary className="rounded-row text-label font-medium">More options</summary>
          <div className="flex flex-col gap-4.5 pt-4.5">
            <SelectField
              label="Session"
              hint={SESSION_HINTS[draft.session_mode]}
              value={draft.session_mode}
              onChange={(mode) => void chooseMode(mode as HostDraft["session_mode"])}
              options={[
                { value: "direct", label: "Direct SSH" },
                { value: "tmux", label: "Direct SSH with tmux" },
                { value: "relay", label: "SSH through your server (relay)" },
                { value: "managed", label: "Managed by your server" },
              ]}
            />
            <AppearanceButton value={draft} onChange={set} />
            <TextField label="Tags" hint="Separated by commas." value={tags} onChange={setTags} />
            <TextArea label="Notes" rows={4} value={draft.notes} onChange={(notes) => set({ notes })} />
          </div>
        </details>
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

/** A test never trusts a key and never asks for a password, so these two are good news. */
function describeTest({ code, message }: EnodiaError): string {
  if (code === "host_key_unknown") return "The host answers. You review its fingerprint on the first connection, before signing in.";
  if (code === "credential_required") return "The host answers. It asks for the password when you connect.";
  return message;
}

function keyHint(available: number, identity: Identity | undefined): string {
  if (identity) return identity.fingerprint ?? "";
  return available ? "Choose the key this host accepts." : "Create or import a key to continue.";
}
