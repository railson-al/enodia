import { LayoutPanelLeft } from "lucide-react";
import { DropdownMenu } from "radix-ui";
import { useState } from "react";
import { IconButton } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { TextField } from "@/components/ui/Field";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import { describeLayout, useWorkspace } from "@/stores/workspace";
import type { WorkspaceLayout } from "@/types";

const ITEM = "flex h-7 items-center rounded-control px-2 text-body outline-none data-disabled:opacity-40 data-highlighted:bg-selected";

/** Opens the tabs disconnected; the user decides what to connect. */
export function openWorkspace(layout: WorkspaceLayout): void {
  useWorkspace.getState().restore(layout, false);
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
          <IconButton label="Workspaces" className="mr-0.5 ml-auto self-center" disabled={!unlocked}>
            <LayoutPanelLeft size={16} aria-hidden />
          </IconButton>
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content align="end" className="z-50 max-h-80 min-w-52 overflow-y-auto rounded-menu border border-line bg-raised p-1 shadow-lg">
            <DropdownMenu.Item className={ITEM} disabled={empty} onSelect={() => setSaving(true)}>
              Save open tabs as workspace…
            </DropdownMenu.Item>
            {workspaces.length > 0 && <DropdownMenu.Separator className="my-1 h-px bg-line" />}
            {workspaces.map((layout) => (
              <DropdownMenu.Sub key={layout.id}>
                <DropdownMenu.SubTrigger className={ITEM}>{layout.name}</DropdownMenu.SubTrigger>
                <DropdownMenu.Portal>
                  <DropdownMenu.SubContent className="z-50 min-w-32 rounded-menu border border-line bg-raised p-1 shadow-lg">
                    <DropdownMenu.Item className={ITEM} onSelect={() => openWorkspace(layout)}>
                      Open
                    </DropdownMenu.Item>
                    <DropdownMenu.Item className={`${ITEM} text-danger`} onSelect={() => void remove(layout)}>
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
