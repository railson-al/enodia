import { useState } from "react";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { SelectField, TextArea, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import type { Host, HostDraft } from "@/types";

const NONE = "";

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
      group_id: groupId, tags: [], notes: "", session_mode: "direct",
    },
  );
  const [port, setPort] = useState(String(draft.port));
  const [tags, setTags] = useState(draft.tags.join(", "));
  const { pending, error, run } = useAction();
  const set = (patch: Partial<HostDraft>) => setDraft((current) => ({ ...current, ...patch }));
  const portNumber = Number(port);
  const portValid = /^\d+$/.test(port) && portNumber >= 1 && portNumber <= 65535;

  const save = () =>
    run(() => ipc.hosts.save({ ...draft, port: portNumber, tags: tags.split(",") })).then((ok) => ok && onClose());

  return (
    <Dialog title={host ? "Edit host" : "New host"} onClose={onClose}>
      <FormBody
        submit="Save"
        pending={pending}
        error={error?.message}
        disabled={!draft.address.trim() || !draft.username.trim() || !portValid}
        onSubmit={save}
        onCancel={onClose}
      >
        <div className="flex gap-3">
          <TextField label="Address" className="flex-1" value={draft.address} onChange={(address) => set({ address })} />
          <TextField
            label="Port"
            className="w-24"
            inputMode="numeric"
            aria-invalid={!portValid}
            value={port}
            onChange={setPort}
          />
        </div>
        <TextField label="Username" value={draft.username} onChange={(username) => set({ username })} />
        <TextField
          label="Name"
          hint="Defaults to the address."
          value={draft.name}
          onChange={(name) => set({ name })}
        />
        <SelectField
          label="Identity"
          value={draft.identity_id ?? NONE}
          onChange={(id) => set({ identity_id: id || null })}
          options={[
            { value: NONE, label: "Ask for password" },
            ...identities.map(({ id, name, kind }) => ({ value: id, label: `${name} (${kind})` })),
          ]}
        />
        <SelectField
          label="Session"
          hint={draft.session_mode === "tmux" ? "Keeps running on the host after you disconnect. tmux must be installed there." : undefined}
          value={draft.session_mode}
          onChange={(mode) => set({ session_mode: mode as HostDraft["session_mode"] })}
          options={[
            { value: "direct", label: "Direct SSH" },
            { value: "tmux", label: "Direct SSH with tmux" },
          ]}
        />
        <SelectField
          label="Group"
          value={draft.group_id ?? NONE}
          onChange={(id) => set({ group_id: id || null })}
          options={[{ value: NONE, label: "No group" }, ...groups.map(({ id, name }) => ({ value: id, label: name }))]}
        />
        <TextField label="Tags" hint="Separated by commas." value={tags} onChange={setTags} />
        <TextArea label="Notes" value={draft.notes} onChange={(notes) => set({ notes })} />
      </FormBody>
    </Dialog>
  );
}
