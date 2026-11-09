// Thin bridge to the Rust side. When the UI runs in a plain browser
// (`npm run dev` without Tauri), it falls back to simulated data so the
// interface can be designed and tweaked without building the desktop app.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Report } from "./types";
import { MockSource } from "./mock";

export const isDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type Unsubscribe = () => void;

export interface ReportSource {
  latest(): Promise<Report | null>;
  subscribe(onReport: (report: Report) => void): Unsubscribe;
  getInterval(): Promise<number>;
  setInterval(ms: number): Promise<number>;
}

class TauriSource implements ReportSource {
  latest() {
    return invoke<Report | null>("latest_report");
  }

  subscribe(onReport: (report: Report) => void): Unsubscribe {
    // `listen` is async; remember whether we were unsubscribed before it resolved.
    let unlisten: Unsubscribe | null = null;
    let cancelled = false;
    listen<Report>("report", (event) => onReport(event.payload)).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }

  getInterval() {
    return invoke<number>("refresh_interval");
  }

  setInterval(ms: number) {
    return invoke<number>("set_refresh_interval", { ms });
  }
}

export const source: ReportSource = isDesktop ? new TauriSource() : new MockSource();
