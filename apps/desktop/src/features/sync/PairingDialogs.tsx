import { IconCheck, IconCircleCheck, IconCopy, IconLoader2 } from "@tabler/icons-react";
import { useState } from "react";
import { Button } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { SecretField, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { notify } from "@/stores/dialogs";
import type { PairingState } from "@/types";

const URL_HINT = "For example https://enodia.example.com";
const NAME_HINT = "How your other devices show this one.";

/** `named` is set when this device already belongs to a group. */
export function DirectDialog({ named = false, onClose }: { named?: boolean; onClose: () => void }) {
  const [name, setName] = useState("");
  const { pending, error, run } = useAction();
  return (
    <Dialog
      title="Sync directly between devices"
      description="Enodia listens on one network port and talks only to devices you pair. Both must be on at the same time. No one else’s server is used."
      onClose={onClose}
    >
      <FormBody submit="Turn on" pending={pending} error={error?.message} disabled={!named && !name.trim()} onSubmit={() => void run(() => ipc.sync.enableDirect(name)).then((ok) => ok && onClose())} onCancel={onClose}>
        {named ? null : <TextField label="Name of this device" hint={NAME_HINT} value={name} onChange={setName} />}
      </FormBody>
    </Dialog>
  );
}

export function SetupDialog({ named = false, onClose }: { named?: boolean; onClose: () => void }) {
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [name, setName] = useState("");
  const { pending, error, run } = useAction();
  const save = () =>
    run(() => ipc.sync.setup(url, token, name)).then((ok) => {
      if (!ok) return;
      notify("Sync is on.");
      onClose();
    });
  return (
    <Dialog
      title="Connect to a new server"
      description="For the first device of a server you just installed. If another device already syncs, join it instead."
      onClose={onClose}
    >
      <FormBody submit="Connect" pending={pending} error={error?.message} disabled={!url.trim() || !token.trim() || (!named && !name.trim())} onSubmit={save} onCancel={onClose}>
        <TextField label="Server address" hint={URL_HINT} inputMode="url" value={url} onChange={setUrl} />
        <SecretField label="Setup token" hint="Printed by “enodia-server setup-token”. It works once." value={token} onChange={setToken} />
        {!named && <TextField label="Name of this device" hint={NAME_HINT} value={name} onChange={setName} />}
      </FormBody>
    </Dialog>
  );
}

/** The new device receives every key and password, so this asks for the master password first. */
export function InviteDialog({ onClose }: { onClose: () => void }) {
  const [password, setPassword] = useState("");
  const { pending, error, run } = useAction();
  const start = () =>
    run(async () => {
      await ipc.pairing.invite(password);
      setPassword("");
      onClose();
    });
  return (
    <Dialog
      title="Add a device"
      description="The device you add receives your whole library, private keys and passwords included."
      onClose={onClose}
    >
      <FormBody submit="Continue" pending={pending} error={error?.message} disabled={!password} onSubmit={start} onCancel={onClose}>
        <SecretField label="Master password" value={password} onChange={setPassword} />
      </FormBody>
    </Dialog>
  );
}

export function JoinDialog({ onClose }: { onClose: () => void }) {
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const { pending, error, run } = useAction();
  return (
    <Dialog
      title="Join my other device"
      description="On the device that already syncs, open Sync & Devices and choose “Add a device”. It shows the address and a code."
      onClose={onClose}
    >
      <FormBody
        submit="Continue"
        pending={pending}
        error={error?.message}
        disabled={!address.trim() || !code.trim() || !name.trim()}
        onSubmit={() => void run(() => ipc.pairing.join(address, code, name))}
        onCancel={onClose}
      >
        <TextField label="Address" hint="Exactly as the other device shows it: your server, or the device itself." value={address} onChange={setAddress} />
        <TextField label="Pairing code" className="font-mono" value={code} onChange={setCode} />
        <TextField label="Name of this device" hint={NAME_HINT} value={name} onChange={setName} />
      </FormBody>
    </Dialog>
  );
}

const Waiting = ({ children }: { children: string }) => (
  <p role="status" className="flex items-center gap-2 text-body text-muted">
    <IconLoader2 size={14} className="animate-spin" aria-hidden /> {children}
  </p>
);

/** Follows the pairing that Rust runs. Closing it ends the pairing. */
export function PairingDialog({ state, onClose }: { state: PairingState; onClose: () => void }) {
  const { pending, error, run } = useAction();
  const inviting = state.step === "waiting" || (state.step === "compare" && state.device !== null);
  return (
    <Dialog title={inviting ? "Add a device" : "Pairing"} onClose={onClose}>
      <div className="flex flex-col gap-4 px-4 pt-2 pb-4">
        {state.step === "starting" && <Waiting>Getting ready…</Waiting>}
        {state.step === "waiting" && (
          <>
            <p className="text-body text-muted">
              On the new device choose “Join my other device” and enter these. Without a server, both must reach each other,
              for example on the same network, and any one of the addresses is enough. The code works once, for ten minutes. Treat
              it like a password.
            </p>
            <Value label="Address" text={state.address} />
            <Value label="Pairing code" text={state.code} />
            <Waiting>Waiting for the other device…</Waiting>
          </>
        )}
        {state.step === "compare" && (
          <>
            <p className="text-body">
              {state.device !== null ? (
                <>
                  <strong className="font-medium">{state.device}</strong> wants to join. Accept only if it shows this same
                  number:
                </>
              ) : (
                "Check that your other device shows this same number, then accept there:"
              )}
            </p>
            <p className="text-center font-mono text-screen tracking-widest" aria-label={`Number ${state.short_code}`} data-selectable>
              {state.short_code}
            </p>
            {state.device !== null ? (
              <>
                <p className="text-label text-muted">An accepted device receives your whole library, including passwords and private keys.</p>
                {error && <p role="alert" className="text-body text-danger">{error.message}</p>}
                <div className="flex justify-end gap-2">
                  <Button onClick={() => void run(() => ipc.pairing.decide(false))}>They differ, refuse</Button>
                  <Button variant="primary" pending={pending} onClick={() => void run(() => ipc.pairing.decide(true))}>
                    They match, accept
                  </Button>
                </div>
              </>
            ) : (
              <Waiting>Waiting for approval…</Waiting>
            )}
          </>
        )}
        {state.step === "finished" && (
          <p role="status" className="flex items-center gap-2 text-body">
            <IconCircleCheck size={16} className="text-success" aria-hidden /> Both devices are paired and syncing.
          </p>
        )}
        {state.step === "failed" && <p role="alert" className="text-body text-danger">{state.error.message}</p>}
        {(state.step === "finished" || state.step === "failed") && (
          <div className="flex justify-end">
            <Button variant="primary" onClick={onClose}>{state.step === "finished" ? "Done" : "Close"}</Button>
          </div>
        )}
      </div>
    </Dialog>
  );
}

function Value({ label, text }: { label: string; text: string }) {
  return (
    <div>
      <p className="mb-1 text-label text-muted">{label}</p>
      <div className="flex items-center gap-2">
        <p className="min-w-0 flex-1 rounded-control border border-line bg-bg px-2 py-1.5 font-mono text-body break-words" data-selectable>
          {text}
        </p>
        <CopyButton label={`Copy ${label.toLowerCase()}`} text={text} />
      </div>
    </div>
  );
}

/** Copies text the user asked for; pairing codes expire in ten minutes. */
function CopyButton({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    navigator.clipboard.writeText(text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }, (error: unknown) => notify(toError(error).message, "error"));
  };
  return (
    <Button onClick={copy} aria-label={label}>
      {copied ? <IconCheck size={14} aria-hidden /> : <IconCopy size={14} aria-hidden />} {copied ? "Copied" : "Copy"}
    </Button>
  );
}
