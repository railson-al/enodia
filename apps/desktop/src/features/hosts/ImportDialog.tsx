import { IconAlertTriangle } from "@tabler/icons-react";
import { useState } from "react";
import { Button } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { Checkbox, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import { notify } from "@/stores/dialogs";
import type { ImportPreview } from "@/types";

export function ImportDialog({ onClose }: { onClose: () => void }) {
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [included, setIncluded] = useState(false);
  const [username, setUsername] = useState("");
  const [keys, setKeys] = useState(false);
  const [knownHosts, setKnownHosts] = useState(false);
  const { pending, error, run } = useAction();

  const show = (next: ImportPreview) => {
    setPreview(next);
    setSelected(new Set(next.hosts.filter((h) => !h.duplicate && !h.problem).map((h) => h.alias)));
  };
  const load = (choose: boolean) =>
    void run(async () => {
      const next = await ipc.openssh.preview(choose);
      if (!next) return;
      setIncluded(false);
      show(next);
    });

  if (!preview) {
    return (
      <Dialog
        title="Import SSH config"
        description="Nothing is saved until you review the hosts. Commands in the file are never run."
        onClose={onClose}
      >
        {error && (
          <p role="alert" className="px-4 text-body text-danger">
            {error.message}
          </p>
        )}
        <footer className="flex flex-wrap justify-end gap-2 p-4">
          <Button pending={pending} onClick={() => load(true)}>
            Choose file…
          </Button>
          <Button variant="primary" pending={pending} onClick={() => load(false)}>
            Read ~/.ssh/config
          </Button>
        </footer>
      </Dialog>
    );
  }

  const chosen = preview.hosts.filter((h) => selected.has(h.alias));
  const needsUser = chosen.some((h) => !h.username);
  const save = () =>
    void run(async () => {
      const report = await ipc.openssh.import({
        aliases: chosen.map((h) => h.alias), default_username: username, keys, known_hosts: knownHosts,
      });
      notify(`${report.hosts} host(s) and ${report.keys} key(s) imported.`);
      for (const skipped of report.skipped_keys) notify(`Key not imported. ${skipped}`, "error");
      onClose();
    });
  const toggle = (alias: string) =>
    setSelected((current) => {
      const next = new Set(current);
      if (!next.delete(alias)) next.add(alias);
      return next;
    });

  return (
    <Dialog title="Review hosts to import" onClose={onClose} className="w-[min(720px,calc(100vw-32px))]">
      <FormBody
        submit={`Import ${chosen.length} host(s)`}
        pending={pending}
        error={error?.message}
        disabled={chosen.length === 0 || (needsUser && !username.trim())}
        onSubmit={save}
        onCancel={onClose}
      >
        {preview.includes.length > 0 && !included && (
          <div className="flex items-center gap-3 rounded-control border border-line bg-bg p-2 text-body">
            <p className="min-w-0 flex-1">
              The file includes others: <span className="font-mono text-label break-all">{preview.includes.join(", ")}</span>
            </p>
            <Button
              pending={pending}
              onClick={() =>
                void run(async () => {
                  show(await ipc.openssh.includes());
                  setIncluded(true);
                })
              }
            >
              Read them too
            </Button>
          </div>
        )}
        {preview.hosts.length === 0 ? (
          <p className="py-4 text-center text-body text-muted">No hosts found. Wildcard entries are not imported.</p>
        ) : (
          <ul aria-label="Hosts found" className="max-h-72 shrink-0 overflow-y-auto rounded-control border border-line">
            {preview.hosts.map((host) => (
              <li key={host.alias} className="flex items-start gap-2 border-b border-line px-2 py-1.5 last:border-0">
                <input
                  type="checkbox"
                  aria-label={`Import ${host.alias}`}
                  checked={selected.has(host.alias)}
                  disabled={host.problem !== null}
                  onChange={() => toggle(host.alias)}
                  className="mt-0.5 size-4 accent-(--accent-solid)"
                />
                <div className="min-w-0 flex-1 text-body">
                  <p className="truncate">
                    {host.alias}{" "}
                    <span className="text-muted">
                      {host.username || "?"}@{host.address}:{host.port}
                    </span>
                  </p>
                  {host.identity_file && <p className="truncate font-mono text-meta text-subtle">{host.identity_file}</p>}
                  {host.problem && <p className="text-label text-danger">{host.problem}</p>}
                  {host.duplicate && <p className="text-label text-muted">Already in your library.</p>}
                  {host.unsupported.length > 0 && (
                    <p className="flex items-center gap-1 text-label text-warning">
                      <IconAlertTriangle size={12} aria-hidden /> Not supported, will be ignored: {host.unsupported.join(", ")}
                    </p>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
        {preview.warnings.length > 0 && (
          <details className="text-body">
            <summary className="text-warning">{preview.warnings.length} line(s) were skipped</summary>
            <ul className="mt-1 max-h-32 overflow-y-auto text-label text-muted">
              {preview.warnings.map((warning, index) => (
                <li key={index}>
                  {warning.file}
                  {warning.line > 0 && `:${warning.line}`}: {warning.message}
                </li>
              ))}
            </ul>
          </details>
        )}
        {needsUser && (
          <TextField label="Username for hosts without one" value={username} onChange={setUsername} />
        )}
        {chosen.some((h) => h.identity_file) && (
          <Checkbox
            label="Import private keys into the vault"
            hint="Copies the key files listed above. Protected keys are skipped; add those in Identities."
            checked={keys}
            onChange={setKeys}
          />
        )}
        {preview.has_known_hosts && (
          <Checkbox
            label="Trust the host keys in known_hosts"
            hint="Only for the selected hosts. Others ask for confirmation on first connection."
            checked={knownHosts}
            onChange={setKnownHosts}
          />
        )}
      </FormBody>
    </Dialog>
  );
}
