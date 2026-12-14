import {
  Box, Building2, Bug, ChartNoAxesColumn, Cloud, Container, Cpu, Database, FlaskConical, Globe, HardDrive, House,
  Laptop, Lock, Mail, Monitor, Network, Rocket, Router, Server, Shield, Star, Terminal, Zap, type LucideIcon,
} from "lucide-react";

export interface Choice {
  /** Saved with the host, so a name never changes meaning. */
  value: string;
  label: string;
}

export const DEFAULT_ICON = "server";

export const HOST_ICONS: (Choice & { icon: LucideIcon })[] = [
  { value: DEFAULT_ICON, label: "Server", icon: Server },
  { value: "database", label: "Database", icon: Database },
  { value: "storage", label: "Storage", icon: HardDrive },
  { value: "container", label: "Container", icon: Container },
  { value: "box", label: "Box", icon: Box },
  { value: "cloud", label: "Cloud", icon: Cloud },
  { value: "web", label: "Web", icon: Globe },
  { value: "network", label: "Network", icon: Network },
  { value: "router", label: "Router", icon: Router },
  { value: "shield", label: "Firewall", icon: Shield },
  { value: "lock", label: "Bastion", icon: Lock },
  { value: "mail", label: "Mail", icon: Mail },
  { value: "metrics", label: "Metrics", icon: ChartNoAxesColumn },
  { value: "worker", label: "Worker", icon: Zap },
  { value: "compute", label: "Compute", icon: Cpu },
  { value: "terminal", label: "Terminal", icon: Terminal },
  { value: "production", label: "Production", icon: Rocket },
  { value: "staging", label: "Staging", icon: FlaskConical },
  { value: "debug", label: "Debug", icon: Bug },
  { value: "desktop", label: "Desktop", icon: Monitor },
  { value: "laptop", label: "Laptop", icon: Laptop },
  { value: "home", label: "Home", icon: House },
  { value: "office", label: "Office", icon: Building2 },
  { value: "star", label: "Favorite", icon: Star },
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

export const hostIcon = (name: string | null): LucideIcon =>
  HOST_ICONS.find(({ value }) => value === name)?.icon ?? Server;

/** A theme color, or nothing for the default and for names this version does not know. */
export const hostColor = (name: string | null): string | undefined =>
  HOST_COLORS.some(({ value }) => value === name) ? `var(--host-${name})` : undefined;
