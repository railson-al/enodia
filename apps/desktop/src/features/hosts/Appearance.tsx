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
      className={cn("flex shrink-0 items-center justify-center rounded-md text-muted", large ? "size-8" : "size-5", className)}
    >
      {createElement(hostIcon(host.icon), { size: large ? 18 : 14, "aria-hidden": true })}
    </span>
  );
}

/** Only for hosts with a chosen icon or color; the others need no reminder. */
export function CustomIcon({ host }: { host: Appearance }) {
  return host.icon || host.color ? <HostIcon host={host} /> : null;
}

export function AppearancePicker({ value, onChange }: { value: Appearance; onChange: (value: Appearance) => void }) {
  const color = hostColor(value);
  const selected = hostIcon(value.icon) === hostIcon(null) ? DEFAULT_ICON : (value.icon ?? DEFAULT_ICON);
  const pick = (icon: string) => onChange({ icon: icon === DEFAULT_ICON ? null : icon, color: value.color });
  return (
    <div className="flex flex-col gap-4">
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
              className="flex size-8 items-center justify-center rounded-control text-muted hover:bg-hover hover:text-text data-[state=checked]:bg-selected data-[state=checked]:text-text data-[state=checked]:shadow-[inset_0_0_0_1px_var(--accent)]"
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
            className="flex size-8 items-center justify-center rounded-control hover:bg-hover"
          >
            <span
              style={{ backgroundColor: colorValue(name) }}
              className={cn("flex size-5 items-center justify-center rounded-full text-pane", !name && "border border-control text-text")}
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
    <div className="flex flex-col gap-1.5">
      <span id={id} className="text-label font-medium">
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
    <div className="flex flex-col gap-1.5">
      <span className="text-label font-medium">Icon</span>
      <Popover.Root>
        <Popover.Trigger
          aria-label="Icon and color"
          className="flex h-10 items-center gap-2 self-start rounded-control border border-line px-3 transition-colors duration-150 hover:bg-hover data-[state=open]:bg-hover"
        >
          <HostIcon host={value} />
          <IconChevronDown size={16} className="text-muted" aria-hidden />
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content align="start" sideOffset={4} aria-label="Icon and color" className={cn(MENU_CONTENT, "max-h-(--radix-popover-content-available-height) w-84 overflow-y-auto p-4")}>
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
    <Dialog title={`Icon for ${host.name}`} onClose={onClose} width={464}>
      <FormBody submit="Save" pending={pending} error={error?.message} onSubmit={save} onCancel={onClose}>
        <div className="flex items-center gap-3 rounded-control border border-line px-3 py-2.5">
          <HostIcon host={value} large />
          <div className="min-w-0">
            <p className="truncate font-medium">{host.name}</p>
            <p className="truncate font-mono text-meta text-muted">{host.username}@{host.address}</p>
          </div>
        </div>
        <AppearancePicker value={value} onChange={setValue} />
      </FormBody>
    </Dialog>
  );
}
