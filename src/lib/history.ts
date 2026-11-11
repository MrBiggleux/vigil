// The timeline's data (src-tauri/src/history.rs, vigil-core history.rs).
// In the browser preview, a deterministic simulation stands in: the same
// moment always shows the same figures, so the view can be designed calmly.

import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "./backend";
import { bytes, pct } from "./format";
import { getT, intlTag } from "../i18n";
import type { BgActivity } from "./types";

export interface TimelinePoint {
  t: number;
  cpu: number | null;
  memory: number | null;
  memoryUsed: number | null;
  commit: number | null;
  disk: number | null;
  received: number | null;
  sent: number | null;
  /** Background work forced on the PC: processor %, disk bytes/s (null: unknown). */
  background: number | null;
  backgroundDisk: number | null;
}

/** The background activity behind a slowdown or present at a moment. */
export interface BgCause {
  /** `BgActivity` key. */
  activity: string;
  name: string;
  cpu: number;
}

export interface Span {
  from: number;
  to: number;
}

export type Strain = "cpu" | "memory" | "commit";

export interface AppFigures {
  key: string;
  name: string;
  cpu: number;
  memory: number;
  disk: number;
  net: number;
}

export interface Episode {
  from: number;
  to: number;
  strains: Strain[];
  peakCpu: number;
  peakMemory: number;
  peakCommit: number | null;
  title: string;
  detail: string;
  culprits: AppFigures[];
  background: BgCause | null;
}

export interface Timeline {
  from: number;
  to: number;
  stepMs: number;
  points: TimelinePoint[];
  gaps: Span[];
  episodes: Episode[];
}

export interface Moment {
  t: number;
  point: TimelinePoint;
  apps: AppFigures[];
  episode: Episode | null;
  background: BgCause | null;
}

/** The last timeline shown, for the AI context (read synchronously). */
let last: Timeline | null = null;
export const timelineSnapshot = () => last;
/** A timeline from the native app (assistant window), for the AI context. */
export const primeTimeline = (tl: Timeline | null) => {
  last = tl;
};

export const historyApi = {
  async timeline(from: number, to: number): Promise<Timeline> {
    const tl = isDesktop ? await invoke<Timeline>("history_timeline", { from, to }) : mockTimeline(from, to);
    last = tl;
    return tl;
  },
  async moment(t: number): Promise<Moment | null> {
    return isDesktop ? invoke<Moment | null>("history_moment", { t }) : mockMoment(t);
  },
};

// ------------------------------------------------------------------ preview

const SAMPLE_MS = 15_000;
const MIN = 60_000;
const HOUR = 60 * MIN;
const GB = 1024 ** 3;
const MB = 1024 ** 2;
const TOTAL = 16 * GB;

interface MockEpisode {
  /** Minutes before the anchor. */
  ago: number;
  minutes: number;
  strain: Strain;
  level: number;
  culprits: [key: string, name: string, cpu: number, memoryGb: number][];
  /** Background work behind it (`BgActivity` key) and its processor share. */
  bg?: [activity: BgActivity, cpu: number];
}

const EPISODES: MockEpisode[] = [
  { ago: 47, minutes: 4, strain: "cpu", level: 94, culprits: [["ms-teams", "Microsoft Teams", 41, 1.8], ["chrome", "Google Chrome", 22, 2.7]] },
  { ago: 190, minutes: 12, strain: "memory", level: 94, culprits: [["devenv", "Visual Studio", 6, 3.4], ["chrome", "Google Chrome", 9, 2.9]] },
  { ago: 95, minutes: 5, strain: "cpu", level: 92, culprits: [["svchost", "Windows services", 46, 0.8], ["ccmexec", "Configuration Manager", 21, 0.2]], bg: ["groupPolicy", 64] },
  { ago: 26 * 60, minutes: 6, strain: "cpu", level: 97, culprits: [["msmpeng", "Microsoft Defender Antivirus", 63, 0.4]], bg: ["defender", 63] },
  { ago: 3 * 24 * 60 + 130, minutes: 9, strain: "commit", level: 93, culprits: [["vmmem", "Virtual machines (WSL / Docker)", 4, 5.1], ["devenv", "Visual Studio", 3, 3.2]] },
];

const BASE_APPS: [key: string, name: string, cpu: number, memoryGb: number, net: number][] = [
  ["chrome", "Google Chrome", 4, 2.4, 120_000],
  ["ms-teams", "Microsoft Teams", 2.5, 1.6, 60_000],
  ["devenv", "Visual Studio", 1.5, 1.4, 0],
  ["vmmem", "Virtual machines (WSL / Docker)", 2, 3.0, 0],
  ["code", "Visual Studio Code", 1, 0.8, 0],
  ["onedrive", "Microsoft OneDrive", 0.4, 0.12, 300_000],
  ["outlook", "Microsoft Outlook (classic)", 0.8, 0.5, 20_000],
];

/** Stable for a few minutes, so reloading the preview shows the same story. */
const anchor = () => Math.floor(Date.now() / (5 * MIN)) * 5 * MIN;

/** A repeatable pseudo-random number in [0, 1) for a moment. */
function noise(t: number, salt: number): number {
  const x = Math.sin((Math.floor(t / SAMPLE_MS) + salt * 7919) * 12.9898) * 43758.5453;
  return x - Math.floor(x);
}

function episodeAt(t: number): MockEpisode | undefined {
  const a = anchor();
  return EPISODES.find((e) => t >= a - e.ago * MIN && t <= a - (e.ago - e.minutes) * MIN);
}

/** Nights (00:30–07:30) and one closed afternoon: no measurements, like a real PC. */
function measured(t: number): boolean {
  const d = new Date(t);
  const h = d.getHours() + d.getMinutes() / 60;
  if (h >= 0.5 && h < 7.5) return false;
  const a = anchor();
  return !(t > a - 2 * 24 * HOUR - 3 * HOUR && t < a - 2 * 24 * HOUR - HOUR);
}

function mockPoint(t: number): TimelinePoint {
  if (!measured(t))
    return { t, cpu: null, memory: null, memoryUsed: null, commit: null, disk: null, received: null, sent: null, background: null, backgroundDisk: null };
  const e = episodeAt(t);
  let cpu = 13 + 6 * Math.sin(t / (53 * MIN)) + 4 * Math.sin(t / (11 * MIN)) + 7 * noise(t, 1) ** 2;
  let memory = 68 + 7 * Math.sin(t / (3 * HOUR)) + 2 * noise(t, 2);
  let commit = 62 + 6 * Math.sin(t / (5 * HOUR)) + 2 * noise(t, 3);
  if (e?.strain === "cpu") cpu = e.level - 4 + 6 * noise(t, 4);
  if (e?.strain === "memory") memory = e.level - 2 + 3 * noise(t, 5);
  if (e?.strain === "commit") commit = e.level - 2 + 3 * noise(t, 6);
  const burst = noise(t, 7) > 0.97 ? 12 * MB * noise(t, 11) : 0;
  // Background work: a little all the time, the episode's share, and the
  // Configuration Manager deployment of the last few minutes (see mock.ts).
  let background = 0.6 + 1.5 * noise(t, 12) ** 2;
  if (e?.bg) background = e.bg[1] - 3 + 6 * noise(t, 13);
  const deploying = t > Date.now() - 3 * MIN;
  if (deploying) {
    background = 30 + 6 * noise(t, 14);
    cpu = Math.max(cpu, background + 12);
  }
  return {
    t,
    cpu: Math.max(1, Math.min(100, cpu)),
    memory: Math.min(100, memory),
    memoryUsed: (Math.min(100, memory) / 100) * TOTAL,
    commit: Math.min(100, commit),
    disk: 1.5 * MB + 3 * MB * noise(t, 8) + burst,
    received: 150_000 + 500_000 * noise(t, 9) ** 3,
    sent: 30_000 + 60_000 * noise(t, 10),
    background,
    backgroundDisk: deploying ? 40 * MB : 200_000 * noise(t, 15),
  };
}

function mockEpisode(e: MockEpisode): Episode {
  const t = getT().timeline.mock[e.strain];
  const a = anchor();
  const who = e.culprits.map(([, name, cpu, gb]) => `${name} (${e.strain === "cpu" ? pct(cpu) : bytes(gb * GB)})`);
  const list = new Intl.ListFormat(intlTag(), { type: "conjunction" }).format(who);
  return {
    from: a - e.ago * MIN,
    to: a - (e.ago - e.minutes) * MIN,
    strains: [e.strain],
    peakCpu: e.strain === "cpu" ? e.level + 3 : 40,
    peakMemory: e.strain === "memory" ? e.level + 1 : 75,
    peakCommit: e.strain === "commit" ? e.level + 1 : 65,
    title: e.bg ? getT().background.timeline.causeTitle(getT().background.activities[e.bg[0]].name) : t.title,
    detail: (e.bg ? `${getT().background.timeline.causeDetail(getT().background.activities[e.bg[0]].name, pct(e.bg[1]))} ` : "") + t.detail(pct(e.level), `${e.minutes} min`, list),
    culprits: e.culprits.map(([key, name, cpu, gb]) => ({ key, name, cpu, memory: gb * GB, disk: 0, net: 0 })),
    background: e.bg ? { activity: e.bg[0], name: getT().background.activities[e.bg[0]].name, cpu: e.bg[1] } : null,
  };
}

function mockTimeline(from: number, to: number): Timeline {
  const span = Math.max(SAMPLE_MS, to - from);
  const step = Math.max(SAMPLE_MS, Math.ceil(span / 600));
  const n = Math.ceil(span / step);
  const first = to - n * step;
  const points = Array.from({ length: n }, (_, i) => mockPoint(first + (i + 1) * step));
  const gaps: Span[] = [];
  let open: number | null = null;
  for (const p of points) {
    if (p.cpu === null && open === null) open = p.t - step;
    if (p.cpu !== null && open !== null) {
      gaps.push({ from: open, to: p.t - step });
      open = null;
    }
  }
  if (open !== null) gaps.push({ from: open, to });
  const episodes = EPISODES.map(mockEpisode)
    .filter((e) => e.to > from && e.from < to)
    .sort((a, b) => a.from - b.from);
  return { from, to, stepMs: step, points, gaps, episodes };
}

function mockMoment(t: number): Moment | null {
  const s = Math.round(t / SAMPLE_MS) * SAMPLE_MS;
  const point = mockPoint(s);
  if (point.cpu === null) return null;
  const e = episodeAt(s);
  const apps: AppFigures[] = BASE_APPS.map(([key, name, cpu, gb, net], i) => {
    const boost = e?.culprits.find((c) => c[0] === key);
    return {
      key,
      name,
      cpu: boost && e?.strain === "cpu" ? boost[2] : cpu * (0.5 + noise(s, 20 + i)),
      memory: (boost && e?.strain !== "cpu" ? boost[3] : gb) * GB * (0.97 + 0.06 * noise(s, 30 + i)),
      disk: noise(s, 40 + i) > 0.7 ? 2 * MB * noise(s, 50 + i) : 0,
      net: net * noise(s, 60 + i),
    };
  });
  for (const c of e?.culprits ?? []) {
    if (!apps.some((a) => a.key === c[0])) apps.push({ key: c[0], name: c[1], cpu: c[2], memory: c[3] * GB, disk: 0, net: 0 });
  }
  apps.sort((a, b) => b.cpu - a.cpu || b.memory - a.memory);
  const bgKey: BgActivity | null = e?.bg?.[0] ?? (s > Date.now() - 3 * MIN ? "configManager" : null);
  const background = bgKey ? { activity: bgKey, name: getT().background.activities[bgKey].name, cpu: point.background ?? 0 } : null;
  return { t: s, point, apps, episode: e ? mockEpisode(e) : null, background };
}
