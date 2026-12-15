import {
  siAlpinelinux, siArchlinux, siCloudflare, siDebian, siDigitalocean, siDocker, siFreebsd, siGitlab, siGooglecloud,
  siGrafana, siHetzner, siKubernetes, siLinux, siMariadb, siMongodb, siMysql, siNginx, siPostgresql, siProxmox,
  siRaspberrypi, siRedhat, siRedis, siUbuntu, siWordpress, type SimpleIcon,
} from "simple-icons";
import type { IconType } from "@/components/ui/icon";

function logo({ path }: SimpleIcon): IconType {
  return function Logo({ size = 24, ...props }) {
    return (
      <svg {...props} width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
        <path d={path} />
      </svg>
    );
  };
}

// The theme color closest to each brand, since many brand colors are unreadable on one of the themes.
const LOGOS: [SimpleIcon, string][] = [
  [siUbuntu, "orange"], [siDebian, "pink"], [siAlpinelinux, "blue"], [siRedhat, "red"], [siArchlinux, "teal"],
  [siLinux, "yellow"], [siFreebsd, "red"], [siRaspberrypi, "pink"], [siDocker, "blue"], [siKubernetes, "blue"],
  [siProxmox, "orange"], [siNginx, "green"], [siPostgresql, "blue"], [siMysql, "teal"], [siMariadb, "teal"],
  [siRedis, "red"], [siMongodb, "green"], [siGrafana, "orange"], [siGitlab, "orange"], [siWordpress, "blue"],
  [siDigitalocean, "blue"], [siCloudflare, "orange"], [siGooglecloud, "blue"], [siHetzner, "red"],
];

/** The prefix keeps saved names apart from the interface icons. */
export const HOST_LOGOS = LOGOS.map(([source, color]) => ({
  value: `logo-${source.slug}`,
  label: source.title,
  icon: logo(source),
  color,
}));
