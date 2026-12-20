import { IconActivity } from "@tabler/icons-react";
import { EmptyState } from "@/components/shared/EmptyState";
import { Page } from "@/components/shared/Page";
import { Button } from "@/components/ui/Button";
import { openHost } from "@/features/hosts/actions";
import { HostPicker } from "@/features/sftp/HostPicker";
import { findHost, useLibrary } from "@/stores/library";
import { useMonitor, usePolling } from "@/stores/monitor";
import { usePreferences } from "@/stores/preferences";
import { useUi } from "@/stores/ui";
import { activeLeaf, useConnectedHosts, useWorkspace } from "@/stores/workspace";
import type { Host } from "@/types";
import { MonitorView } from "./MonitorView";

/** The chosen host, else the one of the focused terminal, else any connected one. */
function useShownHost(): Host | undefined {
  const chosen = useUi((s) => s.monitorHost);
  const focused = useWorkspace((s) => {
    const source = activeLeaf(s)?.source;
    return source?.type === "host" ? source.host_id : null;
  });
  const connected = useConnectedHosts();
  const first = connected.keys().next().value;
  return useLibrary((s) => findHost(s, chosen) ?? findHost(s, focused) ?? findHost(s, first));
}

export function MonitorPage() {
  const host = useShownHost();
  const connected = useConnectedHosts();
  const interval = usePreferences((s) => s.value.monitor_interval_seconds);
  const live = host && host.session_mode !== "managed" && connected.has(host.id) ? host : null;
  const reading = useMonitor((s) => (live ? s.byHost[live.id] : undefined));
  usePolling(live?.id ?? null, interval);
  return (
    <Page
      title="Monitor"
      description={`Read over SSH every ${interval} seconds while this screen is open. Nothing is installed on the host.`}
      actions={<HostPicker value={host?.id ?? null} onChange={(monitorHost) => useUi.setState({ monitorHost })} />}
    >
      {live ? <MonitorView name={live.name} reading={reading} /> : <NotMonitored host={host} />}
    </Page>
  );
}

function NotMonitored({ host }: { host: Host | undefined }) {
  if (!host) {
    return <EmptyState icon={IconActivity} title="Choose a host" description="Its processor, memory, disks and latency appear here." />;
  }
  if (host.session_mode === "managed") {
    return (
      <EmptyState
        icon={IconActivity}
        title={`${host.name} has no metrics here`}
        description="Your server holds this connection, so this computer cannot read its metrics."
      />
    );
  }
  return (
    <EmptyState icon={IconActivity} title={`${host.name} is not connected`} description="Metrics use the connection of an open terminal.">
      <Button variant="primary" onClick={() => openHost(host)}>Connect</Button>
    </EmptyState>
  );
}
