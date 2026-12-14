import { ChevronDown } from "lucide-react";
import { useId, type ComponentProps, type ReactNode } from "react";
import { cn } from "./cn";

const CONTROL =
  "w-full rounded-control border border-control bg-bg px-2 text-field text-text placeholder:text-subtle disabled:opacity-50";

interface Common {
  label: string;
  hint?: string;
}

function Shell({ id, label, hint, children, className }: Common & { id: string; children: ReactNode; className?: string }) {
  return (
    <div className={cn("flex min-w-0 flex-col gap-1", className)}>
      <label htmlFor={id} className="text-label text-muted">
        {label}
      </label>
      {children}
      {hint && (
        <p id={`${id}-hint`} className="text-meta text-subtle">
          {hint}
        </p>
      )}
    </div>
  );
}

type TextProps = Common & Omit<ComponentProps<"input">, "onChange"> & { onChange: (value: string) => void };

export function TextField({ label, hint, className, onChange, ...props }: TextProps) {
  const id = useId();
  return (
    <Shell id={id} label={label} hint={hint} className={className}>
      <input
        id={id}
        autoComplete="off"
        autoCapitalize="off"
        autoCorrect="off"
        spellCheck={false}
        aria-describedby={hint ? `${id}-hint` : undefined}
        {...props}
        onChange={(event) => onChange(event.target.value)}
        className={cn(CONTROL, "h-8")}
      />
    </Shell>
  );
}

export function SecretField(props: Omit<TextProps, "type">) {
  return <TextField {...props} type="password" autoComplete="new-password" />;
}

type AreaProps = Common & Omit<ComponentProps<"textarea">, "onChange"> & { onChange: (value: string) => void; mono?: boolean };

export function TextArea({ label, hint, onChange, mono, className, ...props }: AreaProps) {
  const id = useId();
  return (
    <Shell id={id} label={label} hint={hint} className={className}>
      <textarea
        id={id}
        rows={3}
        spellCheck={false}
        {...props}
        onChange={(event) => onChange(event.target.value)}
        className={cn(CONTROL, "resize-y py-1.5", mono && "font-mono text-body")}
      />
    </Shell>
  );
}

interface SelectProps extends Common {
  value: string;
  onChange: (value: string) => void;
  options: { value: string; label: string }[];
  className?: string;
}

export function SelectField({ label, hint, value, onChange, options, className }: SelectProps) {
  const id = useId();
  return (
    <Shell id={id} label={label} hint={hint} className={className}>
      <div className="relative">
      <select
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className={cn(CONTROL, "h-8 appearance-none pr-8")}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      <ChevronDown size={14} className="pointer-events-none absolute top-2 right-2 text-muted" aria-hidden />
      </div>
    </Shell>
  );
}

interface CheckboxProps extends Common {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}

export function Checkbox({ label, hint, checked, onChange, disabled }: CheckboxProps) {
  const id = useId();
  return (
    <div className="flex items-start gap-2">
      <input
        id={id}
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 size-4 accent-(--accent-solid)"
      />
      <div className="min-w-0">
        <label htmlFor={id} className={cn("text-body", disabled && "text-subtle")}>
          {label}
        </label>
        {hint && <p className="text-meta text-subtle">{hint}</p>}
      </div>
    </div>
  );
}
