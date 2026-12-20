import { useState } from "react";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { SelectField, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import type { Group } from "@/types";
import { groupPath, validParents } from "./tree";

export function GroupDialog({ group, onClose }: { group?: Group; onClose: () => void }) {
  const groups = useLibrary((s) => s.groups);
  const [name, setName] = useState(group?.name ?? "");
  const [parent, setParent] = useState(group?.parent_id ?? "");
  const { pending, error, run } = useAction();
  const save = () =>
    run(() =>
      ipc.groups.save({
        id: group?.id ?? crypto.randomUUID(),
        name,
        parent_id: parent || null,
        sort_order: group?.sort_order ?? groups.length,
      }),
    ).then((ok) => ok && onClose());
  return (
    <Dialog title={group ? "Edit group" : "New group"} onClose={onClose}>
      <FormBody submit="Save" pending={pending} error={error?.message} disabled={!name.trim()} onSubmit={save} onCancel={onClose}>
        <TextField label="Group name" value={name} onChange={setName} />
        <SelectField
          label="Parent group"
          value={parent}
          onChange={setParent}
          options={[
            { value: "", label: "None" },
            ...validParents(groups, group?.id ?? null).map((g) => ({ value: g.id, label: groupPath(groups, g.id) })),
          ]}
        />
      </FormBody>
    </Dialog>
  );
}
