import type { ReactNode } from "react";

export function SidebarHeader({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <header className="flex h-8 shrink-0 items-center justify-between border-b border-line pr-1 pl-3">
      <h2 className="text-meta font-medium tracking-wide text-subtle uppercase">{title}</h2>
      <div className="flex">{children}</div>
    </header>
  );
}

export function SearchInput({ label, value, onChange }: { label: string; value: string; onChange: (value: string) => void }) {
  return (
    <div className="p-2">
      <input
        type="search"
        aria-label={label}
        placeholder={label}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className="h-7 w-full rounded-control border border-control bg-bg px-2 text-body placeholder:text-subtle"
      />
    </div>
  );
}
