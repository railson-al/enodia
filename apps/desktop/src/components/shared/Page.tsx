import type { ReactNode } from "react";
import { cn } from "@/components/ui/cn";

interface HeaderProps {
  title: string;
  description?: ReactNode;
  /** Actions at the end of the title. */
  children?: ReactNode;
}

export function PageHeader({ title, description, children }: HeaderProps) {
  return (
    <header className="flex flex-wrap items-end justify-between gap-4">
      <div className="flex min-w-0 flex-col gap-1">
        <h1 className="text-screen leading-tight font-semibold tracking-tight">{title}</h1>
        {description && <p className="text-body text-muted">{description}</p>}
      </div>
      {children && <div className="flex flex-wrap items-center gap-2">{children}</div>}
    </header>
  );
}

/** A screen that scrolls as one column. `narrow` suits forms. */
export function Page({ title, description, actions, narrow, children }: HeaderProps & { narrow?: boolean; actions?: ReactNode }) {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className={cn("mx-auto flex min-h-full w-full flex-col gap-7 px-8 pt-1 pb-10", narrow ? "max-w-190" : "max-w-280")}>
        <PageHeader title={title} description={description}>
          {actions}
        </PageHeader>
        {children}
      </div>
    </div>
  );
}
