import { useEffect, useState } from "react";
import { source } from "../lib/backend";
import type { Report } from "../lib/types";

/** About 10 minutes at the default 1.5 s refresh. */
export const HISTORY_LENGTH = 400;

export interface HistoryPoint {
  t: number;
  cpu: number;
  memory: number; // % of RAM used
  memoryUsed: number; // bytes of RAM used, whole PC
  commit: number | null; // % of commit limit
  disk: number; // bytes/s read + written, all apps
  net: number; // bytes/s received + sent, whole PC (network adapters)
  /** False when per-app network bytes aren't measured (connections only). */
  netPerApp: boolean;
  /** Per app (by key): [cpu %, memory bytes, virtual bytes, disk bytes/s, network bytes/s, connections]. */
  apps: Record<string, AppSample>;
}

export type AppSample = [cpu: number, memory: number, virtual: number, disk: number, net: number, connections: number];

export interface ReportState {
  report: Report | null;
  history: HistoryPoint[];
}

/**
 * Subscribes to live reports and keeps a short history for the charts.
 *
 * React tip (coming from Angular): a custom hook is the closest thing to an
 * injectable service + `ngOnInit`/`ngOnDestroy`. The function returned by
 * `useEffect` is the cleanup — React calls it when the component unmounts.
 */
export function useReport(): ReportState {
  const [state, setState] = useState<ReportState>({ report: null, history: [] });

  useEffect(() => {
    const push = (report: Report) =>
      // Functional update: always based on the latest state, never a stale copy.
      setState((prev) => ({
        report,
        history: [...prev.history, toPoint(report)].slice(-HISTORY_LENGTH),
      }));

    let active = true;
    source.latest().then((r) => active && r && push(r));
    const unsubscribe = source.subscribe(push);
    return () => {
      active = false;
      unsubscribe();
    };
  }, []); // empty deps = run once on mount, like ngOnInit

  return state;
}

function toPoint(r: Report): HistoryPoint {
  const { memory } = r;
  return {
    t: r.timestampMs,
    cpu: r.cpu.usage,
    memory: memory.total ? (memory.used / memory.total) * 100 : 0,
    commit: memory.commit ? (memory.commit.total / memory.commit.limit) * 100 : null,
    memoryUsed: memory.used,
    disk: r.apps.reduce((sum, a) => sum + a.diskRead + a.diskWrite, 0),
    net: r.network.received + r.network.sent,
    netPerApp: r.network.perApp,
    apps: Object.fromEntries(
      r.apps.map((a) => [a.key, [a.cpu, a.memory, a.virtualMemory, a.diskRead + a.diskWrite, a.net.received + a.net.sent, a.net.connections]]),
    ),
  };
}
