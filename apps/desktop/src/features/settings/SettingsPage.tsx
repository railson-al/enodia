import { useState, type KeyboardEvent } from "react";
import { BINDINGS, bindingFor, describe, prettyKeys, type Action } from "@/app/keybindings";
import { Section } from "@/components/shared/Section";
import { Button, IconButton } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { Checkbox, SecretField, SelectField, TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { DEFAULTS, usePreferences } from "@/stores/preferences";
import { TERMINAL_THEMES } from "@/styles/terminal-themes";
import type { Preferences } from "@/types";
import { IconRestore, IconTrash } from "@tabler/icons-react";

export function SettingsPage() {
  const value = usePreferences((s) => s.value);
  const update = usePreferences((s) => s.update);
  const set = (patch: Partial<Preferences>) =>
    void update(patch).catch((error: unknown) => notify(toError(error).message, "error"));
  const reset = (...keys: (keyof Preferences)[]) =>
    set(Object.fromEntries(keys.map((key) => [key, DEFAULTS[key]])));

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex max-w-2xl flex-col gap-8 p-6">
        <h1 className="text-screen font-medium">Settings</h1>

        <Section title="Appearance" onReset={() => reset("theme")}>
          <SelectField
            label="Theme"
            value={value.theme}
            onChange={(theme) => set({ theme: theme as Preferences["theme"] })}
            options={[
              { value: "system", label: "System" },
              { value: "dark", label: "Dark" },
              { value: "light", label: "Light" },
            ]}
          />
        </Section>

        <Section
          title="Terminal"
          onReset={() =>
            reset("terminal_theme", "terminal_font", "terminal_font_size", "terminal_scrollback", "shell", "confirm_multiline_paste", "reconnect_attempts")
          }
        >
          <SelectField
            label="Terminal theme"
            value={value.terminal_theme}
            onChange={(terminal_theme) => set({ terminal_theme })}
            options={Object.entries(TERMINAL_THEMES).map(([id, { label }]) => ({ value: id, label }))}
          />
          <CommitField label="Font" hint="An installed monospaced font." value={value.terminal_font} onCommit={(terminal_font) => set({ terminal_font })} />
          <NumberField label="Font size" min={10} max={24} value={value.terminal_font_size} onCommit={(terminal_font_size) => set({ terminal_font_size })} />
          <NumberField label="Scrollback lines" min={100} max={100000} value={value.terminal_scrollback} onCommit={(terminal_scrollback) => set({ terminal_scrollback })} />
          <CommitField label="Local shell" hint="Full path. Leave empty for your default shell. Applies to new terminals." value={value.shell} onCommit={(shell) => set({ shell })} />
          <NumberField label="Reconnection attempts" hint="0 turns automatic reconnection off." min={0} max={20} value={value.reconnect_attempts} onCommit={(reconnect_attempts) => set({ reconnect_attempts })} />
          <Checkbox label="Confirm before pasting multiple lines" checked={value.confirm_multiline_paste} onChange={(confirm_multiline_paste) => set({ confirm_multiline_paste })} />
        </Section>

        <Keybindings custom={value.keybindings} onChange={(keybindings) => set({ keybindings })} />

        <Section title="Security" onReset={() => reset("vault_timeout_minutes", "close_sessions_on_lock")}>
          <NumberField label="Lock the vault after (minutes)" hint="0 never locks automatically." min={0} max={1440} value={value.vault_timeout_minutes} onCommit={(vault_timeout_minutes) => set({ vault_timeout_minutes })} />
          <Checkbox
            label="Close sessions when the vault locks"
            hint="Otherwise open sessions keep running and only new connections need the vault."
            checked={value.close_sessions_on_lock}
            onChange={(close_sessions_on_lock) => set({ close_sessions_on_lock })}
          />
          <VaultMethods />
          <KnownHosts />
        </Section>

        <Section title="Monitoring" onReset={() => reset("monitor_interval_seconds")}>
          <NumberField label="Read metrics every (seconds)" hint="Only while the monitor panel is open." min={2} max={300} value={value.monitor_interval_seconds} onCommit={(monitor_interval_seconds) => set({ monitor_interval_seconds })} />
        </Section>

        <Backup />

        <Section title="About">
          <p className="text-body text-muted">
            Enodia 0.1.0, AGPL-3.0. Enodia sends no telemetry and never checks for updates on its own.
          </p>
        </Section>
      </div>
    </div>
  );
}

/** Saves on blur or Enter, so partial values are never stored. */
function CommitField(props: { label: string; hint?: string; value: string; onCommit: (value: string) => void; inputMode?: "numeric" }) {
  const { value, onCommit, ...rest } = props;
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft !== null && draft !== value) onCommit(draft);
    setDraft(null);
  };
  return (
    <TextField
      {...rest}
      value={draft ?? value}
      onChange={setDraft}
      onBlur={commit}
      onKeyDown={(event) => event.key === "Enter" && commit()}
    />
  );
}

function NumberField(props: { label: string; hint?: string; min: number; max: number; value: number; onCommit: (value: number) => void }) {
  const { min, max, value, onCommit, label, hint } = props;
  return (
    <CommitField
      label={label}
      hint={hint}
      inputMode="numeric"
      value={String(value)}
      onCommit={(text) => {
        const number = Math.round(Number(text));
        if (text.trim() && Number.isFinite(number)) onCommit(Math.min(max, Math.max(min, number)));
      }}
    />
  );
}

function Keybindings({ custom, onChange }: { custom: Record<string, string>; onChange: (value: Record<string, string>) => void }) {
  const [recording, setRecording] = useState<Action | null>(null);
  const actions = Object.keys(BINDINGS) as Action[];

  const record = (event: KeyboardEvent, action: Action) => {
    if (recording !== action || event.key === "Tab") return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") return setRecording(null);
    const keys = describe(event.nativeEvent);
    if (!keys) return;
    const taken = actions.find((other) => other !== action && bindingFor(other, custom) === keys);
    if (taken) return notify(`${prettyKeys(keys)} is already used by “${BINDINGS[taken].label}”.`, "error");
    // Plain keys and Ctrl+letter belong to the shell.
    if (!/^(Mod|Ctrl|Alt|Meta)\+/.test(keys) || (BINDINGS[action].inTerminal && /^Mod\+[A-Z]$/.test(keys) && !navigator.userAgent.includes("Mac OS"))) {
      return notify("That shortcut is reserved for the terminal. Add Shift or Alt.", "error");
    }
    onChange({ ...custom, [action]: keys });
    setRecording(null);
  };

  return (
    <Section title="Keybindings" onReset={() => onChange({})}>
      <ul className="flex flex-col">
        {actions.map((action) => (
          <li key={action} className="flex h-8 items-center justify-between">
            <span className="text-body">{BINDINGS[action].label}</span>
            <Button
              aria-label={`Change shortcut for ${BINDINGS[action].label}`}
              onClick={() => setRecording(action)}
              onBlur={() => setRecording(null)}
              onKeyDown={(event) => record(event, action)}
              className="min-w-32 font-mono text-label"
            >
              {recording === action ? "Press keys…" : prettyKeys(bindingFor(action, custom))}
            </Button>
          </li>
        ))}
      </ul>
    </Section>
  );
}

function VaultMethods() {
  const vault = useLibrary((s) => s.vault);
  const [dialog, setDialog] = useState<"password" | "keychain" | null>(null);
  if (vault?.state !== "unlocked") return <p className="text-body text-muted">Unlock your vault to change how it opens.</p>;
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Button onClick={() => setDialog("password")}>{vault.has_password ? "Change master password" : "Set master password"}</Button>
      <Button disabled={!vault.keychain_available && !vault.has_keychain} onClick={() => setDialog("keychain")}>
        {vault.has_keychain ? "Stop using the system key store" : "Use the system key store"}
      </Button>
      {dialog === "password" && <ChangePassword hasPassword={vault.has_password} onClose={() => setDialog(null)} />}
      {dialog === "keychain" && (
        <ChangeKeychain enable={!vault.has_keychain} hasPassword={vault.has_password} onClose={() => setDialog(null)} />
      )}
    </div>
  );
}

function ChangePassword({ hasPassword, onClose }: { hasPassword: boolean; onClose: () => void }) {
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [repeat, setRepeat] = useState("");
  const { pending, error, run } = useAction();
  const save = () =>
    run(() => ipc.vault.setPassword(current || null, next)).then((ok) => {
      if (!ok) return;
      notify("Master password updated.");
      onClose();
    });
  return (
    <Dialog title="Master password" onClose={onClose}>
      <FormBody
        submit="Save"
        pending={pending}
        error={error?.message}
        disabled={(hasPassword && !current) || !next || next !== repeat}
        onSubmit={save}
        onCancel={onClose}
      >
        {hasPassword && <SecretField label="Current password" value={current} onChange={setCurrent} />}
        <SecretField label="New password" hint="At least 8 characters." value={next} onChange={setNext} />
        <SecretField label="Repeat new password" value={repeat} onChange={setRepeat} />
      </FormBody>
    </Dialog>
  );
}

function ChangeKeychain({ enable, hasPassword, onClose }: { enable: boolean; hasPassword: boolean; onClose: () => void }) {
  const [password, setPassword] = useState("");
  const { pending, error, run } = useAction();
  const save = () => run(() => ipc.vault.setKeychain(enable, password || null)).then((ok) => ok && onClose());
  return (
    <Dialog
      title={enable ? "Use the system key store" : "Stop using the system key store"}
      description={enable ? "The vault will open with your computer login." : "The vault will open only with the master password."}
      onClose={onClose}
    >
      <FormBody submit="Confirm" pending={pending} error={error?.message} disabled={hasPassword && !password} onSubmit={save} onCancel={onClose}>
        {hasPassword && <SecretField label="Master password" value={password} onChange={setPassword} />}
      </FormBody>
    </Dialog>
  );
}

function KnownHosts() {
  const known = useLibrary((s) => s.knownHosts);
  if (known.length === 0) return null;
  const forget = async (id: string, name: string) => {
    const ok = await confirm({
      title: `Forget ${name}?`,
      description: "The next connection asks you to verify its fingerprint again.",
      confirm: "Forget host",
      destructive: true,
    });
    if (ok) await ipc.knownHosts.forget(id).catch((error: unknown) => notify(toError(error).message, "error"));
  };
  return (
    <div>
      <h3 className="mb-1 text-label text-muted">Trusted hosts</h3>
      <ul className="rounded-control border border-line">
        {known.map((host) => (
          <li key={host.id} className="flex items-center gap-2 border-b border-line py-1 pr-1 pl-3 last:border-0">
            <div className="min-w-0 flex-1">
              <p className="truncate text-body">{host.address}:{host.port}</p>
              <p className="truncate font-mono text-meta text-subtle" data-selectable>{host.algorithm} {host.fingerprint}</p>
            </div>
            <IconButton label={`Forget ${host.address}`} onClick={() => void forget(host.id, host.address)}>
              <IconTrash size={14} aria-hidden />
            </IconButton>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Backup() {
  const unlocked = useLibrary((s) => s.vault?.state === "unlocked");
  const [dialog, setDialog] = useState<"export" | "restore" | null>(null);
  return (
    <Section title="Backup">
      <p className="text-body text-muted">
        A backup is one encrypted file with your hosts, identities, trusted hosts and snippets. It opens with its own
        passphrase on any computer. Without that passphrase it cannot be recovered.
      </p>
      <div className="flex gap-2">
        <Button disabled={!unlocked} onClick={() => setDialog("export")}>Export backup…</Button>
        <Button disabled={!unlocked} onClick={() => setDialog("restore")}>
          <IconRestore size={14} aria-hidden /> Restore backup…
        </Button>
      </div>
      {dialog && <BackupDialog mode={dialog} onClose={() => setDialog(null)} />}
    </Section>
  );
}

function BackupDialog({ mode, onClose }: { mode: "export" | "restore"; onClose: () => void }) {
  const [password, setPassword] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [repeat, setRepeat] = useState("");
  const { pending, error, run } = useAction();
  const exporting = mode === "export";
  // The backup holds every key and password: prove presence, as for a key export.
  const needsPassword = useLibrary((s) => s.vault?.has_password ?? true) && exporting;
  const save = () =>
    run(async () => {
      if (exporting) {
        const saved = await ipc.backup.export(needsPassword ? password : null, passphrase);
        setPassword("");
        if (!saved) return;
        notify("Backup saved.");
      } else {
        const count = await ipc.backup.restore(passphrase);
        if (count === null) return;
        notify(`${count} records restored.`);
      }
      onClose();
    });
  return (
    <Dialog
      title={exporting ? "Export backup" : "Restore backup"}
      description={exporting ? undefined : "Records from the backup are added. Records with the same origin are replaced by the backup version."}
      onClose={onClose}
    >
      <FormBody
        submit={exporting ? "Choose location…" : "Choose file…"}
        pending={pending}
        error={error?.message}
        disabled={!passphrase || (exporting && passphrase !== repeat) || (needsPassword && !password)}
        onSubmit={save}
        onCancel={onClose}
      >
        {needsPassword && <SecretField label="Master password" value={password} onChange={setPassword} />}
        <SecretField label="Backup passphrase" value={passphrase} onChange={setPassphrase} />
        {exporting && <SecretField label="Repeat backup passphrase" value={repeat} onChange={setRepeat} />}
      </FormBody>
    </Dialog>
  );
}
