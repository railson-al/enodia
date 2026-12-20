import { useState } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { Button } from "@/components/ui/Button";
import { FormBody } from "@/components/ui/Dialog";
import { SecretField } from "@/components/ui/Field";
import { HostKeyReview } from "@/features/terminal/HostKeyReview";
import type { EnodiaError } from "@/types";
import { IconPlugConnectedX } from "@tabler/icons-react";

interface Props {
  error: EnodiaError;
  pending: boolean;
  onConnect: (password: string | null) => void;
  onCancel: () => void;
}

/** What a feature outside a terminal shows when it could not reach a host. */
export function ConnectGate({ error, pending, onConnect, onCancel }: Props) {
  const [password, setPassword] = useState("");
  if (error.host_key) {
    return (
      <div className="flex h-full items-center justify-center p-4">
        <HostKeyReview
          details={error.host_key}
          onTrusted={() => {
            onConnect(null);
            return Promise.resolve();
          }}
          onCancel={onCancel}
        />
      </div>
    );
  }
  if (error.code === "credential_required" || error.code === "authentication_failed") {
    return (
      <div className="flex h-full items-center justify-center p-4">
        <div className="w-full max-w-sm overflow-hidden rounded-pane border border-line pt-5">
          <FormBody
            submit="Connect"
            pending={pending}
            disabled={!password}
            error={error.code === "authentication_failed" ? error.message : null}
            onSubmit={() => {
              onConnect(password);
              setPassword("");
            }}
            onCancel={onCancel}
          >
            <SecretField label="Host password" value={password} onChange={setPassword} />
          </FormBody>
        </div>
      </div>
    );
  }
  return (
    <EmptyState icon={IconPlugConnectedX} title={error.message}>
      <Button variant="primary" pending={pending} onClick={() => onConnect(null)}>
        Connect
      </Button>
      <Button onClick={onCancel}>Cancel</Button>
    </EmptyState>
  );
}
