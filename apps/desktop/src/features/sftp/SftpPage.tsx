import {
  IconArrowUp, IconCornerDownRight, IconFile, IconFileUnknown, IconFolder, IconFolderPlus, IconSitemap,
  IconRefresh, IconUpload,
} from "@tabler/icons-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { Button, IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { TextField } from "@/components/ui/Field";
import { ActionMenu, ContextActions, type MenuItem } from "@/components/ui/Menu";
import { Select } from "@/components/ui/Select";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useTransfers } from "@/stores/transfers";
import { useUi } from "@/stores/ui";
import type { EnodiaError, Listing, RemoteEntry } from "@/types";
import { ConnectGate } from "./ConnectGate";
import { breadcrumbs, formatDate, formatMode, formatSize, joinPath } from "./format";
import { TransferQueue } from "./TransferQueue";

export function SftpPage() {
  const hosts = useLibrary((s) => s.hosts);
  const selected = useUi((s) => s.filesHost);
  const host = hosts.find((h) => h.id === selected);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex h-10 shrink-0 items-center gap-2 border-b border-line bg-surface px-3">
        <h1 className="text-panel font-medium">Files</h1>
        <div className="w-56">
          <Select
            aria-label="Host"
            value={host?.id ?? ""}
            onChange={(id) => useUi.setState({ filesHost: id || null })}
            options={[{ value: "", label: "Choose a host…" }, ...hosts.map((h) => ({ value: h.id, label: h.name }))]}
            compact
          />
        </div>
      </header>
      <div className="min-h-0 flex-1">
        {host ? (
          <Browser key={host.id} hostId={host.id} />
        ) : (
          <EmptyState
            icon={IconSitemap}
            title={hosts.length ? "Choose a host to browse its files" : "No hosts yet"}
            description={hosts.length ? undefined : "Add a host first, then browse its files here."}
          />
        )}
      </div>
      <TransferQueue />
    </div>
  );
}

const ICONS = { directory: IconFolder, file: IconFile, symlink: IconCornerDownRight, other: IconFileUnknown };

function Browser({ hostId }: { hostId: string }) {
  const [listing, setListing] = useState<Listing | null>(null);
  const [error, setError] = useState<EnodiaError | null>(null);
  const [pending, setPending] = useState(false);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [naming, setNaming] = useState<{ from: string | null } | null>(null);
  const request = useRef(0);

  const load = useCallback(
    async (path: string | null, connect?: { password: string | null }) => {
      // Only the latest navigation may update the view.
      const id = ++request.current;
      setPending(true);
      try {
        if (connect) await ipc.sftp.open(hostId, connect.password);
        const next = await ipc.sftp.list(hostId, path);
        if (id !== request.current) return;
        setListing(next);
        setSelected(new Set());
        setError(null);
        useUi.setState((s) => ({ filesPath: { ...s.filesPath, [hostId]: next.path } }));
      } catch (caught) {
        if (id !== request.current) return;
        const failure = toError(caught);
        // A folder that cannot be opened keeps the current one on screen.
        if (connect || failure.code === "disconnected" || failure.code === "timeout") setError(failure);
        else notify(failure.message, "error");
      } finally {
        if (id === request.current) setPending(false);
      }
    },
    [hostId],
  );

  useEffect(() => {
    // Reads through IPC; state changes only after it answers.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void load(useUi.getState().filesPath[hostId] ?? null, { password: null });
  }, [load, hostId]);

  // Finished uploads show up without a manual refresh.
  const path = listing?.path ?? null;
  const uploaded = useTransfers(
    (s) =>
      Object.values(s.byId).filter(
        (t) => t.host_id === hostId && t.direction === "upload" && t.state.status === "completed" && path !== null &&
          t.remote.slice(0, t.remote.lastIndexOf("/") || 1) === path,
      ).length,
  );
  const seen = useRef(uploaded);
  useEffect(() => {
    if (uploaded > seen.current) void load(path);
    seen.current = uploaded;
  }, [uploaded, load, path]);

  if (error) {
    return (
      <ConnectGate
        error={error}
        pending={pending}
        onConnect={(password) => void load(path, { password })}
        onCancel={() => useUi.setState({ filesHost: null })}
      />
    );
  }
  if (!listing) return <p className="p-4 text-body text-muted">Connecting…</p>;

  const directory = listing.path;
  const act = async (work: () => Promise<unknown>) => {
    try {
      await work();
    } catch (caught) {
      notify(toError(caught).message, "error");
    }
  };
  const open = (entry: RemoteEntry) => {
    if (entry.usable && (entry.kind === "directory" || entry.kind === "symlink")) void load(joinPath(directory, entry.name));
  };
  const download = (names: string[]) => act(() => ipc.sftp.download(hostId, directory, names));
  const remove = async (names: string[]) => {
    const folders = listing.entries.some((e) => names.includes(e.name) && e.kind === "directory");
    const ok = await confirm({
      title: names.length === 1 ? `Delete ${names[0] ?? ""}?` : `Delete ${names.length} items?`,
      description: folders
        ? "Folders are deleted with everything inside. Links are removed, not what they point to. This cannot be undone."
        : "This cannot be undone.",
      confirm: "Delete",
      destructive: true,
    });
    if (!ok) return;
    for (const name of names) {
      try {
        await ipc.sftp.remove(hostId, directory, name);
      } catch (caught) {
        notify(`${name}: ${toError(caught).message}`, "error");
      }
    }
    void load(directory);
  };
  const usable = listing.entries.filter((e) => selected.has(e.name));
  const files = usable.filter((e) => e.kind !== "directory").map((e) => e.name);
  const toggle = (name: string) =>
    setSelected((current) => {
      const next = new Set(current);
      if (!next.delete(name)) next.add(name);
      return next;
    });

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-9 shrink-0 items-center gap-1 border-b border-line px-2">
        <IconButton label="Parent folder" disabled={directory === "/"} onClick={() => void load(joinPath(directory, ".."))}>
          <IconArrowUp size={16} aria-hidden />
        </IconButton>
        <IconButton label="Refresh" onClick={() => void load(directory)}>
          <IconRefresh size={16} className={cn(pending && "animate-spin")} aria-hidden />
        </IconButton>
        <nav aria-label="Path" className="flex min-w-0 flex-1 items-center overflow-x-auto text-body [scrollbar-width:none]">
          {breadcrumbs(directory).map((step, index, all) => (
            <span key={step.path} className="flex shrink-0 items-center">
              {index > 1 && <span className="text-subtle">/</span>}
              <button
                type="button"
                aria-current={index === all.length - 1 ? "page" : undefined}
                onClick={() => void load(step.path)}
                className="rounded-control px-1 py-0.5 hover:bg-raised aria-[current=page]:font-medium"
              >
                {step.label}
              </button>
            </span>
          ))}
        </nav>
        {usable.length > 0 && (
          <>
            <Button disabled={files.length === 0} onClick={() => void download(files)}>
              Download
            </Button>
            <Button variant="destructive" onClick={() => void remove(usable.map((e) => e.name))}>
              Delete
            </Button>
          </>
        )}
        <IconButton label="New folder" onClick={() => setNaming({ from: null })}>
          <IconFolderPlus size={16} aria-hidden />
        </IconButton>
        <Button onClick={() => void act(() => ipc.sftp.upload(hostId, directory))}>
          <IconUpload size={14} aria-hidden /> Upload…
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {listing.truncated && (
          <p role="status" className="border-b border-line px-3 py-1 text-body text-warning">
            This folder is very large. Only the first {listing.entries.length} items are shown.
          </p>
        )}
        {listing.entries.length === 0 ? (
          <EmptyState icon={IconFolder} title="This folder is empty" />
        ) : (
          <table className="w-full table-fixed text-left text-body">
            <thead className="sticky top-0 z-10 bg-surface text-label text-muted">
              <tr className="h-7">
                <th scope="col" className="w-8" aria-label="Selected" />
                <th scope="col" className="font-medium">Name</th>
                <th scope="col" className="w-24 font-medium">Size</th>
                <th scope="col" className="w-44 font-medium max-[900px]:hidden">Modified</th>
                <th scope="col" className="w-28 font-medium max-[900px]:hidden">Permissions</th>
                <th scope="col" className="w-9" aria-label="Actions" />
              </tr>
            </thead>
            <tbody>
              {listing.entries.map((entry) => {
                const Icon = ICONS[entry.kind];
                const opens = entry.kind === "directory" || entry.kind === "symlink";
                const items: MenuItem[] = !entry.usable
                  ? []
                  : [
                    ...(opens ? [{ label: "Open", onSelect: () => open(entry) }] : []),
                    ...(entry.kind === "directory"
                      ? []
                      : [{ label: "Download…", onSelect: () => void download([entry.name]) }]),
                    { label: "Rename", onSelect: () => setNaming({ from: entry.name }) },
                    { label: "Delete", destructive: true, onSelect: () => void remove([entry.name]) },
                  ];
                return (
                  <ContextActions key={entry.name} items={items}>
                    <tr
                      onDoubleClick={() => open(entry)}
                      className={cn("h-7 [contain-intrinsic-size:28px] [content-visibility:auto]", selected.has(entry.name) ? "bg-selected" : "hover:bg-raised data-[state=open]:bg-raised")}
                    >
                      <td className="pl-2">
                        <input
                          type="checkbox"
                          aria-label={`Select ${entry.name}`}
                          checked={selected.has(entry.name)}
                          disabled={!entry.usable}
                          onChange={() => toggle(entry.name)}
                          className="size-4 align-middle accent-(--accent-solid)"
                        />
                      </td>
                      <td>
                        <span className="flex min-w-0 items-center gap-2">
                          <Icon size={14} className="shrink-0 text-subtle" role="img" aria-label={entry.kind} />
                          {opens && entry.usable ? (
                            <button type="button" className="truncate hover:underline" onClick={() => open(entry)}>
                              {entry.name}
                            </button>
                          ) : (
                            <span className={cn("truncate", !entry.usable && "text-subtle")} title={entry.usable ? undefined : "This name cannot be used here."}>
                              {entry.name}
                            </span>
                          )}
                          {entry.kind === "symlink" && <span className="text-meta text-subtle">link</span>}
                        </span>
                      </td>
                      <td className="text-muted">{entry.kind === "file" ? formatSize(entry.size) : "—"}</td>
                      <td className="truncate text-muted max-[900px]:hidden">{formatDate(entry.modified)}</td>
                      <td className="font-mono text-label text-muted max-[900px]:hidden">{formatMode(entry.mode)}</td>
                      <td>
                        {entry.usable && (
                          <ActionMenu label={`Actions for ${entry.name}`} items={items} />
                        )}
                      </td>
                    </tr>
                  </ContextActions>
                );
              })}
            </tbody>
          </table>
        )}
      </div>
      {naming && (
        <NameDialog
          from={naming.from}
          onClose={() => setNaming(null)}
          onSubmit={async (name) => {
            if (naming.from === null) await ipc.sftp.createDirectory(hostId, directory, name);
            else await ipc.sftp.rename(hostId, directory, naming.from, name);
            void load(directory);
          }}
        />
      )}
    </div>
  );
}

function NameDialog({ from, onSubmit, onClose }: { from: string | null; onSubmit: (name: string) => Promise<void>; onClose: () => void }) {
  const [name, setName] = useState(from ?? "");
  const { pending, error, run } = useAction();
  return (
    <Dialog title={from === null ? "New folder" : "Rename"} onClose={onClose}>
      <FormBody
        submit={from === null ? "Create" : "Rename"}
        pending={pending}
        error={error?.message}
        disabled={!name || name === from}
        onSubmit={() => void run(() => onSubmit(name)).then((ok) => ok && onClose())}
        onCancel={onClose}
      >
        <TextField label="Name" value={name} onChange={setName} />
      </FormBody>
    </Dialog>
  );
}
