import { LoaderCircle, Lock, LockOpen, RefreshCw } from "lucide-react";
import { Tooltip } from "radix-ui";
import { useEffect } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { ConfirmDialog, Toasts } from "@/components/shared/Overlays";
import { SidebarHeader } from "@/components/shared/SidebarHeader";
import { HostsSidebar } from "@/features/hosts/HostsSidebar";
import { IdentitiesSidebar } from "@/features/identities/IdentitiesSidebar";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { eachController } from "@/features/terminal/controller";
import { Workspace } from "@/features/terminal/Workspace";
import { CommandPalette } from "@/features/palette/CommandPalette";
import { SftpPage } from "@/features/sftp/SftpPage";
import { SnippetsSidebar } from "@/features/snippets/SnippetsSidebar";
import { Onboarding, UnlockForm, UnlockScreen } from "@/features/vault/VaultForms";
import { AppShell } from "@/layouts/AppShell";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import { usePreferences } from "@/stores/preferences";
import { useTransfers } from "@/stores/transfers";
import { useUi } from "@/stores/ui";
import { useWorkspace } from "@/stores/workspace";
import { useLayoutPersistence } from "./layout";
import { useShortcuts } from "./shortcuts";
import { applyTheme } from "./theme";

export function App() {
  return (
    <Tooltip.Provider delayDuration={400}>
      <Main />
      <ConfirmDialog />
      <Toasts />
    </Tooltip.Provider>
  );
}

function useBackend() {
  useEffect(() => {
    const { refreshVault, refresh } = useLibrary.getState();
    void usePreferences.getState().load().catch(() => {});
    void refreshVault();
    const stops = [
      ipc.onClientEvent((event) => {
        if (event.type === "vault_changed") void refreshVault();
        if (event.type === "library_changed") void refresh();
      }),
      ipc.onTransfer((transfer) => useTransfers.getState().put(transfer)),
      ipc.onTransfersLagged(() => void useTransfers.getState().refresh()),
      ipc.onSessionState((id, state) => useWorkspace.getState().setState(id, state)),
    ];
    return () => stops.forEach((stop) => void stop.then((unlisten) => unlisten()));
  }, []);
}

function Main() {
  useBackend();
  useShortcuts();
  useLayoutPersistence();
  const theme = usePreferences((s) => s.value.theme);
  useEffect(() => applyTheme(theme, () => eachController((c) => c.applyPreferences(usePreferences.getState().value))), [theme]);
  const preferences = usePreferences((s) => s.value);
  useEffect(() => eachController((controller) => controller.applyPreferences(preferences)), [preferences]);

  const vault = useLibrary((s) => s.vault);
  const error = useLibrary((s) => s.error);
  const hasTabs = useWorkspace((s) => s.tabs.length > 0);
  if (!vault) {
    return (
      <main className="flex h-full items-center justify-center text-muted">
        {error ? <p role="alert">{error.message}</p> : <LoaderCircle className="animate-spin" aria-label="Loading" />}
      </main>
    );
  }
  if (vault.state === "uninitialized") return <Onboarding />;
  if (vault.state === "locked" && !hasTabs) return <UnlockScreen />;
  return (
    <>
      <Shell locked={vault.state === "locked"} />
      <CommandPalette />
    </>
  );
}

function Shell({ locked }: { locked: boolean }) {
  const view = useUi((s) => s.view);
  const page = view === "settings" || view === "sync" || view === "sftp" ? view : null;
  return (
    <AppShell
      page={page !== null}
      sidebar={
        locked ? (
          <>
            <SidebarHeader title="Vault locked" />
            <UnlockForm />
          </>
        ) : view === "identities" ? (
          <IdentitiesSidebar />
        ) : view === "snippets" ? (
          <SnippetsSidebar />
        ) : (
          <HostsSidebar />
        )
      }
      status={<Status locked={locked} />}
    >
      {page === "settings" && <SettingsPage />}
      {page === "sftp" && (locked ? <UnlockScreen /> : <SftpPage />)}
      {page === "sync" && <EmptyState icon={RefreshCw} title="Local mode" description="Sync is not set up on this device." />}
      <div hidden={page !== null} className="h-full">
        <Workspace />
      </div>
    </AppShell>
  );
}

function Status({ locked }: { locked: boolean }) {
  const active = useWorkspace((s) => Object.values(s.states).filter((state) => state.status === "connected").length);
  return (
    <>
      <span>{active === 1 ? "1 active session" : `${active} active sessions`}</span>
      <span className="flex-1" />
      <span>Local mode</span>
      <button
        type="button"
        className="flex items-center gap-1 hover:text-text"
        disabled={locked}
        onClick={() => void ipc.vault.lock()}
        aria-label={locked ? "Vault locked" : "Vault unlocked, lock now"}
      >
        {locked ? <Lock size={12} aria-hidden /> : <LockOpen size={12} aria-hidden />}
        {locked ? "Vault locked" : "Vault unlocked"}
      </button>
    </>
  );
}
