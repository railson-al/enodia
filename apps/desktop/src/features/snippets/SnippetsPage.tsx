import { IconCode, IconCursorText, IconPlayerPlay, IconPlus } from "@tabler/icons-react";
import { useState } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { Page } from "@/components/shared/Page";
import { SearchInput } from "@/components/shared/SearchInput";
import { Button, IconButton } from "@/components/ui/Button";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { TextArea, TextField } from "@/components/ui/Field";
import { ActionMenu, ContextActions, type MenuItem } from "@/components/ui/Menu";
import { useAction } from "@/components/ui/useAction";
import { ipc, toError } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { useLibrary } from "@/stores/library";
import type { Snippet } from "@/types";
import { insertSnippet, runSnippet, useTargetName } from "./actions";

const report = (work: Promise<unknown>) => void work.catch((error: unknown) => notify(toError(error).message, "error"));

export function SnippetsPage() {
  const snippets = useLibrary((s) => s.snippets);
  const target = useTargetName();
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
    <Page
      title="Snippets"
      description={target ? `Commands you use often. They go to the terminal of ${target}.` : "Commands you use often. Connect a terminal to use them."}
      actions={
        <Button variant="primary" onClick={() => setEditing("new")}>
          <IconPlus size={16} aria-hidden /> New snippet
        </Button>
      }
    >
      {snippets.length > 0 && <SearchInput label="Search snippets" value={query} onChange={setQuery} />}
      {shown.length === 0 ? (
        <EmptyState icon={IconCode} title={query ? "No matching snippets" : "No snippets yet"} description={query ? undefined : "Save commands you use often."}>
          {!query && (
            <Button onClick={() => setEditing("new")}>
              Add snippet
            </Button>
          )}
        </EmptyState>
      ) : (
        <ul aria-label="Snippets" className="border-t border-line pt-1">
          {shown.map((snippet) => {
            const items = menuFor(snippet);
            return (
              <ContextActions key={snippet.id} items={items}>
                <li className="flex min-h-14 items-center gap-1 rounded-row py-1.5 pr-2 pl-3 transition-colors duration-150 hover:bg-hover data-[state=open]:bg-hover">
                  <div className="min-w-0 flex-1">
                    <p className="truncate"><span className="font-medium">{snippet.title}</span>{snippet.description && <span className="ml-2.5 text-label text-muted">{snippet.description}</span>}</p>
                    <p className="truncate font-mono text-meta text-muted">{snippet.body}</p>
                  </div>
                  <IconButton label={`Insert ${snippet.title}`} onClick={() => report(insertSnippet(snippet))}>
                    <IconCursorText size={18} aria-hidden />
                  </IconButton>
                  <IconButton label={`Run ${snippet.title}`} onClick={() => report(runSnippet(snippet))}>
                    <IconPlayerPlay size={18} aria-hidden />
                  </IconButton>
                  <ActionMenu label={`Actions for ${snippet.title}`} items={items} />
                </li>
              </ContextActions>
            );
          })}
        </ul>
      )}
      {editing && <SnippetDialog snippet={editing === "new" ? undefined : editing} onClose={() => setEditing(null)} />}
    </Page>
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
    <Dialog title={snippet ? "Edit snippet" : "New snippet"} sheet onClose={onClose}>
      <FormBody submit="Save" pending={pending} error={error?.message} disabled={!draft.title.trim() || !draft.body} onSubmit={save} onCancel={onClose}>
        <TextField label="Title" value={draft.title} onChange={(title) => set({ title })} />
        <TextField label="Description" value={draft.description} onChange={(description) => set({ description })} />
        <TextArea label="Command" mono rows={10} value={draft.body} onChange={(body) => set({ body })} />
        <TextField label="Tags" hint="Separated by commas." value={tags} onChange={setTags} />
      </FormBody>
    </Dialog>
  );
}
