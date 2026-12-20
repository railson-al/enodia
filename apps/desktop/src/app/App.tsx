import { IconLoader2 } from "@tabler/icons-react";
import { Tooltip } from "radix-ui";
import { useEffect, useRef } from "react";
import { ConfirmDialog, Toasts } from "@/components/shared/Overlays";
import { HostsPage } from "@/features/hosts/HostsPage";
import { HostTree } from "@/features/hosts/HostTree";
import { KeysPage } from "@/features/identities/KeysPage";
import { BottomPanel } from "@/features/monitor/BottomPanel";
import { MonitorPage } from "@/features/monitor/MonitorPage";
import { CommandPalette } from "@/features/palette/CommandPalette";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { FilesPage } from "@/features/sftp/FilesPage";
import { SnippetsPage } from "@/features/snippets/SnippetsPage";
import { SyncPage } from "@/features/sync/SyncPage";
import { eachController } from "@/features/terminal/controller";
import { TabBar, Workspace } from "@/features/terminal/Workspace";
import { LockedPanel, Onboarding, UnlockScreen } from "@/features/vault/VaultForms";
import { AppShell, BareShell } from "@/layouts/AppShell";
import { ResizeHandle } from "@/layouts/ResizeHandle";
import { ipc } from "@/services/ipc";
import { useLibrary } from "@/stores/library";
import { usePreferences } from "@/stores/preferences";
import { useSync } from "@/stores/sync";
import { useTransfers } from "@/stores/transfers";
import { TREE, useUi, type View } from "@/stores/ui";
import { watchWindow } from "@/stores/window";
import { useWorkspace } from "@/stores/workspace";
import { trackActivity } from "./activity";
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
      ipc.onSessionState((id, state) => {
        useWorkspace.getState().setState(id, state);
        if (state.status === "connected") void useLibrary.getState().refreshLastConnected();
      }),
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
      <BareShell>
        <div className="flex h-full items-center justify-center text-muted">
          {error ? <p role="alert">{error.message}</p> : <IconLoader2 className="animate-spin" aria-label="Loading" />}
        </div>
      </BareShell>
    );
  }
  if (vault.state === "uninitialized") return <BareShell><Onboarding /></BareShell>;
  if (vault.state === "locked" && !hasTabs) return <BareShell><UnlockScreen /></BareShell>;
  return (
    <>
      <Shell locked={vault.state === "locked"} />
      <CommandPalette />
    </>
  );
}

function Shell({ locked }: { locked: boolean }) {
  const view = useUi((s) => s.view);
  const treeOpen = useUi((s) => s.treeOpen);
  const treeWidth = useUi((s) => s.treeWidth);
  const panelOpen = useUi((s) => s.panelOpen);
  const terminal = view === "terminal";
  const tree = useRef<HTMLElement>(null);
  return (
    <AppShell locked={locked} header={terminal && <TabBar />}>
      {view === "settings" ? <SettingsPage /> : !terminal && (locked ? <UnlockScreen /> : <LibraryPage view={view} />)}
      {/* Stays mounted, so sessions and scrollback survive a visit to another screen. */}
      <div hidden={!terminal} className={terminal ? "mt-2 flex min-h-0 flex-1 border-t border-line" : undefined}>
        {treeOpen && (
          <>
            <aside ref={tree} aria-label="Host list" style={{ width: treeWidth }} className="flex min-w-0 shrink-0 flex-col">
              {locked ? <LockedPanel /> : <HostTree />}
            </aside>
            <ResizeHandle
              orientation="vertical"
              label="Resize host list"
              value={treeWidth}
              min={TREE.min}
              max={TREE.max}
              step={16}
              onChange={useUi.getState().setTreeWidth}
              fromPointer={(event) => event.clientX - (tree.current?.getBoundingClientRect().left ?? 0)}
            />
          </>
        )}
        <div className="flex min-w-0 flex-1 flex-col">
          <Workspace onScreen={terminal} />
          {terminal && panelOpen && <BottomPanel />}
        </div>
      </div>
    </AppShell>
  );
}

function LibraryPage({ view }: { view: View }) {
  if (view === "files") return <FilesPage />;
  if (view === "monitor") return <MonitorPage />;
  if (view === "keys") return <KeysPage />;
  if (view === "snippets") return <SnippetsPage />;
  if (view === "sync") return <SyncPage />;
  return <HostsPage />;
}
