import { existingController } from "@/features/terminal/controller";
import { ipc } from "@/services/ipc";
import { confirm, notify } from "@/stores/dialogs";
import { findHost, useLibrary } from "@/stores/library";
import { useUi } from "@/stores/ui";
import { activeLeaf, useWorkspace } from "@/stores/workspace";
import type { ReviewReason, Snippet } from "@/types";

const REASONS: Record<ReviewReason, string> = {
  multiline: "It has several lines.",
  potentially_destructive: "It may delete or change data.",
  control_characters: "It has hidden control characters, which are removed.",
};

function target() {
  const leaf = activeLeaf(useWorkspace.getState());
  const controller = existingController(leaf?.id);
  if (!leaf || !controller?.writable) {
    notify("Focus a connected terminal first.", "error");
    return null;
  }
  const { source } = leaf;
  const host = source.type === "host" ? findHost(useLibrary.getState(), source.host_id) : undefined;
  const name = source.type === "host" ? (host?.name ?? "the host") : "this computer";
  return { controller, name, production: host?.environment === "production" };
}

/** Where a snippet would go now, or null while no focused terminal is connected. */
export function useTargetName(): string | null {
  const leaf = useWorkspace(activeLeaf);
  const connected = useWorkspace((s) => s.states[s.sessions[leaf?.id ?? ""] ?? ""]?.status === "connected");
  const source = leaf?.source;
  const host = useLibrary((s) => (source?.type === "host" ? findHost(s, source.host_id) : undefined));
  if (!source || !connected) return null;
  return source.type === "host" ? (host?.name ?? "the host") : "this computer";
}

const showTerminal = () => useUi.setState({ view: "terminal" });

/** Puts the text at the prompt. A multiline text may still run, so it asks. */
export async function insertSnippet(snippet: Snippet): Promise<void> {
  const found = target();
  if (!found) return;
  const body = snippet.body.replace(/[\r\n]+$/, "");
  const reasons = await ipc.snippets.review(body);
  const asks = reasons.filter((reason) => reason !== "potentially_destructive");
  if (asks.length > 0) {
    const ok = await confirm({
      title: `Insert into ${found.name}?`,
      description: `${asks.map((r) => REASONS[r]).join(" ")} Some shells run each line as it arrives.`,
      confirm: "Insert",
      preview: body,
    });
    if (!ok) return;
  }
  showTerminal();
  found.controller.insert(body);
}

export async function runSnippet(snippet: Snippet): Promise<void> {
  const found = target();
  if (!found) return;
  const reasons = await ipc.snippets.review(snippet.body);
  if (reasons.length > 0 || found.production) {
    const ok = await confirm({
      title: `Run on ${found.name}?`,
      description: [...(found.production ? ["This is a production host."] : []), ...reasons.map((r) => REASONS[r])].join(" "),
      confirm: "Run",
      destructive: reasons.includes("potentially_destructive"),
      preview: snippet.body,
    });
    if (!ok) return;
  }
  showTerminal();
  found.controller.run(snippet.body);
}
