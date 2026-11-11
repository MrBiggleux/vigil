// The memory optimizer (src-tauri/src/optimizer.rs → vigil-core/src/optimizer.rs).
// In the browser preview, a simulated optimizer stands in so the card can be designed.
//
// React tip: the state lives in a small external store read with
// useSyncExternalStore, so the Memory card and the Settings dialog show the
// same Live settings without passing props around.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { getT } from "../i18n";
import { isDesktop } from "./backend";

export interface LiveSettings {
  enabled: boolean;
  /** RAM used, %, that starts an automatic run (70–95). */
  threshold: number;
}

export interface MemPoint {
  used: number;
  available: number;
  total: number;
}

export type Trigger = "manual" | "live" | "own";

export interface Run {
  atMs: number;
  trigger: Trigger;
  before: MemPoint;
  after: MemPoint | null;
  later: MemPoint | null;
  apps: number;
  names: string[];
  trimmed: number;
  refused: number;
  /** null: not asked; true: purged; false: needs admin or failed. */
  standby: boolean | null;
  commitPct: number | null;
}

export type LeverKind = "leak" | "virtualMachine" | "idleApp";

export interface Lever {
  kind: LeverKind;
  key: string;
  name: string;
  memory: number;
  pids: number[];
  idleMs: number;
}

export interface OptimizerView {
  settings: LiveSettings;
  elevated: boolean;
  running: boolean;
  runs: Run[];
  levers: Lever[];
  commitPct: number | null;
}

export const THRESHOLDS = [70, 75, 80, 85, 90, 95];

/** Physical memory freed by a run (≥ 0). */
export const freed = (r: Run) => (r.after ? Math.max(0, r.after.available - r.before.available) : 0);
/** Of what was freed, how much the apps took back since (once measured). */
export const cameBack = (r: Run) =>
  r.after && r.later ? Math.min(freed(r), Math.max(0, r.after.available - r.later.available)) : null;
export const usedPct = (p: MemPoint) => (p.total ? (p.used / p.total) * 100 : 0);

// ---------- preview ----------

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const point = (usedGb: number): MemPoint => ({ used: usedGb * GB, available: (16 - usedGb) * GB, total: 16 * GB });

const mock: OptimizerView = {
  settings: { enabled: false, threshold: 85 },
  elevated: false,
  running: false,
  runs: [
    { atMs: Date.now() - 52 * 60_000, trigger: "live", before: point(14.1), after: point(12.9), later: point(13.2), apps: 6, names: ["Microsoft Teams", "Microsoft Outlook (classic)", "Spotify"], trimmed: 1.3 * GB, refused: 2, standby: null, commitPct: 74 },
    { atMs: Date.now() - 4 * 3600_000, trigger: "manual", before: point(13.4), after: point(13.32), later: point(13.4), apps: 1, names: ["Spotify"], trimmed: 90 * MB, refused: 0, standby: false, commitPct: 88 },
  ],
  levers: [
    { kind: "virtualMachine", key: "vmmem", name: "Virtual machines (WSL / Docker)", memory: 3.1 * GB, pids: [1000], idleMs: 0 },
    { kind: "leak", key: "ms-teams", name: "Microsoft Teams", memory: 1.7 * GB, pids: [1400], idleMs: 0 },
    { kind: "idleApp", key: "devenv", name: "Visual Studio", memory: 1.4 * GB, pids: [2200], idleMs: 48 * 60_000 },
  ],
  commitPct: 78,
};

// ---------- store ----------

let view: OptimizerView | null = null;
const listeners = new Set<() => void>();
const publish = (v: OptimizerView) => {
  view = v;
  listeners.forEach((l) => l());
};

/** The optimizer's state from the native app (assistant window), for the AI context. */
export const primeOptimizer = (v: OptimizerView) => publish(v);

export const optimizerApi = {
  async refresh(): Promise<OptimizerView> {
    // Preview: app names follow the language, like the simulated report's.
    const names: Record<string, string> = { vmmem: getT().overview.mock.apps.vmmem.name };
    const v = isDesktop
      ? await invoke<OptimizerView>("optimizer_state")
      : { ...mock, runs: [...mock.runs], levers: mock.levers.map((l) => ({ ...l, name: names[l.key] ?? l.name })) };
    publish(v);
    return v;
  },

  async run(purge: boolean): Promise<Run> {
    if (view) publish({ ...view, running: true });
    try {
      if (isDesktop) return await invoke<Run>("optimizer_run", { purge });
      await new Promise((r) => setTimeout(r, 2000));
      const run: Run = {
        atMs: Date.now(), trigger: "manual", before: point(13.6), after: point(12.7), later: null, apps: 5,
        names: ["Microsoft Teams", "Microsoft Outlook (classic)", "Spotify", "Microsoft OneDrive"], trimmed: 1.1 * GB,
        refused: 1, standby: purge ? mock.elevated : null, commitPct: 78,
      };
      mock.runs = [run, ...mock.runs].slice(0, 20);
      // The follow-up comes a few minutes later in the app; sooner here.
      setTimeout(() => {
        run.later = point(12.95);
        optimizerApi.refresh();
      }, 6000);
      return run;
    } finally {
      await optimizerApi.refresh();
    }
  },

  async setSettings(s: LiveSettings): Promise<LiveSettings> {
    const saved = isDesktop ? await invoke<LiveSettings>("optimizer_set_settings", { settings: s }) : (mock.settings = s);
    if (view) publish({ ...view, settings: saved });
    return saved;
  },

  async wslShutdown(): Promise<void> {
    if (isDesktop) await invoke("optimizer_wsl_shutdown");
    else {
      await new Promise((r) => setTimeout(r, 800));
      mock.levers = mock.levers.filter((l) => l.kind !== "virtualMachine");
    }
    await optimizerApi.refresh();
  },

  /** In the preview, a closed app leaves the list. */
  forgetLever(key: string) {
    if (!isDesktop) mock.levers = mock.levers.filter((l) => l.key !== key);
  },
};

let listening = false;
function subscribe(l: () => void) {
  listeners.add(l);
  if (!listening) {
    listening = true;
    if (isDesktop) listen("optimizer", () => optimizerApi.refresh());
    optimizerApi.refresh();
  }
  return () => listeners.delete(l);
}

/** The last known state, for code outside React (AI context). */
export const optimizerSnapshot = () => view;

/** The optimizer's state (null until loaded); re-renders when it changes. */
export function useOptimizer(): OptimizerView | null {
  return useSyncExternalStore(subscribe, () => view);
}

/** Lines for the AI context (memory view): what the optimizer did. */
export function optimizerLines(v: OptimizerView | null): string[] {
  if (!v) return [];
  const gb = (b: number) => `${(b / GB).toFixed(2)} GB`;
  const lines = [
    `Vigil's memory optimizer (lightens idle apps' working sets; doesn't lower commit): Live mode ${v.settings.enabled ? `on at ${v.settings.threshold} % RAM` : "off"}, ${v.elevated ? "running as administrator" : "not administrator (standby purge unavailable)"}.`,
  ];
  for (const r of v.runs.slice(0, 3)) {
    const back = cameBack(r);
    lines.push(
      `- ${new Date(r.atMs).toISOString()} ${r.trigger}: ${r.apps} apps lightened, ${gb(freed(r))} freed${back !== null ? `, ${gb(back)} taken back since` : ""}${r.refused ? `, ${r.refused} processes refused` : ""}`,
    );
  }
  if (v.levers.length) lines.push(`Real levers Vigil suggests: ${v.levers.map((l) => `${l.name} (${l.kind}, ${gb(l.memory)})`).join("; ")}`);
  return lines;
}

/** "il y a 52 min" / "il y a 4 h" for the history. */
export function runWhen(ms: number): string {
  const t = getT().optimizer.history;
  const m = Math.max(0, Math.round((Date.now() - ms) / 60_000));
  if (m < 1) return t.justNow;
  if (m < 60) return t.minutesAgo(m);
  const h = Math.round(m / 60);
  return h < 48 ? t.hoursAgo(h) : t.daysAgo(Math.round(h / 24));
}
