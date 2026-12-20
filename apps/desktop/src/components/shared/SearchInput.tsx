import { IconSearch } from "@tabler/icons-react";

interface Props {
  label: string;
  value: string;
  onChange: (value: string) => void;
}

export function SearchInput({ label, value, onChange }: Props) {
  return (
    <div className="relative">
      <IconSearch size={16} className="pointer-events-none absolute top-2.5 left-3 text-muted" aria-hidden />
      <input
        type="search"
        aria-label={label}
        placeholder={label}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className="h-9 w-full rounded-control border border-line bg-pane pr-3 pl-9 text-body"
      />
    </div>
  );
}
