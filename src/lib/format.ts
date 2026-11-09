import { getLocale, getT } from "../i18n";

const KB = 1024;
const MB = KB * 1024;
const GB = MB * 1024;

/** A number in the current language: "1.5" / "1,5". */
export function num(value: number, digits = 0): string {
  const s = value.toFixed(digits);
  return getLocale() === "fr" ? s.replace(".", ",") : s;
}

// French puts a (narrow, unbreakable) space before units and "%".
const SP = () => (getLocale() === "fr" ? "\u202f" : " ");

export function bytes(value: number): string {
  const u = getT().common.units;
  if (value >= 0.95 * GB) return `${num(value / GB, 1)}${SP()}${u.gb}`;
  if (value >= MB) return `${Math.round(value / MB)}${SP()}${u.mb}`;
  if (value >= KB) return `${Math.round(value / KB)}${SP()}${u.kb}`;
  return `${value}${SP()}${u.b}`;
}

export function rate(bytesPerSecond: number): string {
  return bytesPerSecond < KB ? "—" : `${bytes(bytesPerSecond)}${getT().common.units.perSecond}`;
}

export function pct(value: number, digits = 0): string {
  return getLocale() === "fr" ? `${num(value, digits)}\u202f%` : `${value.toFixed(digits)}%`;
}

export function ratio(part: number, whole: number): number {
  return whole > 0 ? (part / whole) * 100 : 0;
}

export function duration(seconds: number): string {
  const d = Math.floor(seconds / 86400);
  const h = Math.floor((seconds % 86400) / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const u = getT().common.units;
  if (d > 0) return `${d}${u.day} ${h}${u.hour}`;
  if (h > 0) return `${h}${u.hour} ${m}${u.minute}`;
  return `${m}${u.minute}`;
}

/** Same wording as the Rust side (format::share). */
export function share(p: number): string {
  const w = getT().common.share;
  if (p < 2) return w.tiny;
  if (p < 8) return w.small;
  if (p < 15) return w.tenth;
  if (p < 22) return w.fifth;
  if (p < 29) return w.quarter;
  if (p < 40) return w.third;
  if (p < 60) return w.half;
  if (p < 70) return w.twoThirds;
  if (p < 85) return w.threeQuarters;
  return w.almostAll;
}

/** Maps a load percentage to a tone used for colours. */
export type Tone = "calm" | "busy" | "hot";
export function tone(p: number, busyAt = 60, hotAt = 85): Tone {
  if (p >= hotAt) return "hot";
  if (p >= busyAt) return "busy";
  return "calm";
}

/**
 * Style for a bar filled to `percent` (0–100). It scales the bar instead of
 * changing its width: the compositor animates a transform without laying out
 * the page again, which matters for bars that move at every report.
 */
export function barFill(percent: number, min = 0): { transform: string } {
  const f = Math.max(min, Math.min(100, Number.isFinite(percent) ? percent : 0)) / 100;
  return { transform: `scaleX(${f.toFixed(4)})` };
}
