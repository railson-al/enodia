import { useState } from "react";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { SecretField, SelectField, TextArea, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import type { Identity } from "@/types";

type Method = "generate" | "file" | "paste" | "password";

const METHODS: { value: Method; label: string; kind: Identity["kind"] }[] = [
  { value: "generate", label: "Generate Ed25519 key", kind: "key" },
  { value: "file", label: "Import private key from file", kind: "key" },
  { value: "paste", label: "Paste private key", kind: "key" },
  { value: "password", label: "Password", kind: "password" },
];

interface Props {
  /** Offers only this kind, when the place that asks can use no other. */
  kind?: Identity["kind"];
  initialName?: string;
  onCreated?: (identity: Identity) => void;
  onClose: () => void;
}

export function AddIdentity({ kind, initialName = "", onCreated, onClose }: Props) {
  const methods = METHODS.filter((method) => !kind || method.kind === kind);
  const [method, setMethod] = useState<Method>(kind === "password" ? "password" : "generate");
  const [name, setName] = useState(initialName);
  const [secret, setSecret] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const { pending, error, run } = useAction();
  const importing = method === "file" || method === "paste";

  const create = () => {
    if (method === "generate") return ipc.identities.generate(name);
    if (method === "password") return ipc.identities.addPassword(name, secret);
    if (method === "paste") return ipc.identities.import(name, secret, passphrase || null);
    return ipc.identities.importFile(name, passphrase || null);
  };
  const save = () =>
    run(async () => {
      const identity = await create();
      if (!identity) return;
      setSecret("");
      setPassphrase("");
      onCreated?.(identity);
      onClose();
    });

  return (
    <Dialog title={kind === "key" ? "New key" : kind === "password" ? "Save a password" : "Add identity"} onClose={onClose}>
      <FormBody
        submit={method === "generate" ? "Generate key" : method === "file" ? "Choose file…" : "Save"}
        pending={pending}
        error={error?.message}
        disabled={!name.trim() || ((method === "paste" || method === "password") && !secret)}
        onSubmit={save}
        onCancel={onClose}
      >
        <TextField label="Identity name" value={name} onChange={setName} />
        {methods.length > 1 && (
          <SelectField
            label="Type"
            value={method}
            onChange={(value) => {
              setMethod(value as Method);
              setSecret("");
            }}
            options={methods}
          />
        )}
        {method === "password" && <SecretField label="Password" value={secret} onChange={setSecret} />}
        {method === "paste" && <TextArea label="Private key" mono rows={6} value={secret} onChange={setSecret} />}
        {importing && (
          <SecretField
            label="Key passphrase"
            hint="Only for protected keys. It is stored in the vault."
            value={passphrase}
            onChange={setPassphrase}
          />
        )}
      </FormBody>
    </Dialog>
  );
}
