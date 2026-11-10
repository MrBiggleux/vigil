import { useSyncExternalStore } from "react";
import { source } from "../lib/backend";
import type { AppGroup, Report } from "../lib/types";

/** About 10 minutes at the default 1.5 s refresh. */
export const HISTORY_LENGTH = 400;

/** Whole-PC figures at one moment. Per-app figures live in `appHistory`. */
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
  /** Sum of the apps' virtual memory (there is no PC-wide figure in bytes). */
  virtualAll: number;
  /** Sum of the apps' open connections. */
  connections: number;
}

/** Measures kept per app, in this order (see `AppHistory.values`). */
export const APP_FIELDS = ["cpu", "memory", "virtual", "disk", "net", "connections"] as const;
export type AppField = (typeof APP_FIELDS)[number];
const FIELDS = APP_FIELDS.length;

/**
 * Per-app history in one fixed-size typed array per app (a ring buffer): no
 * allocation per report, and about 10 KB per app for 400 points. The previous
 * shape (an object of small arrays at each point) created ~120 arrays per tick
 * on a busy PC and kept ~5 MB of tiny objects alive.
 */
export class AppHistory {
  private series = new Map<string, { buf: Float32Array; last: number }>();
  /** Points pushed so far. */
  private n = 0;

  constructor(private readonly len: number) {}

  push(apps: AppGroup[]) {
    const slot = (this.n % this.len) * FIELDS;
    for (const a of apps) {
      let s = this.series.get(a.key);
      if (!s) {
        s = { buf: new Float32Array(this.len * FIELDS).fill(NaN), last: 0 };
        this.series.set(a.key, s);
      }
      const b = s.buf;
      b[slot] = a.cpu;
      b[slot + 1] = a.memory;
      b[slot + 2] = a.virtualMemory;
      b[slot + 3] = a.diskRead + a.diskWrite;
      b[slot + 4] = a.net.received + a.net.sent;
      b[slot + 5] = a.net.connections;
      s.last = this.n;
    }
    // Apps that are gone: a gap in their line, then forgotten once out of the window.
    for (const [key, s] of this.series) {
      if (s.last === this.n) continue;
      if (this.n - s.last >= this.len) this.series.delete(key);
      else s.buf.fill(NaN, slot, slot + FIELDS);
    }
    this.n++;
  }

  /** The last `count` values of one measure, oldest first; null where the app wasn't running. */
  values(key: string, field: number, count: number): (number | null)[] {
    const s = this.series.get(key);
    const out: (number | null)[] = new Array(count).fill(null);
    if (!s) return out;
    for (let i = 0; i < count; i++) {
      const tick = this.n - count + i;
      if (tick < 0 || this.n - tick > this.len) continue;
      const v = s.buf[(tick % this.len) * FIELDS + field];
      if (!Number.isNaN(v)) out[i] = v;
    }
    return out;
  }
}

export interface LiveState {
  report: Report | null;
  history: HistoryPoint[];
  apps: AppHistory;
}

/**
 * The live report, outside React. Components subscribe to what they show:
 * the views with live figures re-render at each report, while the sidebar,
 * dialogs and static views (Storage, Updates, Timeline…) don't.
 *
 * React tip: lifting state "up" into the root component is the usual advice,
 * but for data that changes every second it makes the whole tree re-render.
 * An external store + useSyncExternalStore lets each component pick its slice.
 */
class LiveStore {
  private state: LiveState = { report: null, history: [], apps: new AppHistory(HISTORY_LENGTH) };
  private listeners = new Set<() => void>();
  private started = false;
  /** Reports arrived while the window was hidden: render once when it's back. */
  private stale = false;

  get current(): LiveState {
    return this.state;
  }

  private start() {
    if (this.started) return;
    this.started = true;
    source.latest().then((r) => r && !this.state.report && this.push(r));
    source.subscribe((r) => this.push(r));
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && this.stale) {
        this.stale = false;
        this.emit();
      }
    });
  }

  private push(report: Report) {
    this.state.apps.push(report.apps);
    const history = this.state.history.length >= HISTORY_LENGTH ? this.state.history.slice(1 - HISTORY_LENGTH) : this.state.history.slice();
    history.push(toPoint(report));
    this.state = { report, history, apps: this.state.apps };
    // Hidden or minimised: keep the history complete, but don't render for nobody.
    if (document.hidden) this.stale = true;
    else this.emit();
  }

  private emit() {
    this.listeners.forEach((l) => l());
  }

  subscribe = (listener: () => void) => {
    this.start();
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
}

export const live = new LiveStore();

/** The live report and history; re-renders at every report. */
export function useLive(): LiveState {
  return useSyncExternalStore(live.subscribe, () => live.current);
}

/**
 * One value derived from the live report; re-renders only when it changes.
 * Return a primitive (number, string, boolean): objects would be new each time.
 */
export function useLiveValue<T extends string | number | boolean | null | undefined>(pick: (r: Report | null) => T): T {
  return useSyncExternalStore(live.subscribe, () => pick(live.current.report));
}

function toPoint(r: Report): HistoryPoint {
  const { memory } = r;
  let disk = 0;
  let virtualAll = 0;
  let connections = 0;
  for (const a of r.apps) {
    disk += a.diskRead + a.diskWrite;
    virtualAll += a.virtualMemory;
    connections += a.net.connections;
  }
  return {
    t: r.timestampMs,
    cpu: r.cpu.usage,
    memory: memory.total ? (memory.used / memory.total) * 100 : 0,
    commit: memory.commit ? (memory.commit.total / memory.commit.limit) * 100 : null,
    memoryUsed: memory.used,
    disk,
    net: r.network.received + r.network.sent,
    netPerApp: r.network.perApp,
    virtualAll,
    connections,
  };
}
