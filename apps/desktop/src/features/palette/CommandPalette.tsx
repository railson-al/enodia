import { Command } from "cmdk";
import {
  IconBolt, IconCode, IconCornerDownLeft, IconLayoutDashboard, IconSettings,
} from "@tabler/icons-react";
import { Dialog as Radix } from "radix-ui";
import { useRef, type ReactNode } from "react";
import { BINDINGS, bindingFor, prettyKeys, type Action } from "@/app/keybindings";
import { perform } from "@/app/shortcuts";
import { cn } from "@/components/ui/cn";
import type { IconType } from "@/components/ui/icon";
import { keepOpenOnTitleBar, OVERLAY } from "@/components/ui/overlay";
import { returnFocus } from "@/components/ui/returnFocus";
import { insertSnippet } from "@/features/snippets/actions";
import { hostColor, hostIcon } from "@/features/hosts/hostIcons";
import { openWorkspace } from "@/features/workspaces/WorkspaceMenu";
import { toError } from "@/services/ipc";
import { notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { usePreferences } from "@/stores/preferences";
import { useUi, type View } from "@/stores/ui";
import { useWorkspace } from "@/stores/workspace";

const PAGES: { view: View; label: string }[] = [
  { view: "hosts", label: "Show hosts" },
  { view: "sftp", label: "Show files (SFTP)" },
  { view: "identities", label: "Show identities" },
  { view: "snippets", label: "Show snippets" },
  { view: "sync", label: "Show sync & devices" },
  { view: "settings", label: "Show settings" },
];

export function CommandPalette() {
  const open = useUi((s) => s.paletteOpen);
  const { hosts, snippets, workspaces } = useLibrary();
  const custom = usePreferences((s) => s.value.keybindings);
  const openTab = useWorkspace((s) => s.openTab);
  const chosen = useRef<(() => void) | null>(null);
  if (!open) return null;

  // Runs after the dialog gave focus back, so the action sees the terminal
  // or field the user came from.
  const choose = (action: () => void) => () => {
    chosen.current = action;
    useUi.setState({ paletteOpen: false });
  };

  return (
    <Radix.Root open onOpenChange={(next) => useUi.setState({ paletteOpen: next })}>
      <Radix.Portal>
        <Radix.Overlay className={cn(OVERLAY, "z-40")} />
        <Radix.Content
          onPointerDownOutside={keepOpenOnTitleBar}
          aria-describedby={undefined}
          onCloseAutoFocus={(event) => {
            returnFocus(event);
            const action = chosen.current;
            chosen.current = null;
            if (action) setTimeout(action);
          }}
          className="fixed top-[15%] left-1/2 z-40 w-[min(560px,calc(100vw-32px))] -translate-x-1/2 overflow-hidden rounded-dialog border border-line bg-surface shadow-xl"
        >
          <Radix.Title className="sr-only">Command palette</Radix.Title>
          <Command label="Command palette" loop>
            <Command.Input
              placeholder="Search hosts and actions"
              className="h-10 w-full border-b border-line bg-transparent px-4 text-field outline-none placeholder:text-subtle"
            />
            <Command.List className="max-h-[min(360px,60vh)] overflow-y-auto p-1">
              <Command.Empty className="p-4 text-center text-body text-muted">No results</Command.Empty>
              {hosts.length > 0 && (
                <Section heading="Hosts">
                  {hosts.map((host) => (
                    <Item
                      key={host.id}
                      id={`host ${host.id}`}
                      icon={hostIcon(host.icon)}
                      color={hostColor(host)}
                      label={host.name}
                      detail={`${host.username}@${host.address}`}
                      keywords={[host.address, host.username, ...host.tags]}
                      onSelect={choose(() => {
                        useUi.setState({ view: "hosts" });
                        openTab(host.name, { type: "host", host_id: host.id });
                      })}
                    />
                  ))}
                </Section>
              )}
              <Section heading="Actions">
                {(Object.keys(BINDINGS) as Action[])
                  .filter((action) => action !== "palette")
                  .map((action) => (
                    <Item
                      key={action}
                      id={`action ${action}`}
                      icon={IconBolt}
                      label={BINDINGS[action].label}
                      detail={prettyKeys(bindingFor(action, custom))}
                      onSelect={choose(() => perform(action))}
                    />
                  ))}
                {PAGES.map(({ view, label }) => (
                  <Item key={view} id={`page ${view}`} icon={IconSettings} label={label} onSelect={choose(() => useUi.setState({ view, sidebarOpen: true }))} />
                ))}
              </Section>
              {snippets.length > 0 && (
                <Section heading="Insert snippet">
                  {snippets.map((snippet) => (
                    <Item
                      key={snippet.id}
                      id={`snippet ${snippet.id}`}
                      icon={IconCode}
                      label={snippet.title}
                      keywords={snippet.tags}
                      onSelect={choose(() => void insertSnippet(snippet).catch((e: unknown) => notify(toError(e).message, "error")))}
                    />
                  ))}
                </Section>
              )}
              {workspaces.length > 0 && (
                <Section heading="Open workspace">
                  {workspaces.map((layout) => (
                    <Item key={layout.id} id={`workspace ${layout.id}`} icon={IconLayoutDashboard} label={layout.name} onSelect={choose(() => openWorkspace(layout))} />
                  ))}
                </Section>
              )}
            </Command.List>
          </Command>
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}

function Section({ heading, children }: { heading: string; children: ReactNode }) {
  return (
    <Command.Group
      heading={heading}
      className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-meta [&_[cmdk-group-heading]]:text-subtle"
    >
      {children}
    </Command.Group>
  );
}

interface ItemProps {
  id: string;
  icon: IconType;
  color?: string;
  label: string;
  detail?: string;
  keywords?: string[];
  onSelect: () => void;
}

function Item({ id, icon: Icon, color, label, detail, keywords = [], onSelect }: ItemProps) {
  return (
    <Command.Item
      value={id}
      keywords={[label, ...keywords]}
      onSelect={onSelect}
      className="group flex h-8 items-center gap-2 rounded-control px-2 text-body data-[selected=true]:bg-selected"
    >
      <Icon size={14} style={{ color }} className="shrink-0 text-subtle" aria-hidden />
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {detail && <span className="max-w-56 truncate text-label text-muted">{detail}</span>}
      <IconCornerDownLeft size={12} className="invisible text-subtle group-data-[selected=true]:visible" aria-hidden />
    </Command.Item>
  );
}
