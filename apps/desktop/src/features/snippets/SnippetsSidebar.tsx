import { IconCode, IconCursorText, IconPlayerPlay, IconPlus } from "@tabler/icons-react";
import { useState } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { SearchInput, SidebarHeader } from "@/components/shared/SidebarHeader";
import { Button, IconButton } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { TextArea, TextField } from "@/components/ui/Field";
import { ActionMenu, ContextActions, type MenuItem } from "@/components/ui/Menu";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import type { Snippet } from "@/types";
import { insertSnippet, runSnippet } from "./actions";

const report = (work: Promise<unknown>) => void work.catch((error: unknown) => notify(toError(error).message, "error"));

export function SnippetsSidebar() {
  const snippets = useLibrary((s) => s.snippets);
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState<Snippet | "new" | null>(null);
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = snippets.filter((s) => {
    const text = [s.title, s.description, ...s.tags].join("\n").toLowerCase();
    return words.every((word) => text.includes(word));
  });
  const remove = async (snippet: Snippet) => {
    const ok = await confirm({
      title: `Delete ${snippet.title}?`, description: "This cannot be undone.", confirm: "Delete snippet", destructive: true,
    });
    if (ok) await ipc.snippets.remove(snippet.id);
  };
  const menuFor = (snippet: Snippet): MenuItem[] => [
    { label: "Edit", onSelect: () => setEditing(snippet) },
    { label: "Delete", destructive: true, onSelect: () => report(remove(snippet)) },
  ];
  return (
    <>
      <SidebarHeader title="Snippets">
        <IconButton label="New snippet" onClick={() => setEditing("new")}>
          <IconPlus size={16} aria-hidden />
        </IconButton>
      </SidebarHeader>
      <SearchInput label="Search snippets" value={query} onChange={setQuery} />
      {shown.length === 0 ? (
        <EmptyState icon={IconCode} title={query ? "No matching snippets" : "No snippets yet"} description={query ? undefined : "Save commands you use often."}>
          {!query && (
            <Button variant="primary" onClick={() => setEditing("new")}>
              Add snippet
            </Button>
          )}
        </EmptyState>
      ) : (
        <ul className="min-h-0 flex-1 overflow-y-auto pb-2">
          {shown.map((snippet) => {
            const items = menuFor(snippet);
            return (
              <ContextActions key={snippet.id} items={items}>
                <li className="flex items-center gap-0.5 py-1 pr-1 pl-3 hover:bg-raised data-[state=open]:bg-raised">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-body" title={snippet.description || undefined}>{snippet.title}</p>
                    <p className="truncate font-mono text-meta text-subtle">{snippet.body}</p>
                  </div>
                  <IconButton label={`Insert ${snippet.title}`} onClick={() => report(insertSnippet(snippet))}>
                    <IconCursorText size={14} aria-hidden />
                  </IconButton>
                  <IconButton label={`Run ${snippet.title}`} onClick={() => report(runSnippet(snippet))}>
                    <IconPlayerPlay size={14} aria-hidden />
                  </IconButton>
                  <ActionMenu label={`Actions for ${snippet.title}`} items={items} />
                </li>
              </ContextActions>
            );
          })}
        </ul>
      )}
      {editing && <SnippetDialog snippet={editing === "new" ? undefined : editing} onClose={() => setEditing(null)} />}
    </>
  );
}

function SnippetDialog({ snippet, onClose }: { snippet?: Snippet; onClose: () => void }) {
  const [draft, setDraft] = useState<Snippet>(
    () => snippet ?? { id: crypto.randomUUID(), title: "", description: "", body: "", tags: [] },
  );
  const [tags, setTags] = useState(draft.tags.join(", "));
  const { pending, error, run } = useAction();
  const set = (patch: Partial<Snippet>) => setDraft((current) => ({ ...current, ...patch }));
  const save = () => void run(() => ipc.snippets.save({ ...draft, tags: tags.split(",") })).then((ok) => ok && onClose());
  return (
    <Dialog title={snippet ? "Edit snippet" : "New snippet"} onClose={onClose}>
      <FormBody submit="Save" pending={pending} error={error?.message} disabled={!draft.title.trim() || !draft.body} onSubmit={save} onCancel={onClose}>
        <TextField label="Title" value={draft.title} onChange={(title) => set({ title })} />
        <TextField label="Description" value={draft.description} onChange={(description) => set({ description })} />
        <TextArea label="Command" mono rows={6} value={draft.body} onChange={(body) => set({ body })} />
        <TextField label="Tags" hint="Separated by commas." value={tags} onChange={setTags} />
      </FormBody>
    </Dialog>
  );
}
