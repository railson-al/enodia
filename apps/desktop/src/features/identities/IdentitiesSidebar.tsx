import { IconKey, IconPassword, IconPlus } from "@tabler/icons-react";
import { useState } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { SidebarHeader } from "@/components/shared/SidebarHeader";
import { Button, IconButton } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { SecretField, TextField } from "@/components/ui/Field";
import { ActionMenu, ContextActions, type MenuItem } from "@/components/ui/Menu";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import type { Identity } from "@/types";
import { copyPublicKey } from "./actions";
import { AddIdentity } from "./AddIdentity";

export function IdentitiesSidebar() {
  const identities = useLibrary((s) => s.identities);
  const [adding, setAdding] = useState(false);
  const [renaming, setRenaming] = useState<Identity | null>(null);
  const [exporting, setExporting] = useState<Identity | null>(null);

  const remove = async (identity: Identity) => {
    const ok = await confirm({
      title: `Delete ${identity.name}?`,
      description:
        identity.host_count > 0
          ? `${identity.host_count} host(s) use it and will ask for a password instead. This cannot be undone.`
          : "The credential is removed from the vault. This cannot be undone.",
      confirm: "Delete identity",
      destructive: true,
    });
    if (ok) await ipc.identities.remove(identity.id).catch((e: unknown) => notify(toError(e).message, "error"));
  };

  const menuFor = (identity: Identity): MenuItem[] => [
    ...(identity.kind === "key"
      ? [
          { label: "Copy public key", onSelect: () => void copyPublicKey(identity) },
          { label: "Export private key…", onSelect: () => setExporting(identity) },
        ]
      : []),
    { label: "Rename", onSelect: () => setRenaming(identity) },
    { label: "Delete", destructive: true, onSelect: () => void remove(identity) },
  ];

  return (
    <>
      <SidebarHeader title="Identities">
        <IconButton label="Add identity" onClick={() => setAdding(true)}>
          <IconPlus size={16} aria-hidden />
        </IconButton>
      </SidebarHeader>
      {identities.length === 0 ? (
        <EmptyState icon={IconKey} title="No identities yet" description="Generate a key or save a password to reuse across hosts.">
          <Button variant="primary" onClick={() => setAdding(true)}>
            Add identity
          </Button>
        </EmptyState>
      ) : (
        <ul className="min-h-0 flex-1 overflow-y-auto py-1">
          {identities.map((identity) => {
            const items = menuFor(identity);
            return (
              <ContextActions key={identity.id} items={items}>
                <li className="flex items-start gap-2 py-1.5 pr-1 pl-3 hover:bg-raised data-[state=open]:bg-raised">
                  {identity.kind === "key" ? (
                    <IconKey size={14} className="mt-0.5 shrink-0 text-subtle" aria-label="Key" />
                  ) : (
                    <IconPassword size={14} className="mt-0.5 shrink-0 text-subtle" aria-label="Password" />
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-body">{identity.name}</p>
                    <p className="truncate text-meta text-subtle" title={identity.fingerprint ?? undefined} data-selectable>
                      {identity.fingerprint ? `${identity.algorithm} ${identity.fingerprint}` : "Password"}
                    </p>
                    <p className="text-meta text-subtle">{identity.host_count} host(s)</p>
                  </div>
                  <ActionMenu label={`Actions for ${identity.name}`} items={items} />
                </li>
              </ContextActions>
            );
          })}
        </ul>
      )}
      {adding && <AddIdentity onClose={() => setAdding(false)} />}
      {renaming && <RenameIdentity identity={renaming} onClose={() => setRenaming(null)} />}
      {exporting && <ExportKey identity={exporting} onClose={() => setExporting(null)} />}
    </>
  );
}

function RenameIdentity({ identity, onClose }: { identity: Identity; onClose: () => void }) {
  const [name, setName] = useState(identity.name);
  const { pending, error, run } = useAction();
  const save = () => run(() => ipc.identities.rename(identity.id, name)).then((ok) => ok && onClose());
  return (
    <Dialog title="Rename identity" onClose={onClose}>
      <FormBody submit="Save" pending={pending} error={error?.message} disabled={!name.trim()} onSubmit={save} onCancel={onClose}>
        <TextField label="Identity name" value={name} onChange={setName} />
      </FormBody>
    </Dialog>
  );
}

function ExportKey({ identity, onClose }: { identity: Identity; onClose: () => void }) {
  const needsPassword = useLibrary((s) => s.vault?.has_password ?? true);
  const [password, setPassword] = useState("");
  const { pending, error, run } = useAction();
  const save = () =>
    run(async () => {
      const saved = await ipc.identities.exportKey(identity.id, password || null);
      setPassword("");
      if (saved) notify("Private key exported.");
      onClose();
    });
  return (
    <Dialog
      title="Export private key"
      description="Anyone with this file can sign in as this identity. Keep it somewhere safe and delete it when you are done."
      onClose={onClose}
    >
      <FormBody
        submit="Export private key"
        destructive
        pending={pending}
        error={error?.message}
        disabled={needsPassword && !password}
        onSubmit={save}
        onCancel={onClose}
      >
        {needsPassword && <SecretField label="Master password" value={password} onChange={setPassword} />}
      </FormBody>
    </Dialog>
  );
}
