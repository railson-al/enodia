import { IconCheck, IconChevronDown } from "@tabler/icons-react";
import { Popover, RadioGroup } from "radix-ui";
import { createElement, useId, useState, type ReactNode } from "react";
import { cn } from "@/components/ui/cn";
import { MENU_CONTENT } from "@/components/ui/menuStyles";
import { Dialog, FormBody } from "@/components/ui/Dialog";
import { useAction } from "@/components/ui/useAction";
import { ipc } from "@/services/ipc";
import type { Host, HostDraft } from "@/types";
import { DEFAULT_ICON, HOST_COLORS, HOST_ICONS, colorValue, hostColor, hostIcon } from "./hostIcons";
import { HOST_LOGOS } from "./logos";

type Appearance = Pick<HostDraft, "icon" | "color">;

/** The name next to it says which host it is, so this stays decorative. */
export function HostIcon({ host, large, className }: { host: Appearance; large?: boolean; className?: string }) {
  const color = hostColor(host);
  return (
    <span
      style={color ? { color, backgroundColor: `color-mix(in srgb, ${color} 18%, transparent)` } : undefined}
      className={cn("flex shrink-0 items-center justify-center rounded-control text-subtle", large ? "size-8" : "size-5", className)}
    >
      {createElement(hostIcon(host.icon), { size: large ? 18 : 14, "aria-hidden": true })}
    </span>
  );
}

export function AppearancePicker({ value, onChange }: { value: Appearance; onChange: (value: Appearance) => void }) {
  const color = hostColor(value);
  const selected = hostIcon(value.icon) === hostIcon(null) ? DEFAULT_ICON : (value.icon ?? DEFAULT_ICON);
  const pick = (icon: string) => onChange({ icon: icon === DEFAULT_ICON ? null : icon, color: value.color });
  return (
    <div className="flex flex-col gap-3">
      {[
        { label: "Icon", choices: HOST_ICONS },
        { label: "Logo", choices: HOST_LOGOS },
      ].map(({ label: group, choices }) => (
        <Choices key={group} label={group} value={selected} onChange={pick}>
          {choices.map(({ value: name, label, icon: Icon }) => (
            <RadioGroup.Item
              key={name}
              value={name}
              aria-label={label}
              title={label}
              className="flex size-8 items-center justify-center rounded-control text-muted hover:bg-raised hover:text-text data-[state=checked]:bg-selected data-[state=checked]:text-text data-[state=checked]:shadow-[inset_0_0_0_1px_var(--accent)]"
            >
              <Icon size={16} style={{ color: selected === name ? color : undefined }} aria-hidden />
            </RadioGroup.Item>
          ))}
        </Choices>
      ))}
      <Choices label="Color" value={colorValue(value.color) ? (value.color ?? "") : ""} onChange={(next) => onChange({ icon: value.icon, color: next || null })}>
        {[{ value: "", label: "Default color" }, ...HOST_COLORS].map(({ value: name, label }) => (
          <RadioGroup.Item
            key={name}
            value={name}
            aria-label={label}
            title={label}
            className="flex size-8 items-center justify-center rounded-control hover:bg-raised"
          >
            <span
              style={{ backgroundColor: colorValue(name) }}
              className={cn("flex size-5 items-center justify-center rounded-full text-bg", !name && "border border-control text-text")}
            >
              <RadioGroup.Indicator>
                <IconCheck size={12} stroke={3} aria-hidden />
              </RadioGroup.Indicator>
            </span>
          </RadioGroup.Item>
        ))}
      </Choices>
    </div>
  );
}

interface ChoicesProps {
  label: string;
  value: string;
  onChange: (value: string) => void;
  children: ReactNode;
}

function Choices({ label, value, onChange, children }: ChoicesProps) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1">
      <span id={id} className="text-label text-muted">
        {label}
      </span>
      <RadioGroup.Root aria-labelledby={id} value={value} onValueChange={onChange} className="flex flex-wrap gap-1">
        {children}
      </RadioGroup.Root>
    </div>
  );
}

/** The same choices inside a form, saved with the rest of it. */
export function AppearanceButton({ value, onChange }: { value: Appearance; onChange: (value: Appearance) => void }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-label text-muted">Icon</span>
      <Popover.Root>
        <Popover.Trigger
          aria-label="Icon and color"
          className="flex h-8 items-center justify-center gap-1 rounded-control border border-control bg-raised px-1.5 transition-colors duration-100 hover:bg-selected data-[state=open]:bg-selected"
        >
          <HostIcon host={value} />
          <IconChevronDown size={12} className="text-muted" aria-hidden />
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content align="start" sideOffset={4} aria-label="Icon and color" className={cn(MENU_CONTENT, "max-h-(--radix-popover-content-available-height) w-78 overflow-y-auto p-3")}>
            <AppearancePicker value={value} onChange={onChange} />
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    </div>
  );
}

export function AppearanceDialog({ host, onClose }: { host: Host; onClose: () => void }) {
  const [value, setValue] = useState<Appearance>({ icon: host.icon, color: host.color });
  const { pending, error, run } = useAction();
  const save = () => run(() => ipc.hosts.save({ ...host, ...value })).then((ok) => ok && onClose());
  return (
    <Dialog title={`Icon for ${host.name}`} onClose={onClose} className="w-[min(464px,calc(100vw-32px))]">
      <FormBody submit="Save" pending={pending} error={error?.message} onSubmit={save} onCancel={onClose}>
        <div className="flex items-center gap-3 rounded-control border border-line bg-bg px-3 py-2">
          <HostIcon host={value} large />
          <div className="min-w-0">
            <p className="truncate text-field">{host.name}</p>
            <p className="truncate text-meta text-subtle">{host.username}@{host.address}</p>
          </div>
        </div>
        <AppearancePicker value={value} onChange={setValue} />
      </FormBody>
    </Dialog>
  );
}
