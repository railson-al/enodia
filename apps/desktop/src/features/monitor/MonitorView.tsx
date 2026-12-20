import type { ReactNode } from "react";
import { cn } from "@/components/ui/cn";
import { formatSize } from "@/features/sftp/format";
import { WINDOW, type Reading } from "@/stores/monitor";

/** Never shows an unknown value as zero. */
export const percentText = (value: number | null | undefined) => (value == null ? "—" : `${Math.round(value)}%`);

export function formatUptime(seconds: number | null): string {
  if (seconds === null) return "—";
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  return days > 0 ? `${days} d ${hours} h` : hours > 0 ? `${hours} h ${minutes} min` : `${minutes} min`;
}

export function MonitorView({ name, reading }: { name: string; reading: Reading | undefined }) {
  const { metrics, error } = reading ?? { metrics: null, error: null };
  if (!metrics) {
    return error ? (
      <p role="alert" className="text-body text-muted">Unavailable. {error.message}</p>
    ) : (
      <p role="status" className="text-body text-muted">Reading {name}…</p>
    );
  }
  const { memory, disks, load } = metrics;
  return (
    <div className="flex flex-col gap-4">
      <p className="flex gap-2 text-label">
        <span className="font-medium">{name}</span>
        <span role="status" className={error ? "text-warning" : "text-muted"}>
          {error ? `Outdated: ${error.message} Last reading` : "Read"} at{" "}
          {new Date(metrics.taken_at * 1000).toLocaleTimeString()}
        </span>
      </p>
      <div className={cn("grid grid-cols-[repeat(auto-fit,minmax(190px,1fr))] gap-3", error && "opacity-60")}>
        <Tile label="CPU" value={percentText(metrics.cpu_percent)} note={metrics.cpu_percent === null ? "Measuring…" : "Since the previous reading"}>
          <Sparkline label="CPU" values={reading?.cpu ?? []} />
        </Tile>
        <Tile label="Memory" value={percentText(memory?.percent)} note={memory ? `${formatSize(memory.used)} of ${formatSize(memory.total)}` : "Unavailable"}>
          <Sparkline label="Memory" values={reading?.memory ?? []} />
        </Tile>
        <div className="min-w-0 rounded-pane border border-line p-4">
          <h3 className="text-label text-muted">Disks</h3>
          {disks.length === 0 ? (
            <p className="text-body">— <span className="text-label text-muted">Unavailable</span></p>
          ) : (
            <ul className="mt-1 flex flex-col gap-1">
              {disks.map((disk) => (
                <li key={disk.mount} className="text-label">
                  <span className="flex gap-2">
                    <span className="min-w-0 flex-1 truncate font-mono" title={disk.mount}>{disk.mount}</span>
                    <span className="tabular-nums">{percentText(disk.percent)}</span>
                  </span>
                  <span className="text-meta text-muted">{formatSize(disk.used)} of {formatSize(disk.total)}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
        <dl className="grid min-w-0 grid-cols-[auto_1fr] content-start gap-x-3 gap-y-1 rounded-pane border border-line p-4 text-label">
          <Fact label="Load" value={load ? load.map((value) => value.toFixed(2)).join("  ") : "—"} />
          <Fact label="Uptime" value={formatUptime(metrics.uptime_seconds)} />
          <Fact label="SSH RTT" value={metrics.ssh_rtt_ms === null ? "—" : `${metrics.ssh_rtt_ms.toFixed(metrics.ssh_rtt_ms < 10 ? 1 : 0)} ms`} />
        </dl>
      </div>
    </div>
  );
}

function Tile({ label, value, note, children }: { label: string; value: string; note: string; children: ReactNode }) {
  return (
    <div className="min-w-0 rounded-pane border border-line p-4">
      <h3 className="text-label text-muted">{label}</h3>
      <p className="text-screen leading-9 font-semibold tracking-tight tabular-nums">{value}</p>
      {children}
      <p className="mt-1 truncate text-meta text-muted">{note}</p>
    </div>
  );
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="text-muted">{label}</dt>
      <dd className="text-right whitespace-pre tabular-nums">{value}</dd>
    </>
  );
}

/** One series on a fixed scale from 0 to 100%. Failed readings are gaps. */
function Sparkline({ label, values }: { label: string; values: (number | null)[] }) {
  const known = values.filter((value) => value !== null);
  const x = (index: number) => ((index + WINDOW - values.length) * 100) / (WINDOW - 1);
  const path = values
    .map((value, index) => {
      if (value === null) return "";
      const start = index === 0 || values[index - 1] === null;
      return `${start ? "M" : "L"}${x(index).toFixed(2)} ${(27 - value * 0.26).toFixed(2)}`;
    })
    .join("");
  const summary =
    known.length < 2
      ? `${label}: not enough readings for a chart`
      : `${label}, last ${known.length} readings: from ${percentText(Math.min(...known))} to ${percentText(Math.max(...known))}`;
  return (
    <svg role="img" aria-label={summary} viewBox="0 0 100 28" preserveAspectRatio="none" className="block h-7 w-full">
      <title>{summary}</title>
      <path d="M0 27.5H100" className="stroke-line" strokeWidth={1} vectorEffect="non-scaling-stroke" />
      <path d={path} fill="none" className="stroke-accent" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
