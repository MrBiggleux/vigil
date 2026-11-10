// Background work forced on the PC: words for the UI (vigil-core background.rs).

import type { Messages } from "../i18n";
import { pct, rate } from "./format";
import type { Background } from "./types";

/** "Configuration Manager → Silent installation", or just "Windows Update". */
export function bgLabel(b: Background, t: Messages): string {
  const a = t.background.activities;
  return b.via && b.via !== b.activity ? `${a[b.via].name} → ${a[b.activity].name}` : a[b.activity].name;
}

/** The pill's tooltip: what it is, who launched it. */
export function bgTip(b: Background, t: Messages): string {
  const a = t.background.activities;
  const via = b.via && b.via !== b.activity ? a[b.via].name : null;
  return t.background.tip(a[b.activity].name, a[b.activity].explain, via);
}

/** "38 % of the processor and 90 MB/s of disk". */
export function bgFigures(cpu: number, disk: number, t: Messages): string {
  return t.background.figures(cpu >= 5 ? pct(cpu) : null, disk >= 1024 * 1024 ? rate(disk) : null);
}

/** "45 s", "3 min", "1 h 05". */
export function shortDuration(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s} s`;
  const m = Math.round(ms / 60_000);
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")}`;
}
