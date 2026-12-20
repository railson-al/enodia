import { IconChevronRight, IconLayoutDashboard } from "@tabler/icons-react";
import { DropdownMenu } from "radix-ui";
import { useState } from "react";
import { IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { TextField } from "@/components/ui/Field";
import { MENU_CONTENT, MENU_ITEM, MENU_SEPARATOR } from "@/components/ui/menuStyles";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { useUi } from "@/stores/ui";
import { describeLayout, useWorkspace } from "@/stores/workspace";
import type { WorkspaceLayout } from "@/types";

/** Opens the tabs disconnected; the user decides what to connect. */
export function openWorkspace(layout: WorkspaceLayout): void {
  useWorkspace.getState().restore(layout, false);
  useUi.setState({ view: "terminal" });
}

export function WorkspaceMenu() {
  const workspaces = useLibrary((s) => s.workspaces);
  const unlocked = useLibrary((s) => s.vault?.state === "unlocked");
  const empty = useWorkspace((s) => s.tabs.length === 0);
  const [saving, setSaving] = useState(false);
  const remove = async (layout: WorkspaceLayout) => {
    const ok = await confirm({
      title: `Delete ${layout.name}?`, description: "Open tabs and hosts are kept.", confirm: "Delete workspace", destructive: true,
    });
    if (ok) await ipc.workspaces.remove(layout.id).catch((e: unknown) => notify(toError(e).message, "error"));
  };
  return (
    <>
      <DropdownMenu.Root>
        <DropdownMenu.Trigger asChild>
          <IconButton label="Workspaces" disabled={!unlocked}>
            <IconLayoutDashboard size={18} aria-hidden />
          </IconButton>
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content align="end" className={cn(MENU_CONTENT, "max-h-80 min-w-52 overflow-y-auto")}>
            <DropdownMenu.Item className={MENU_ITEM} disabled={empty} onSelect={() => setSaving(true)}>
              Save open tabs as workspace…
            </DropdownMenu.Item>
            {workspaces.length > 0 && <DropdownMenu.Separator className={MENU_SEPARATOR} />}
            {workspaces.map((layout) => (
              <DropdownMenu.Sub key={layout.id}>
                <DropdownMenu.SubTrigger className={cn(MENU_ITEM, "justify-between data-[state=open]:bg-hover")}>
                  {layout.name}
                  <IconChevronRight size={14} className="text-muted" aria-hidden />
                </DropdownMenu.SubTrigger>
                <DropdownMenu.Portal>
                  <DropdownMenu.SubContent className={cn(MENU_CONTENT, "min-w-40")}>
                    <DropdownMenu.Item className={MENU_ITEM} onSelect={() => openWorkspace(layout)}>
                      Open
                    </DropdownMenu.Item>
                    <DropdownMenu.Item className={cn(MENU_ITEM, "text-danger")} onSelect={() => void remove(layout)}>
                      Delete
                    </DropdownMenu.Item>
                  </DropdownMenu.SubContent>
                </DropdownMenu.Portal>
              </DropdownMenu.Sub>
            ))}
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
      {saving && <SaveWorkspace workspaces={workspaces} onClose={() => setSaving(false)} />}
    </>
  );
}

function SaveWorkspace({ workspaces, onClose }: { workspaces: WorkspaceLayout[]; onClose: () => void }) {
  const [name, setName] = useState("");
  const { pending, error, run } = useAction();
  const existing = workspaces.find((w) => w.name.toLowerCase() === name.trim().toLowerCase());
  const save = () => {
    const { tabs, activeTab } = useWorkspace.getState();
    void run(() =>
      ipc.workspaces.save(describeLayout(tabs, activeTab, existing?.id ?? crypto.randomUUID(), name.trim())),
    ).then((ok) => ok && onClose());
  };
  return (
    <Dialog title="Save workspace" description="Saves tabs and splits, not what is on screen." onClose={onClose}>
      <FormBody submit={existing ? "Replace" : "Save"} pending={pending} error={error?.message} disabled={!name.trim()} onSubmit={save} onCancel={onClose}>
        <TextField label="Workspace name" hint={existing ? "This replaces the existing workspace." : undefined} value={name} onChange={setName} />
      </FormBody>
    </Dialog>
  );
}
