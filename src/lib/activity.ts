// Activity journal & notifications (src-tauri/src/activity.rs).
// A tiny external store: components read it with `useActivity()`.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { isDesktop } from "./backend";
import { isAssistant } from "./bridge";
import { getT } from "../i18n";

export type EventKind = "problem" | "resolved" | "status" | "action" | "ai" | "updates" | "report";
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
  // The assistant window gets the journal from the native app (prime).
  if (isAssistant) return;
  if (isDesktop) {
    invoke<{ events: ActivityEvent[]; unread: number }>("activity_list").then((v) => set({ events: v.events, unread: v.unread }));
    listen<ActivityEvent>("activity", (e) => receive(e.payload));
  } else {
    const events = preview.events();
    events.forEach((e) => (e.read = e.id < 4));
    set({ events, unread: events.filter((e) => !e.read).length });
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
  /** The journal from the native app (assistant window), for the AI context. */
  prime: (events: ActivityEvent[]) => set({ events, unread: events.filter((e) => !e.read).length }),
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
    window.alert(getT().activity.notify.previewAlert);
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
  /** Built on demand, so the texts follow the current language. */
  events: (): ActivityEvent[] => {
    const p = getT().activity.preview;
    const b = getT().background.preview;
    const elsewhere = `\n\n${p.elsewhere}`;
    return [
      ev(1, 26 * 60 * min, "action", "success", p.cleaned.title, p.cleaned.body),
      ev(2, 25 * 60 * min, "problem", "warning", p.driveFull.title, p.driveFull.body),
      ev(3, 3 * 60 * min, "problem", "warning", p.defender.title, p.defender.body),
      ev(4, 2 * 60 * min + 40 * min, "resolved", "success", p.defenderResolved.title, p.defenderResolved.body),
      ev(5, 38 * min, "problem", "critical", p.memoryFull.title, p.memoryFull.body),
      ev(6, 31 * min, "action", "success", p.ended.title, p.ended.body),
      ev(7, 30 * min, "ai", "info", p.ai.title, p.ai.body),
      ev(8, 24 * min, "status", "success", p.normal.title, p.normal.body),
      ev(9, 20 * min, "updates", "info", p.chrome.title, p.chrome.body + elsewhere),
      ev(11, 8 * 60 * min, "updates", "info", p.obs.title, p.obs.body + elsewhere),
      ev(12, 7 * 60 * min, "updates", "info", p.zoom.title, p.zoom.body + elsewhere),
      ev(
        10,
        12 * min,
        "updates",
        "info",
        p.threeApps.title,
        "Microsoft Teams, Slack, Zoom Workplace\n\nMicrosoft Teams: 24295.605.3225.8804 → 24310.711.3237.1015\nSlack: 4.41.97 → 4.41.105\nZoom Workplace: 6.2.11 → 6.3.0" +
          elsewhere,
      ),
      // Background work forced on the PC: one event per episode, and a long Group Policy run.
      {
        ...ev(13, 95 * min, "problem", "warning", b.episode.title, b.episode.body),
        subject: "bg-episode:configManager:660000",
      },
      { ...ev(14, 5 * 60 * min, "problem", "info", b.policy.title, b.policy.body), subject: "bg-episode:groupPolicy:200000" },
    ];
  },
  live: () => {
    const p = getT().activity.preview;
    return ev(100, 0, "problem", "warning", p.teams.title, p.teams.body);
  },
};
