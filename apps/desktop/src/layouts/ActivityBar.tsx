import {
  IconCode, IconSitemap, IconKey, IconRefresh, IconServer2, IconSettings, type TablerIcon,
} from "@tabler/icons-react";
import { IconButton } from "@/components/ui/Button";
import { cn } from "@/components/ui/cn";
import { useUi, type View } from "@/stores/ui";

const ITEMS: { view: View; label: string; icon: TablerIcon }[] = [
  { view: "hosts", label: "Hosts", icon: IconServer2 },
  { view: "sftp", label: "SFTP", icon: IconSitemap },
  { view: "identities", label: "Identities", icon: IconKey },
  { view: "snippets", label: "Snippets", icon: IconCode },
  { view: "sync", label: "Sync & devices", icon: IconRefresh },
];

export function ActivityBar() {
  return (
    <nav aria-label="Main" className="flex w-11 shrink-0 flex-col items-center gap-1 border-r border-line bg-surface py-2">
      {ITEMS.map((item) => (
        <Item key={item.view} {...item} />
      ))}
      <div className="flex-1" />
      <Item view="settings" label="Settings" icon={IconSettings} />
    </nav>
  );
}

function Item({ view, label, icon: Icon }: (typeof ITEMS)[number]) {
  const active = useUi((s) => s.view === view);
  const setView = useUi((s) => s.setView);
  return (
    <IconButton
      label={label}
      side="right"
      aria-current={active ? "page" : undefined}
      onClick={() => setView(view)}
      className={cn("size-8", active && "bg-selected text-text")}
    >
      <Icon size={18} aria-hidden />
    </IconButton>
  );
}
