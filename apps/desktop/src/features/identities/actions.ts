import { notify } from "@/stores/dialogs";
import type { Identity } from "@/types";

export async function copyPublicKey(identity: Identity): Promise<void> {
  await navigator.clipboard.writeText(identity.public_key ?? "");
  notify("Public key copied.");
}
