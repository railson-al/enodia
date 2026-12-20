import { Select } from "@/components/ui/Select";
import { findHost, useLibrary } from "@/stores/library";
import { useConnectedHosts } from "@/stores/workspace";

/** Chooses the host of a screen. Hosts with a session come first. */
export function HostPicker({ value, onChange }: { value: string | null; onChange: (id: string | null) => void }) {
  const { hosts, unsaved } = useLibrary();
  const connected = useConnectedHosts();
  const all = [...hosts, ...unsaved.filter((host) => connected.has(host.id) || host.id === value)];
  const ordered = [...all.filter((h) => connected.has(h.id)), ...all.filter((h) => !connected.has(h.id))];
  return (
    <div className="w-64">
      <Select
        aria-label="Host"
        value={findHost({ hosts, unsaved }, value)?.id ?? ""}
        onChange={(id) => onChange(id || null)}
        options={[
          { value: "", label: "Choose a host…" },
          ...ordered.map((h) => ({ value: h.id, label: connected.has(h.id) ? `${h.name} (connected)` : h.name })),
        ]}
      />
    </div>
  );
}
