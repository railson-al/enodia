import type { ReactNode } from "react";
import { Button } from "@/components/ui/Button";

export function Section({ title, onReset, children }: { title: string; onReset?: () => void; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <header className="flex items-center justify-between border-b border-line pb-1">
        <h2 className="text-panel font-medium">{title}</h2>
        {onReset && (
          <Button variant="ghost" onClick={onReset} aria-label={`Reset ${title}`}>
            Reset
          </Button>
        )}
      </header>
      {children}
    </section>
  );
}
