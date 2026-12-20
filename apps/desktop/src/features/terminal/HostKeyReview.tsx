import { IconCopy, IconShieldExclamation, IconShieldQuestion } from "@tabler/icons-react";
import { useState } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { Checkbox } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import type { HostKeyDetails } from "@/types";

interface Props {
  details: HostKeyDetails;
  onTrusted: () => Promise<void>;
  onCancel: () => void;
}

/** Nothing was sent to the host yet: the check runs before authentication. */
export function HostKeyReview({ details, onTrusted, onCancel }: Props) {
  const changed = details.previous_fingerprint !== null;
  const [verified, setVerified] = useState(false);
  const { pending, error, run } = useAction();
  const trust = () => run(() => ipc.knownHosts.trust(details).then(onTrusted));
  const Icon = changed ? IconShieldExclamation : IconShieldQuestion;
  return (
    <section aria-labelledby="host-key-title" className="flex w-full max-w-lg flex-col gap-4">
      <h2 id="host-key-title" className="flex items-center gap-2 text-title font-semibold tracking-tight">
        <Icon size={24} className={changed ? "text-danger" : "text-warning"} aria-hidden />
        {changed ? "Host identity changed" : "Unknown host"}
      </h2>
      <p className="text-body text-muted">
        {changed
          ? "The host presented a different key than the one you trusted. Someone may be intercepting the connection, or the server was reinstalled. Verify the new fingerprint with its administrator before connecting."
          : "This is the first connection to this host. Compare the fingerprint with one from a source you trust, such as the server console."}
      </p>
      <dl className="grid grid-cols-[auto_1fr_auto] items-center gap-x-3 gap-y-1 rounded-control border border-line p-4 text-body">
        <Row label="Host" value={`${details.address}:${details.port}`} />
        <Row label="Algorithm" value={details.algorithm} />
        {details.previous_fingerprint && <Row label="Trusted" value={details.previous_fingerprint} />}
        <Row label={changed ? "New" : "Fingerprint"} value={details.fingerprint} copy />
      </dl>
      {changed && (
        <Checkbox
          label="I verified the new fingerprint with a trusted source"
          checked={verified}
          onChange={setVerified}
        />
      )}
      {error && (
        <p role="alert" className="text-body text-danger">
          {error.message}
        </p>
      )}
      <div className="flex justify-end gap-3">
        <Button onClick={onCancel}>Cancel</Button>
        <Button
          variant={changed ? "destructive" : "primary"}
          pending={pending}
          disabled={changed && !verified}
          onClick={() => void trust()}
        >
          {changed ? "Replace trusted key" : "Trust and connect"}
        </Button>
      </div>
    </section>
  );
}

function Row({ label, value, copy }: { label: string; value: string; copy?: boolean }) {
  return (
    <>
      <dt className="text-muted">{label}</dt>
      <dd className="min-w-0 font-mono text-meta break-all" data-selectable>
        {value}
      </dd>
      {copy ? (
        <IconButton label="Copy fingerprint" onClick={() => void navigator.clipboard.writeText(value)}>
          <IconCopy size={16} aria-hidden />
        </IconButton>
      ) : (
        <span />
      )}
    </>
  );
}
