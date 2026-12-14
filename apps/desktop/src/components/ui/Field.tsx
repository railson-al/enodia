import type { TablerIcon } from "@tabler/icons-react";
import { RadioGroup } from "radix-ui";
import { useId, type ComponentProps, type ReactNode } from "react";
import { cn } from "./cn";
import { Select, type Option } from "./Select";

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
  options: Option[];
  placeholder?: string;
  /** Buttons that belong to the choice, such as adding a new one. */
  actions?: ReactNode;
  className?: string;
}

export function SelectField({ label, hint, value, onChange, options, placeholder, actions, className }: SelectProps) {
  const id = useId();
  return (
    <Shell id={id} label={label} hint={hint} className={className}>
      <div className="flex items-center gap-1">
        <Select
          id={id}
          value={value}
          onChange={onChange}
          options={options}
          placeholder={placeholder}
          aria-describedby={hint ? `${id}-hint` : undefined}
        />
        {actions}
      </div>
    </Shell>
  );
}

interface SegmentedProps<T extends string> {
  label: string;
  value: T;
  onChange: (value: T) => void;
  options: { value: T; label: string; icon: TablerIcon }[];
}

/** Two or three choices that decide what the rest of the form asks. */
export function SegmentedField<T extends string>({ label, value, onChange, options }: SegmentedProps<T>) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1">
      <span id={id} className="text-label text-muted">
        {label}
      </span>
      <RadioGroup.Root
        aria-labelledby={id}
        value={value}
        onValueChange={(next) => onChange(next as T)}
        className="flex h-8 rounded-control border border-control bg-bg p-0.5"
      >
        {options.map(({ value: option, label: text, icon: Icon }) => (
          <RadioGroup.Item
            key={option}
            value={option}
            className="flex min-w-0 flex-1 items-center justify-center gap-1.5 rounded-[3px] text-body text-muted transition-colors duration-100 hover:text-text data-[state=checked]:bg-selected data-[state=checked]:font-medium data-[state=checked]:text-text"
          >
            <Icon size={14} className="shrink-0" aria-hidden />
            <span className="truncate">{text}</span>
          </RadioGroup.Item>
        ))}
      </RadioGroup.Root>
    </div>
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
