const UNITS = ["B", "KiB", "MiB", "GiB", "TiB"];

export function formatSize(bytes: number | null): string {
  if (bytes === null) return "—";
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${unit === 0 ? value : value.toFixed(1)} ${UNITS[unit] ?? ""}`;
}

/** `0o750` as `rwxr-x---`. */
export function formatMode(mode: number | null): string {
  if (mode === null) return "—";
  return [6, 3, 0]
    .flatMap((shift) => ["r", "w", "x"].map((letter, bit) => ((mode >> shift) & (4 >> bit) ? letter : "-")))
    .join("");
}

export function formatDate(seconds: number | null): string {
  if (seconds === null) return "—";
  return new Date(seconds * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

/** Breadcrumb steps of an absolute POSIX path, root first. */
export function breadcrumbs(path: string): { label: string; path: string }[] {
  const parts = path.split("/").filter(Boolean);
  return [
    { label: "/", path: "/" },
    ...parts.map((label, index) => ({ label, path: `/${parts.slice(0, index + 1).join("/")}` })),
  ];
}

export const joinPath = (directory: string, name: string) => `${directory.replace(/\/+$/, "")}/${name}`;
