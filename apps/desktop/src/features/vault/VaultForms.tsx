import { IconLock } from "@tabler/icons-react";
import { useState, type ReactNode } from "react";
import { Button } from "@/components/ui/Button";
import { FormBody } from "@/components/ui/Dialog";
import { Checkbox, SecretField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";

function Screen({ title, children }: { title: string; children: ReactNode }) {
  return (
    <main className="flex h-full items-center justify-center p-4">
      <div className="w-full max-w-md rounded-dialog border border-line bg-surface">
        <h1 className="px-4 pt-4 text-screen font-medium">{title}</h1>
        {children}
      </div>
    </main>
  );
}

/** First run: local mode needs a vault and nothing else. */
export function Onboarding() {
  const available = useLibrary((s) => s.vault?.keychain_available ?? false);
  const [keychain, setKeychain] = useState(available);
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const { pending, error, run } = useAction();
  const mismatch = password !== repeat;

  const submit = () =>
    run(async () => {
      await ipc.vault.create(password || null, keychain);
      setPassword("");
      setRepeat("");
    });

  return (
    <Screen title="Welcome to Enodia">
      <FormBody
        submit="Start in local mode"
        pending={pending}
        error={error?.message}
        disabled={mismatch || (!keychain && !password)}
        onSubmit={submit}
      >
        <p className="text-body text-muted">
          Hosts and credentials stay encrypted on this device. No account is needed. You can set up sync with your own
          server or devices later.
        </p>
        <Checkbox
          label="Unlock with the system key store"
          hint={available ? "Opens with your computer login." : "Not available on this system. Set a master password."}
          checked={keychain}
          disabled={!available}
          onChange={setKeychain}
        />
        <SecretField
          label={keychain ? "Master password (optional, recommended)" : "Master password"}
          hint="At least 8 characters. Also opens the vault if the system key store is lost."
          value={password}
          onChange={setPassword}
        />
        {password && (
          <SecretField
            label="Repeat master password"
            hint={repeat && mismatch ? "The passwords do not match." : undefined}
            value={repeat}
            onChange={setRepeat}
          />
        )}
        <p className="rounded-control border border-line bg-bg p-2 text-label text-muted">
          Without this password, the system key store or a backup, your data cannot be recovered. Enodia has no copy.
        </p>
      </FormBody>
    </Screen>
  );
}

export function UnlockForm() {
  const vault = useLibrary((s) => s.vault);
  const [password, setPassword] = useState("");
  const { pending, error, run } = useAction();
  const unlock = (value: string | null) =>
    run(() => ipc.vault.unlock(value)).then((ok) => ok && setPassword(""));
  return (
    <>
      {vault?.has_password ? (
        <FormBody
          submit="Unlock"
          pending={pending}
          error={error?.message}
          disabled={!password}
          onSubmit={() => unlock(password)}
        >
          <p className="flex items-center gap-2 text-body text-muted">
            <IconLock size={14} aria-hidden /> Unlock your vault to access credentials.
          </p>
          <SecretField label="Master password" value={password} onChange={setPassword} />
        </FormBody>
      ) : (
        <p className="px-4 py-2 text-body text-muted">Unlock your vault to access credentials.</p>
      )}
      {vault?.has_keychain && (
        <div className="flex flex-col gap-2 px-4 pb-4">
          <Button pending={pending} onClick={() => unlock(null)}>
            Unlock with system key store
          </Button>
          {!vault.has_password && error && (
            <p role="alert" className="text-body text-danger">
              {error.message}
            </p>
          )}
        </div>
      )}
    </>
  );
}

export function UnlockScreen() {
  return (
    <Screen title="Vault locked">
      <UnlockForm />
    </Screen>
  );
}
