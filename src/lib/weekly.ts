// The weekly report (src-tauri/src/weekly.rs → vigil-core/src/weekly.rs).
// In the browser preview, a simulated report stands in so the page can be
// designed: its texts come from the `weekly.mock` catalog.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getT, intlTag, type Messages } from "../i18n";
import { isDesktop } from "./backend";
import { bytes, pct } from "./format";
import type { HealthStatus } from "./health";
import type { Strain } from "./history";
import type { BgActivity } from "./types";

export interface WeekStats {
  measuredMs: number;
  slowdowns: number;
  slowdownMs: number;
  avgCpu: number | null;
  avgMemory: number | null;
  problems: number;
  leaks: number;
  updates: number;
  importantUpdates: number;
  network: number;
  /** Episodes of background work forced on the PC, and their total duration. */
  backgroundEpisodes: number;
  backgroundMs: number;
}

/** One background activity over the week (`BgActivity` key). */
export interface BackgroundWeek {
  activity: string;
  episodes: number;
  ms: number;
  name: string;
}

export interface WeekDay {
  start: number;
  measuredMs: number;
  slowdownMs: number;
  slowdowns: number;
  avgCpu: number | null;
  avgMemory: number | null;
}

export interface AppWeek {
  key: string;
  name: string;
  cpu: number;
  memory: number;
  network: number;
  hours: number;
}

export interface Culprit {
  key: string;
  name: string;
  slowdowns: number;
  slowdownMs: number;
}

export interface Worst {
  from: number;
  to: number;
  strain: Strain;
  peak: number;
  culprits: string[];
}

export interface HealthPoint {
  id: string;
  status: HealthStatus;
  title: string;
  summary: string;
  anticipate: boolean;
}

export interface PendingUpdate {
  name: string;
  from: string | null;
  to: string | null;
  important: boolean;
}

export interface Recommendation {
  title: string;
  detail: string;
  /** A sidebar view id. */
  target: string;
}

export interface WeeklyReport {
  id: string;
  from: number;
  to: number;
  generatedAtMs: number;
  manual: boolean;
  verdict: HealthStatus;
  stats: WeekStats;
  previous: WeekStats | null;
  days: WeekDay[];
  worst: Worst | null;
  culprits: Culprit[];
  topCpu: AppWeek[];
  topMemory: AppWeek[];
  topNetwork: AppWeek[];
  leaks: { key: string; name: string; atMs: number }[];
  background: BackgroundWeek[];
  health: HealthPoint[];
  updates: PendingUpdate[];
  drive: { mount: string; free: number; total: number; change: number | null } | null;
  thin: boolean;
  headline: string;
  subline: string;
  comparison: string | null;
  /** "Background work forced on the PC slowed it down 4 times…" */
  backgroundText: string | null;
  recommendations: Recommendation[];
}

export interface ReportEntry {
  id: string;
  from: number;
  to: number;
  manual: boolean;
  verdict: HealthStatus;
}

export interface WeeklySettings {
  enabled: boolean;
  /** 0 = Monday … 6 = Sunday. */
  day: number;
}

/** The report on screen, for the AI context (read synchronously). */
let shown: WeeklyReport | null = null;
export const shownReport = () => shown;
export const setShownReport = (r: WeeklyReport | null) => {
  shown = r;
};

let previewSettings: WeeklySettings = { enabled: true, day: 0 };

export const weeklyApi = {
  list: (): Promise<ReportEntry[]> => (isDesktop ? invoke("weekly_list") : Promise.resolve(mockList())),
  get: (id?: string, manual?: boolean): Promise<WeeklyReport | null> =>
    isDesktop ? invoke("weekly_get", { id: id ?? null, manual: manual ?? null }) : Promise.resolve(mockReport(id)),
  generate: (): Promise<WeeklyReport> => (isDesktop ? invoke("weekly_generate") : new Promise((r) => setTimeout(() => r(mockReport()), 700))),
  settings: (): Promise<WeeklySettings> => (isDesktop ? invoke("weekly_settings") : Promise.resolve(previewSettings)),
  setSettings: async (settings: WeeklySettings) => {
    if (isDesktop) await invoke("weekly_set_settings", { settings });
    else previewSettings = settings;
  },
  /** A new report was made (once a week, or on request). */
  onReport(cb: (r: WeeklyReport) => void): () => void {
    if (!isDesktop) return () => {};
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    listen<WeeklyReport>("weekly", (e) => cb(e.payload)).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  },
};

/** "Monday", "lundi"… for 0 = Monday. */
export function weekdayName(day: number, long = true): string {
  // 2024-01-01 was a Monday.
  return new Date(2024, 0, 1 + day).toLocaleDateString(intlTag(), { weekday: long ? "long" : "short" });
}

/** "2 – 8 Nov." for a report (its `to` is the next day's midnight). */
export function periodLabel(r: { from: number; to: number }): string {
  const last = r.to - 1;
  const fmt = (ms: number, opts: Intl.DateTimeFormatOptions) => new Date(ms).toLocaleDateString(intlTag(), opts);
  const sameMonth = new Date(r.from).getMonth() === new Date(last).getMonth();
  return `${fmt(r.from, sameMonth ? { day: "numeric" } : { day: "numeric", month: "short" })} – ${fmt(last, { day: "numeric", month: "short", year: "numeric" })}`;
}

/** "45 min", "1 h 12", "37 h" (like the Rust side's durations). */
export function hoursText(ms: number): string {
  const m = Math.round(ms / 60_000);
  if (m < 60) return `${m}\u00a0min`;
  if (m >= 10 * 60 || m % 60 === 0) return `${Math.round(m / 60)}\u00a0h`;
  return `${Math.floor(m / 60)}\u00a0h\u00a0${String(m % 60).padStart(2, "0")}`;
}

/** The report as Markdown, to paste in a message to IT: figures and app names only. */
export function reportMarkdown(r: WeeklyReport, t: Messages = getT()): string {
  const w = t.weekly;
  const s = r.stats;
  const lines = [`# ${w.markdown.title} — ${periodLabel(r)}`, "", `**${r.headline}**`, "", [r.subline, r.comparison].filter(Boolean).join(" "), ""];
  lines.push(`## ${w.markdown.figures}`, "");
  const colon = intlTag().startsWith("fr") ? "\u202f:" : ":";
  const row = (label: string, value: string) => lines.push(`- ${label}${colon} ${value}`);
  row(w.figures.measured, hoursText(s.measuredMs));
  row(w.figures.slowdowns, `${s.slowdowns} (${hoursText(s.slowdownMs)})`);
  if (s.avgCpu !== null) row(w.figures.cpu, pct(s.avgCpu));
  if (s.avgMemory !== null) row(w.figures.memory, pct(s.avgMemory));
  row(w.figures.network, bytes(s.network));
  row(w.figures.updates, String(s.updates));
  if (r.culprits.length) {
    lines.push("", `## ${w.markdown.culprits}`, "");
    r.culprits.forEach((c) => lines.push(`- ${c.name} — ${w.culprits.line(c.slowdowns, hoursText(c.slowdownMs))}`));
  }
  if (r.background?.length) {
    // The part IT can act on: their agents and schedules.
    lines.push("", `## ${t.background.weekly.copyTitle}`, "");
    if (r.backgroundText) lines.push(r.backgroundText, "");
    r.background.forEach((b) => lines.push(`- ${b.name} — ${t.background.weekly.row(b.episodes, hoursText(b.ms))}`));
  }
  if (r.health.length) {
    lines.push("", `## ${w.markdown.health}`, "");
    r.health.forEach((h) => lines.push(`- ${h.title} (${w.health.status[h.status]}) — ${h.summary}`));
  }
  if (r.updates.length) {
    lines.push("", `## ${w.markdown.updates}`, "");
    r.updates.slice(0, 15).forEach((u) => lines.push(`- ${u.name}${u.from || u.to ? ` ${u.from ?? "?"} → ${u.to ?? "?"}` : ""}${u.important ? ` (${w.updates.important})` : ""}`));
  }
  if (r.recommendations.length) {
    lines.push("", `## ${w.markdown.todo}`, "");
    r.recommendations.forEach((x, i) => lines.push(`${i + 1}. **${x.title}** — ${x.detail}`));
  }
  return lines.join("\n");
}

// ------------------------------------------------------------------ preview

const DAY = 86_400_000;
const GB = 1024 ** 3;

/** Last Monday's local midnight. */
function lastMonday(weeksBack = 0): number {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  const back = (d.getDay() + 6) % 7;
  d.setDate(d.getDate() - back - 7 * weeksBack);
  return d.getTime();
}

function mockList(): ReportEntry[] {
  return [0, 1, 2].map((w) => {
    const to = lastMonday(w);
    return { id: new Date(to).toISOString().slice(0, 10), from: to - 7 * DAY, to, manual: false, verdict: (["watch", "problem", "good"] as const)[w] };
  });
}

function mockReport(id?: string): WeeklyReport {
  const t = getT().weekly.mock;
  const weeksBack = Math.max(0, mockList().findIndex((e) => e.id === id));
  const to = lastMonday(weeksBack);
  const from = to - 7 * DAY;
  const hours = [7.5, 8.2, 6.9, 8.8, 5.1, 0, 0.6];
  const slow = [12, 0, 38, 4, 18, 0, 0];
  const days: WeekDay[] = hours.map((h, i) => ({
    start: from + i * DAY,
    measuredMs: h * 3_600_000,
    slowdownMs: slow[i] * 60_000,
    slowdowns: slow[i] ? (slow[i] > 30 ? 2 : 1) : 0,
    avgCpu: h ? 14 + i * 2 : null,
    avgMemory: h ? 66 + (i % 3) * 5 : null,
  }));
  const stats: WeekStats = {
    measuredMs: hours.reduce((s, h) => s + h, 0) * 3_600_000,
    slowdowns: 4,
    slowdownMs: 72 * 60_000,
    avgCpu: 17.4,
    avgMemory: 71.2,
    problems: 9,
    leaks: 1,
    updates: 6,
    importantUpdates: 3,
    network: 14.2 * GB,
    backgroundEpisodes: 6,
    backgroundMs: 64 * 60_000,
  };
  const bt = getT().background;
  const bg = (activity: BgActivity, episodes: number, minutes: number) => ({ activity, episodes, ms: minutes * 60_000, name: bt.activities[activity].name });
  const background = [bg("configManager", 3, 41), bg("defender", 1, 14), bg("groupPolicy", 2, 9)];
  const app = (key: string, name: string, cpu: number, memoryGb: number, networkGb: number, hours: number): AppWeek => ({ key, name, cpu, memory: memoryGb * GB, network: networkGb * GB, hours });
  return {
    id: id ?? new Date(to).toISOString().slice(0, 10),
    from,
    to,
    generatedAtMs: to + 8.5 * 3_600_000,
    manual: false,
    verdict: "watch",
    stats,
    previous: { ...stats, slowdowns: 6, slowdownMs: 104 * 60_000, avgCpu: 19.1, avgMemory: 74.5, measuredMs: 33 * 3_600_000, network: 11.8 * GB, updates: 4 },
    days,
    worst: { from: days[2].start + 14.4 * 3_600_000, to: days[2].start + 14.4 * 3_600_000 + 26 * 60_000, strain: "memory", peak: 95, culprits: ["Microsoft Teams", "Visual Studio", "Google Chrome"] },
    culprits: [
      { key: "ms-teams", name: "Microsoft Teams", slowdowns: 3, slowdownMs: 58 * 60_000 },
      { key: "devenv", name: "Visual Studio", slowdowns: 2, slowdownMs: 44 * 60_000 },
      { key: "chrome", name: "Google Chrome", slowdowns: 1, slowdownMs: 26 * 60_000 },
    ],
    topCpu: [app("chrome", "Google Chrome", 4.1, 2.4, 6.1, 37), app("ms-teams", "Microsoft Teams", 2.8, 1.7, 3.4, 35), app("msmpeng", "Microsoft Defender Antivirus", 1.9, 0.38, 0, 37), app("devenv", "Visual Studio", 1.6, 1.4, 0.1, 22), app("code", "Visual Studio Code", 0.9, 0.8, 0.2, 18)],
    topMemory: [app("vmmem", "Virtual machines (WSL / Docker)", 0.8, 3.1, 0.4, 12), app("chrome", "Google Chrome", 4.1, 2.4, 6.1, 37), app("ms-teams", "Microsoft Teams", 2.8, 1.7, 3.4, 35), app("devenv", "Visual Studio", 1.6, 1.4, 0.1, 22), app("code", "Visual Studio Code", 0.9, 0.8, 0.2, 18)],
    topNetwork: [app("chrome", "Google Chrome", 4.1, 2.4, 6.1, 37), app("ms-teams", "Microsoft Teams", 2.8, 1.7, 3.4, 35), app("onedrive", "Microsoft OneDrive", 0.3, 0.12, 2.9, 37), app("outlook", "Microsoft Outlook (classic)", 0.7, 0.5, 0.6, 33)],
    leaks: [{ key: "ms-teams", name: "Microsoft Teams", atMs: days[2].start + 16 * 3_600_000 }],
    background,
    health: t.health.map((h) => ({ ...h, status: h.status as HealthStatus })),
    updates: [
      { name: "Google Chrome", from: "130.0.6723.70", to: "131.0.6778.86", important: true },
      { name: "Zoom Workplace", from: "6.2.5", to: "6.3.0", important: true },
      { name: "7-Zip", from: "24.07", to: "24.08", important: true },
      { name: "Notion", from: "3.14.0", to: "3.16.1", important: false },
      { name: "Spotify", from: "1.2.48", to: "1.2.50", important: false },
      { name: "Microsoft PowerToys", from: "0.85.1", to: "0.86.0", important: false },
    ],
    drive: { mount: "C:\\", free: 96 * GB, total: 475 * GB, change: -6.4 * GB },
    thin: false,
    headline: t.headline,
    subline: t.subline,
    comparison: t.comparison,
    backgroundText: bt.weekly.summary(stats.backgroundEpisodes, hoursText(stats.backgroundMs), background[0].name),
    recommendations: t.recommendations,
  };
}

