// Activity journal & notifications (src-tauri/src/activity.rs).
// A tiny external store: components read it with `useActivity()`.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { isDesktop } from "./backend";

export type EventKind = "problem" | "resolved" | "status" | "action" | "ai" | "updates";
export type EventLevel = "info" | "success" | "warning" | "critical";

export interface ActivityEvent {
  id: number;
  atMs: number;
  kind: EventKind;
  level: EventLevel;
  title: string;
  body: string;
  subject: string | null;
  read: boolean;
}

export interface NotifySettings {
  system: boolean;
  minLevel: EventLevel;
  onlyInBackground: boolean;
  resolved: boolean;
}

interface State {
  events: ActivityEvent[];
  unread: number;
  /** Events to show as in-app toasts. */
  toasts: ActivityEvent[];
}

let state: State = { events: [], unread: 0, toasts: [] };
const listeners = new Set<() => void>();
let started = false;

function set(next: Partial<State>) {
  state = { ...state, ...next };
  listeners.forEach((l) => l());
}

function receive(e: ActivityEvent) {
  set({
    events: [...state.events, e].slice(-500),
    unread: state.unread + (e.read ? 0 : 1),
    toasts: [...state.toasts, e].slice(-4),
  });
}

function start() {
  if (started) return;
  started = true;
  if (isDesktop) {
    invoke<{ events: ActivityEvent[]; unread: number }>("activity_list").then((v) => set({ events: v.events, unread: v.unread }));
    listen<ActivityEvent>("activity", (e) => receive(e.payload));
  } else {
    preview.events.forEach((e) => (e.read = e.id < 4));
    set({ events: preview.events, unread: preview.events.filter((e) => !e.read).length });
    window.setTimeout(() => receive(preview.live()), 4000);
  }
}

export const activity = {
  subscribe(l: () => void) {
    start();
    listeners.add(l);
    return () => void listeners.delete(l);
  },
  get: () => state,
  dismissToast(id: number) {
    set({ toasts: state.toasts.filter((t) => t.id !== id) });
  },
  async markAllRead() {
    if (state.unread === 0) return;
    set({ events: state.events.map((e) => ({ ...e, read: true })), unread: 0 });
    if (isDesktop) await invoke("activity_mark_read");
  },
  async clear() {
    set({ events: [], unread: 0, toasts: [] });
    if (isDesktop) await invoke("activity_clear");
  },
  /** Logs something only the UI knows about (an AI answer, for instance). */
  async add(kind: EventKind, level: EventLevel, title: string, body: string) {
    if (isDesktop) await invoke("activity_add", { kind, level, title, body });
    else receive({ id: Date.now(), atMs: Date.now(), kind, level, title, body, subject: null, read: false });
  },
  async settings(): Promise<NotifySettings> {
    if (isDesktop) return invoke<NotifySettings>("activity_settings");
    return { ...preview.settings };
  },
  async saveSettings(settings: NotifySettings) {
    if (isDesktop) await invoke("activity_set_settings", { settings });
    else preview.settings = settings;
  },
  async test() {
    if (isDesktop) return invoke<void>("activity_test");
    window.alert("Preview mode: the desktop app shows a Windows notification here.");
  },
};

export function useActivity(): State {
  return useSyncExternalStore(activity.subscribe, activity.get);
}

// ---------- Preview data ----------

const min = 60_000;
const now = Date.now();
const ev = (id: number, ago: number, kind: EventKind, level: EventLevel, title: string, body: string): ActivityEvent => ({
  id,
  atMs: now - ago,
  kind,
  level,
  title,
  body,
  subject: null,
  read: false,
});

const preview = {
  settings: { system: true, minLevel: "warning", onlyInBackground: true, resolved: true } as NotifySettings,
  events: [
    ev(1, 26 * 60 * min, "action", "success", "Cleaned up 3.6 GB", "16,014 files deleted. 30 were in use or protected and were left alone."),
    ev(2, 25 * 60 * min, "problem", "warning", "Drive C: is almost full", "Getting full — 21.4 GB free. Keep at least 10–15% free so Windows can update and stay fast."),
    ev(3, 3 * 60 * min, "problem", "warning", "Microsoft Defender Antivirus keeps the processor busy", "It has used 41% of the processor on average for the last 60 seconds.\n\nIf it is busy during builds, ask IT whether your source and package folders can be excluded from real-time scanning."),
    ev(4, 2 * 60 * min + 40 * min, "resolved", "success", "Resolved: Microsoft Defender Antivirus keeps the processor busy", "This is no longer happening."),
    ev(5, 38 * min, "problem", "critical", "Memory is almost full", "15.1 GB of your 16.0 GB of memory is in use (94%).\n\nClose what you are not using. The biggest right now: Virtual machines (WSL / Docker) (3.1 GB) and Google Chrome (2.6 GB)."),
    ev(6, 31 * min, "action", "success", "Ended Docker Desktop.exe (8120)", "4 process(es) ended."),
    ev(7, 30 * min, "ai", "info", "AI analysis ready", "Memory is the bottleneck: WSL/Docker and Chrome hold more than a third of your RAM…"),
    ev(8, 24 * min, "status", "success", "Your PC is back to normal", "2.7 GB of memory is free and the processor is lightly loaded."),
    ev(9, 20 * min, "updates", "info", "Google Chrome was updated to 131.0.6778.109", "Was 131.0.6778.86.\n\nDone without Vigil: by the app itself, Windows Update, the Microsoft Store, an administrator, an installer or another tool."),
    ev(11, 8 * 60 * min, "updates", "info", "OBS Studio was installed", "Version 31.0.0, by OBS Project.\n\nDone without Vigil: by the app itself, Windows Update, the Microsoft Store, an administrator, an installer or another tool."),
    ev(12, 7 * 60 * min, "updates", "info", "Zoom Workplace was uninstalled", "It was on version 6.2.11.\n\nDone without Vigil: by the app itself, Windows Update, the Microsoft Store, an administrator, an installer or another tool."),
    ev(10, 12 * min, "updates", "info", "3 apps were updated", "Microsoft Teams, Slack, Zoom Workplace\n\nMicrosoft Teams: 24295.605.3225.8804 → 24310.711.3237.1015\nSlack: 4.41.97 → 4.41.105\nZoom Workplace: 6.2.11 → 6.3.0\n\nDone without Vigil: by the app itself, Windows Update, the Microsoft Store, an administrator, an installer or another tool."),
  ],
  live: () =>
    ev(100, 0, "problem", "warning", "Microsoft Teams holds 2.1 GB of memory", "That is about a seventh of your RAM, spread over 9 processes.\n\nFully quitting and restarting Teams once a day releases memory it no longer needs."),
};
