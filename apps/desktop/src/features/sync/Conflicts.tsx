import { Section } from "@/components/shared/Section";
import { Button } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useSync } from "@/stores/sync";
import type { Conflict, ConflictVersion } from "@/types";

const KINDS: Record<Conflict["kind"], string> = {
  host: "Host", group: "Group", identity: "Identity", known_host: "Trusted host", snippet: "Snippet", workspace: "Workspace",
};

/** Items edited on two devices at once. Nothing is discarded until the user picks. */
export function Conflicts() {
  const conflicts = useSync((s) => s.conflicts);
  if (conflicts.length === 0) return null;
  return (
    <Section title="Conflicts">
      <p className="text-body text-muted">
        These items changed on two devices before they synced. Choose which version to keep on all of them.
      </p>
      {conflicts.map((conflict) => (
        <ConflictItem key={conflict.id} conflict={conflict} />
      ))}
    </Section>
  );
}

function ConflictItem({ conflict }: { conflict: Conflict }) {
  const keep = async (version: ConflictVersion) => {
    const { kind, sensitive, title, others } = conflict;
    const name = `${KINDS[kind].toLowerCase()} “${title}”`;
    if (sensitive || version.deleted) {
      const ok = await confirm({
        title: version.deleted ? `Delete ${name}?` : `Use this ${KINDS[kind].toLowerCase()} everywhere?`,
        description: version.deleted
          ? "It is deleted on all your devices. The edited version is lost."
          : kind === "known_host"
            ? "Enodia connects only to a host with this fingerprint. If you do not know why it changed, verify it with whoever runs the host first."
            : "Hosts that use this identity sign in with this version. The other one is lost.",
        confirm: version.deleted ? "Delete everywhere" : "Use this version",
        destructive: version.deleted,
      });
      if (!ok) return;
    }
    const seen = others.flatMap((other) => other.op_id ?? []);
    await ipc.sync.resolve(conflict.id, version.op_id, seen).catch((error: unknown) => notify(toError(error).message, "error"));
  };
  const labels = [...new Set([conflict.current, ...conflict.others].flatMap((v) => v.fields.map((f) => f.label)))];
  const versions = [conflict.current, ...conflict.others];
  const value = (version: ConflictVersion, label: string) => version.fields.find((f) => f.label === label)?.value ?? "";

  return (
    <article aria-label={`Conflict in ${conflict.title}`} className="overflow-x-auto rounded-control border border-warning">
      <table className="w-full table-fixed text-left text-body">
        <caption className="border-b border-line px-4 py-2.5 text-left font-medium">
          {KINDS[conflict.kind]}: {conflict.title}
        </caption>
        <thead>
          <tr className="border-b border-line text-label text-muted">
            <th scope="col" className="w-28 px-4 py-1.5 font-normal"><span className="sr-only">Field</span></th>
            {versions.map((version) => (
              <th key={version.op_id ?? "current"} scope="col" className="px-4 py-1.5 font-normal">
                {version.op_id === null ? "In use on this device" : `From ${version.device ?? "an unknown device"}`}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {labels.map((label) => {
            const differs = versions.some((v) => !v.deleted && value(v, label) !== value(conflict.current, label));
            return (
              <tr key={label} className="align-top">
                <th scope="row" className="px-4 py-1.5 text-label font-normal text-muted">
                  {label}
                  {differs && <span className="sr-only"> (different)</span>}
                </th>
                {versions.map((version) => (
                  <td key={version.op_id ?? "current"} className={cn("max-h-40 px-4 py-1.5 break-words whitespace-pre-wrap", differs && "bg-accent-soft")} data-selectable>
                    {version.deleted ? (label === labels[0] ? "Deleted" : "") : value(version, label) || "Empty"}
                  </td>
                ))}
              </tr>
            );
          })}
        </tbody>
        <tfoot>
          <tr>
            <td />
            {versions.map((version) => (
              <td key={version.op_id ?? "current"} className="px-4 py-3">
                <Button size="sm" onClick={() => void keep(version)}>{version.deleted ? "Delete it" : "Keep this version"}</Button>
              </td>
            ))}
          </tr>
        </tfoot>
      </table>
    </article>
  );
}
