import { Server, SquareTerminal } from "lucide-react";
import { Tooltip } from "radix-ui";
import { useEffect } from "react";
import { EmptyState } from "@/components/shared/EmptyState";
import { AppShell } from "@/layouts/AppShell";
import { useUi } from "@/stores/ui";
import { applyTheme } from "./theme";

export function App() {
  const view = useUi((s) => s.view);
  useEffect(() => applyTheme("system"), []);
  return (
    <Tooltip.Provider delayDuration={400}>
      <AppShell
        sidebar={<EmptyState icon={Server} title={view} description="Arrives in the next phase." />}
        status={<span>Local mode</span>}
      >
        <div role="tablist" aria-label="Sessions" className="h-8 shrink-0 border-b border-line bg-surface" />
        <div className="min-h-0 flex-1">
          <EmptyState icon={SquareTerminal} title="No open sessions" />
        </div>
      </AppShell>
    </Tooltip.Provider>
  );
}
