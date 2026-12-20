import {
  IconActivity, IconDownload, IconFolder, IconFolderPlus, IconKey, IconPassword, IconPlus, IconServer2, IconTerminal2,
} from "@tabler/icons-react";
import { useMemo, useState, type FormEvent } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { Page } from "@/components/shared/Page";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { ActionMenu, ContextActions } from "@/components/ui/Menu";
import { useLibrary } from "@/stores/library";
import { useConnectedHosts } from "@/stores/workspace";
import type { Host } from "@/types";
import {
  browseFiles, connectTo, destination, ENVIRONMENTS, formatAgo, openHost, openLocal, parseDestination, showMonitor,
} from "./actions";
import { CustomIcon } from "./Appearance";
import { buildSections } from "./tree";
import { useHostActions } from "./useHostActions";
import { useHostDrag } from "./useHostDrag";

export const HOST_SEARCH_LABEL = "Search or connect";

const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;

export function HostsPage() {
  const { hosts, groups, loading } = useLibrary();
  const connected = useConnectedHosts();
  const [query, setQuery] = useState("");
  const { edit, hostMenu, groupMenu, dialogs } = useHostActions();
  const drag = useHostDrag();
  const sections = useMemo(() => buildSections(groups, hosts, query), [groups, hosts, query]);
  const address = parseDestination(query);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const only = sections.length === 1 && sections[0]?.hosts.length === 1 ? sections[0].hosts[0] : undefined;
    if (address) void connectTo(address).then(() => setQuery(""));
    else if (only && query.trim()) openHost(only);
  };

  const roots = groups.filter((group) => !group.parent_id).length;
  const here = hosts.filter((host) => connected.has(host.id)).length;
  const summary =
    `${plural(hosts.length, "host")}${roots > 0 ? ` in ${plural(roots, "group")}` : ""}, ` +
    (here > 0 ? `${here} connected now.` : "none connected now.");

  return (
    <Page
      title="Hosts"
      description={hosts.length > 0 ? summary : "The computers you connect to."}
      actions={
        <>
          <IconButton label="New group" className="size-10" onClick={() => edit({ type: "group" })}>
            <IconFolderPlus size={18} aria-hidden />
          </IconButton>
          <Button onClick={() => edit({ type: "import" })}>
            <IconDownload size={16} aria-hidden /> Import SSH config
          </Button>
          <Button variant="primary" onClick={() => edit({ type: "host" })}>
            <IconPlus size={16} aria-hidden /> New host
          </Button>
        </>
      }
    >
      <form
        role="search"
        onSubmit={submit}
        className="flex items-center gap-3 rounded-pane border border-control py-1.5 pr-1.5 pl-4.5 focus-within:border-accent"
      >
        <input
          type="search"
          aria-label={HOST_SEARCH_LABEL}
          placeholder="Search, or type user@address to connect"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          className="h-10 min-w-0 flex-1 bg-transparent text-lead outline-none"
        />
        {address && (
          <Button type="submit" variant="primary">
            Connect
          </Button>
        )}
        <Button variant="ghost" onClick={openLocal}>
          <IconTerminal2 size={16} aria-hidden /> Local terminal
        </Button>
      </form>

      {sections.length === 0 && !loading ? (
        query ? (
          <p role="status" className="px-3 text-body text-muted">
            {address ? "Connect directly, without saving the host." : "No hosts match your search."}
          </p>
        ) : (
          <EmptyState icon={IconServer2} title="No hosts yet" description="Add a host or import your SSH config.">
            <Button variant="primary" onClick={() => edit({ type: "host" })}>Add host</Button>
            <Button onClick={() => edit({ type: "import" })}>Import</Button>
          </EmptyState>
        )
      ) : (
        <div className="flex flex-1 flex-col gap-5.5" {...drag.listProps}>
          {sections.map(({ group, parents, hosts: inside }) => {
            const title = group?.name ?? (sections.length === 1 ? "All hosts" : "Ungrouped");
            return (
              <section
                key={group?.id ?? "outside"}
                aria-label={title}
                {...drag.groupProps(group)}
                className={cn("rounded-row", drag.onGroup(group?.id ?? null) && "shadow-[0_0_0_2px_var(--accent)]")}
              >
                <header className="mb-1 flex min-h-7.75 items-center gap-2 border-b border-line pr-2 pl-3">
                  <h2 className="text-lead font-semibold">{title}</h2>
                  {parents.length > 0 && <span className="text-label text-muted">in {parents.join(" / ")}</span>}
                  <span className="flex-1" />
                  {group && <ActionMenu label={`Actions for ${title}`} size="sm" items={groupMenu(group)} />}
                </header>
                {inside.length === 0 && <p className="px-3 py-3 text-label text-muted">No hosts in this group.</p>}
                <ul>
                  {inside.map((host) => (
                    <ContextActions key={host.id} items={hostMenu(host)}>
                      <li
                        {...drag.hostProps(host)}
                        className={cn(
                          "flex min-h-13 items-center gap-4 rounded-row pr-2 pl-3 transition-colors duration-150 hover:bg-hover data-[state=open]:bg-hover",
                          drag.dragging === host.id && "opacity-50",
                          drag.hostMark(host.id),
                        )}
                      >
                        <HostRow host={host} connected={connected.has(host.id)} />
                        <span className="flex shrink-0 items-center gap-0.5">
                          <IconButton label={`Files of ${host.name}`} onClick={() => browseFiles(host)}>
                            <IconFolder size={18} aria-hidden />
                          </IconButton>
                          <IconButton label={`Monitor of ${host.name}`} onClick={() => showMonitor(host)}>
                            <IconActivity size={18} aria-hidden />
                          </IconButton>
                          <ActionMenu label={`Actions for ${host.name}`} items={hostMenu(host)} />
                          <Button
                            size="md"
                            className="ml-2 w-24"
                            aria-label={`${connected.has(host.id) ? "Open" : "Connect to"} ${host.name}`}
                            onClick={() => openHost(host)}
                          >
                            {connected.has(host.id) ? "Open" : "Connect"}
                          </Button>
                        </span>
                      </li>
                    </ContextActions>
                  ))}
                </ul>
              </section>
            );
          })}
        </div>
      )}
      {dialogs}
    </Page>
  );
}

function HostRow({ host, connected }: { host: Host; connected: boolean }) {
  const identity = useLibrary((s) => s.identities.find((i) => i.id === host.identity_id));
  const last = useLibrary((s) => s.lastConnected[host.id]);
  const IdentityIcon = identity?.kind === "password" ? IconPassword : IconKey;
  return (
    <>
      <ConnectedDot on={connected} />
      <button type="button" tabIndex={-1} onClick={() => openHost(host)} className="min-w-0 flex-3 text-left">
        <span className="flex items-center gap-2.5">
          <CustomIcon host={host} />
          <span className="truncate font-medium">{host.name}</span>
          <EnvironmentLabel host={host} />
        </span>
        <span className="block truncate font-mono text-meta text-muted">{destination(host)}</span>
      </button>
      <span className="flex min-w-0 flex-1 items-center gap-1.5 text-label text-muted max-[1080px]:hidden">
        {identity && (
          <>
            <IdentityIcon size={14} className="shrink-0" aria-hidden />
            <span className="truncate">{identity.name}</span>
          </>
        )}
      </span>
      <span className={cn("min-w-0 flex-1 truncate text-label max-[900px]:hidden", connected ? "text-accent" : "text-muted")}>
        {connected ? "Connected" : last ? formatAgo(last) : "Never connected"}
      </span>
    </>
  );
}

/** The text next to it says the same, so it stays decorative. */
export function ConnectedDot({ on }: { on: boolean }) {
  return <span aria-hidden className={cn("size-2 shrink-0 rounded-full border-[1.5px]", on ? "border-accent bg-accent" : "border-idle")} />;
}

export function EnvironmentLabel({ host: { environment } }: { host: Host }) {
  if (!ENVIRONMENTS[environment]) return null;
  return (
    <span className={cn("shrink-0 text-label", environment === "production" ? "font-medium text-danger" : "text-muted")}>
      {ENVIRONMENTS[environment]}
    </span>
  );
}
