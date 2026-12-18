import {
  IconActivity, IconAlertCircle, IconCloudOff, IconLoader2, IconLock, IconLockOpen, IconRefresh,
} from "@tabler/icons-react";
import { Tooltip } from "radix-ui";
import { useEffect, type ReactNode } from "react";
import { ConfirmDialog, Toasts } from "@/components/shared/Overlays";
import { SidebarHeader } from "@/components/shared/SidebarHeader";
import { HostsSidebar } from "@/features/hosts/HostsSidebar";
import { IdentitiesSidebar } from "@/features/identities/IdentitiesSidebar";
import { BottomPanel } from "@/features/monitor/BottomPanel";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { eachController } from "@/features/terminal/controller";
import { TabBar, Workspace } from "@/features/terminal/Workspace";
import { CommandPalette } from "@/features/palette/CommandPalette";
import { SftpPage } from "@/features/sftp/SftpPage";
import { SnippetsSidebar } from "@/features/snippets/SnippetsSidebar";
import { SyncPage } from "@/features/sync/SyncPage";
import { Onboarding, UnlockForm, UnlockScreen } from "@/features/vault/VaultForms";
import { AppShell } from "@/layouts/AppShell";
import { TitleBar } from "@/layouts/TitleBar";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import { usePreferences } from "@/stores/preferences";
import { syncIsOffline, syncLabel, useSync } from "@/stores/sync";
import { useTransfers } from "@/stores/transfers";
import { useUi } from "@/stores/ui";
import { watchWindow } from "@/stores/window";
import { useWorkspace } from "@/stores/workspace";
import { trackActivity } from "./activity";
import { useLayoutPersistence } from "./layout";
import { perform, useShortcuts } from "./shortcuts";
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

async function refreshObserving() {
  const sessions = await ipc.sessions.list().catch(() => []);
  useWorkspace.setState({ observing: sessions.filter((s) => s.observing).map((s) => s.id) });
}

function useBackend() {
  useEffect(() => {
    const { refreshVault, refresh } = useLibrary.getState();
    void usePreferences.getState().load().catch(() => {});
    void refreshVault().then(useSync.getState().refresh);
    const stops = [
      ipc.onClientEvent((event) => {
        const sync = useSync.getState();
        if (event.type === "vault_changed") void refreshVault().then(sync.refresh);
        if (event.type === "library_changed") void refresh();
        if (event.type === "sync_changed") void sync.refresh();
        if (event.type === "pairing_changed") void sync.refreshPairing();
        if (event.type === "sessions_changed") void refreshObserving();
      }),
      ipc.onTransfer((transfer) => useTransfers.getState().put(transfer)),
      ipc.onTransfersLagged(() => void useTransfers.getState().refresh()),
      ipc.onSessionState((id, state) => useWorkspace.getState().setState(id, state)),
    ];
    return () => stops.forEach((stop) => void stop.then((unlisten) => unlisten()));
  }, []);
}

function Main() {
  useEffect(watchWindow, []);
  useEffect(() => trackActivity(), []);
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
      <Bare>
        <main className="flex h-full items-center justify-center text-muted">
          {error ? <p role="alert">{error.message}</p> : <IconLoader2 className="animate-spin" aria-label="Loading" />}
        </main>
      </Bare>
    );
  }
  if (vault.state === "uninitialized") return <Bare><Onboarding /></Bare>;
  if (vault.state === "locked" && !hasTabs) return <Bare><UnlockScreen /></Bare>;
  return (
    <>
      <Shell locked={vault.state === "locked"} />
      <CommandPalette />
    </>
  );
}

/** Screens before the library opens still need a way to move and close the window. */
function Bare({ children }: { children: ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <TitleBar />
      <div className="min-h-0 flex-1 overflow-y-auto">{children}</div>
    </div>
  );
}

function Shell({ locked }: { locked: boolean }) {
  const view = useUi((s) => s.view);
  const panelOpen = useUi((s) => s.panelOpen);
  const page = view === "settings" || view === "sync" || view === "sftp" ? view : null;
  return (
    <AppShell
      page={page !== null}
      header={page === null && <TabBar />}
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
      {page === "sync" && (locked ? <UnlockScreen /> : <SyncPage />)}
      <div hidden={page !== null} className="min-h-0 flex-1">
        <Workspace />
      </div>
      {page === null && panelOpen && <BottomPanel />}
    </AppShell>
  );
}

function Status({ locked }: { locked: boolean }) {
  const active = useWorkspace((s) => Object.values(s.states).filter((state) => state.status === "connected").length);
  const panelOpen = useUi((s) => s.panelOpen && s.view === "hosts");
  return (
    <>
      <span>{active === 1 ? "1 active session" : `${active} active sessions`}</span>
      <button
        type="button"
        aria-pressed={panelOpen}
        className="flex items-center gap-1 hover:text-text"
        onClick={() => perform("toggle-panel")}
      >
        <IconActivity size={12} aria-hidden /> Monitor
      </button>
      <span className="flex-1" />
      {!locked && <SyncStatus />}
      <button
        type="button"
        className="flex items-center gap-1 hover:text-text"
        disabled={locked}
        onClick={() => void ipc.vault.lock()}
        aria-label={locked ? "Vault locked" : "Vault unlocked, lock now"}
      >
        {locked ? <IconLock size={12} aria-hidden /> : <IconLockOpen size={12} aria-hidden />}
        {locked ? "Vault locked" : "Vault unlocked"}
      </button>
    </>
  );
}

function SyncStatus() {
  const overview = useSync((s) => s.overview);
  const problem = overview?.revoked || (overview?.conflicts ?? 0) > 0;
  const Icon = problem ? IconAlertCircle : syncIsOffline(overview) ? IconCloudOff : IconRefresh;
  return (
    <button
      type="button"
      className="flex items-center gap-1 hover:text-text"
      onClick={() => useUi.setState({ view: "sync" })}
    >
      {overview?.enabled && <Icon size={12} className={problem ? "text-warning" : undefined} aria-hidden />}
      {syncLabel(overview)}
    </button>
  );
}
