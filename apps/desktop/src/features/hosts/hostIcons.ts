import {
  IconArchive, IconBolt, IconBox, IconBug, IconBuilding, IconChartBar, IconCloud, IconContainer, IconCpu, IconDatabase,
  IconDeviceDesktop, IconDeviceLaptop, IconFlask, IconHome, IconLock, IconMail, IconNetwork, IconRocket,
  IconRouter, IconServer2, IconShield, IconStar, IconTerminal, IconWorld,
} from "@tabler/icons-react";
import type { IconType } from "@/components/ui/icon";
import type { HostDraft } from "@/types";
import { HOST_LOGOS } from "./logos";

export interface Choice {
  /** Saved with the host, so a name never changes meaning. */
  value: string;
  label: string;
}

export const DEFAULT_ICON = "server";

export const HOST_ICONS: (Choice & { icon: IconType })[] = [
  { value: DEFAULT_ICON, label: "Server", icon: IconServer2 },
  { value: "database", label: "Database", icon: IconDatabase },
  { value: "storage", label: "Storage", icon: IconArchive },
  { value: "container", label: "Container", icon: IconContainer },
  { value: "box", label: "Box", icon: IconBox },
  { value: "cloud", label: "Cloud", icon: IconCloud },
  { value: "web", label: "Web", icon: IconWorld },
  { value: "network", label: "Network", icon: IconNetwork },
  { value: "router", label: "Router", icon: IconRouter },
  { value: "shield", label: "Firewall", icon: IconShield },
  { value: "lock", label: "Bastion", icon: IconLock },
  { value: "mail", label: "Mail", icon: IconMail },
  { value: "metrics", label: "Metrics", icon: IconChartBar },
  { value: "worker", label: "Worker", icon: IconBolt },
  { value: "compute", label: "Compute", icon: IconCpu },
  { value: "terminal", label: "Terminal", icon: IconTerminal },
  { value: "production", label: "Production", icon: IconRocket },
  { value: "staging", label: "Staging", icon: IconFlask },
  { value: "debug", label: "Debug", icon: IconBug },
  { value: "desktop", label: "Desktop", icon: IconDeviceDesktop },
  { value: "laptop", label: "Laptop", icon: IconDeviceLaptop },
  { value: "home", label: "Home", icon: IconHome },
  { value: "office", label: "Office", icon: IconBuilding },
  { value: "star", label: "Favorite", icon: IconStar },
];

export const HOST_COLORS: Choice[] = [
  { value: "red", label: "Red" },
  { value: "orange", label: "Orange" },
  { value: "yellow", label: "Yellow" },
  { value: "green", label: "Green" },
  { value: "teal", label: "Teal" },
  { value: "blue", label: "Blue" },
  { value: "purple", label: "Purple" },
  { value: "pink", label: "Pink" },
];

const logoOf = (icon: string | null) => HOST_LOGOS.find(({ value }) => value === icon);

export const hostIcon = (name: string | null): IconType =>
  (HOST_ICONS.find(({ value }) => value === name) ?? logoOf(name))?.icon ?? IconServer2;

/** A theme color, or nothing for names this version does not know. */
export const colorValue = (name: string | null | undefined): string | undefined =>
  HOST_COLORS.some(({ value }) => value === name) ? `var(--host-${name})` : undefined;

/** The chosen color; without one a logo uses the color of its brand. */
export const hostColor = ({ icon, color }: Pick<HostDraft, "icon" | "color">): string | undefined =>
  colorValue(color) ?? colorValue(logoOf(icon)?.color);
