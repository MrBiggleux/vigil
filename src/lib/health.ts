// Hardware & system health (src-tauri/health.rs → vigil-core/src/health).
// Also read by the AI context and, later, the weekly report.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getLocale, getT } from "../i18n";
import { isDesktop } from "./backend";

export type HealthStatus = "good" | "watch" | "problem";
export type HealthArea = "disk" | "space" | "battery" | "memory" | "stability" | "windows" | "restart" | "updates" | "security" | "temperature";

export interface HealthCheck {
  /** Stable: "battery", "disk:0", "space:C:". */
  id: string;
  area: HealthArea;
  status: HealthStatus;
  title: string;
  figure: string | null;
  /** 0–100, drawn as a bar. */
  gauge: number | null;
  summary: string;
  advice: string | null;
  /** A change to plan for rather than something wrong today. */
  anticipate: boolean;
  /** Inventory group with the details. */
  group: string | null;
}

export interface HealthReport {
  verdict: HealthStatus;
  headline: string;
  checks: HealthCheck[];
  checkedAtMs: number;
  /** Checks that need Vigil to run as administrator. */
  needsAdmin: string[];
}

let cache: HealthReport | null = null;
let cacheLocale = "";

/**
 * The health checks. Without `refresh`, the desktop app re-assesses its last
 * findings (instant, in the current language); with it, Windows is asked again.
 */
export async function loadHealth(refresh = false): Promise<HealthReport> {
  if (cache && !refresh && cacheLocale === getLocale()) return cache;
  cacheLocale = getLocale();
  cache = isDesktop ? await invoke<HealthReport>("health_check", { refresh }) : await previewHealth(refresh);
  return cache;
}

/** Last loaded report, for the AI context and the weekly report (no fetch). */
export const cachedHealth = () => cache;
/** A health report from the native app (assistant window), for the AI context. */
export const primeHealth = (report: HealthReport | null) => {
  cache = report;
  cacheLocale = getLocale();
};

/** Called when the background check (every few hours) finds new results. */
export function onHealth(cb: (report: HealthReport) => void): () => void {
  if (!isDesktop) return () => {};
  let unlisten: (() => void) | null = null;
  let cancelled = false;
  listen<HealthReport>("health", (e) => {
    cache = e.payload;
    cacheLocale = getLocale();
    cb(e.payload);
  }).then((fn) => (cancelled ? fn() : (unlisten = fn)));
  return () => {
    cancelled = true;
    unlisten?.();
  };
}

/** Plain-text lines (AI context, reports). */
export function healthLines(report: HealthReport): string[] {
  const out = [`Health check: ${report.headline}`];
  for (const c of report.checks) {
    const tag = c.status === "good" ? "OK" : c.status === "watch" ? "WATCH" : "PROBLEM";
    out.push(`- [${tag}${c.anticipate ? ", to plan for" : ""}] ${c.title}${c.figure ? ` (${c.figure})` : ""}: ${c.summary}${c.advice && c.status !== "good" ? ` Advice: ${c.advice}` : ""}`);
  }
  if (report.needsAdmin.length) out.push(`- Not checked (needs administrator rights): ${report.needsAdmin.join(", ")}`);
  return out;
}

async function previewHealth(refresh: boolean): Promise<HealthReport> {
  await new Promise((r) => setTimeout(r, refresh ? 1200 : 500));
  const p = getT().system.health.preview;
  const c = p.checks;
  const mk = (
    id: string,
    area: HealthArea,
    status: HealthStatus,
    texts: { title: string; figure: string; summary: string; advice?: string },
    group: string,
    extra: Partial<HealthCheck> = {},
  ): HealthCheck => ({ id, area, status, gauge: null, anticipate: false, advice: null, ...texts, group, ...extra });
  return {
    verdict: "watch",
    headline: p.headline,
    checkedAtMs: Date.now() - (refresh ? 0 : 4 * 60_000),
    needsAdmin: [],
    checks: [
      mk("space:C:", "space", "watch", c.space, "disks", { gauge: 80, anticipate: true }),
      mk("battery", "battery", "watch", c.battery, "battery", { gauge: 74, anticipate: true }),
      mk("restart", "restart", "watch", c.restart, "os"),
      mk("stability", "stability", "watch", c.stability, "os"),
      mk("disk:0", "disk", "good", c.disk, "disks", { gauge: 6, advice: null }),
      mk("memory", "memory", "good", c.memory, "memory", { gauge: 71, advice: null }),
      mk("windows", "windows", "good", c.windows, "os", { advice: null }),
      mk("updates", "updates", "good", c.updates, "os", { advice: null }),
      mk("antivirus", "security", "good", c.antivirus, "security", { advice: null }),
      mk("firewall", "security", "good", c.firewall, "security", { advice: null }),
      mk("bitlocker", "security", "good", c.bitlocker, "security", { advice: null }),
    ],
  };
}
