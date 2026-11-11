// Vigil's languages. English is the reference: every other catalog must have
// exactly the same keys (TypeScript checks it), so a missing translation doesn't compile.
//
// Adding a language: a folder of catalogs (copy `fr/`, typed `typeof en`), one line
// in LANGUAGES, and the same language in vigil-core's `i18n.rs` for the texts the
// Rust side writes (insights, notifications, tray).
//
// React tip: the current language lives in a tiny external store read with
// useSyncExternalStore — the same pattern as scanStore and activity.

import { invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { isDesktop } from "../lib/backend";
import { assistantInfo } from "../lib/bridge";
import { en } from "./en";
import { fr } from "./fr";

export type Messages = typeof en;

/**
 * The languages Vigil speaks, in the order of the picker. `name` is the
 * language's own name ("Français", not "French"): it is how people look for
 * their language in a list, whatever the current one.
 */
export const LANGUAGES = [
  { id: "en", name: "English", intl: "en-GB", messages: en },
  { id: "fr", name: "Français", intl: "fr-FR", messages: fr },
] as const satisfies readonly { id: string; name: string; intl: string; messages: Messages }[];

export type Locale = (typeof LANGUAGES)[number]["id"];
export type Preference = "system" | Locale;

const catalogs = Object.fromEntries(LANGUAGES.map((l) => [l.id, l.messages])) as Record<Locale, Messages>;
const STORAGE_KEY = "vigil.language";

/** The first language of the system that Vigil speaks, else English. */
export function systemLocale(): Locale {
  const wanted = navigator.languages?.length ? navigator.languages : [navigator.language];
  for (const tag of wanted) {
    const base = tag?.toLowerCase().split("-")[0];
    const found = LANGUAGES.find((l) => l.id === base);
    if (found) return found.id;
  }
  return "en";
}

let preference: Preference = "system";
let locale: Locale = systemLocale();
const listeners = new Set<() => void>();

function apply(p: Preference, resolved?: Locale) {
  preference = p;
  locale = resolved ?? (p === "system" ? systemLocale() : p);
  document.documentElement.lang = locale;
  listeners.forEach((l) => l());
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => listeners.delete(l);
}

export const i18n = {
  /** Loads the saved preference (call once, before the first render if possible). */
  async init() {
    // The native version's assistant window: the language chosen in Vigil.
    const given = LANGUAGES.find((l) => assistantInfo?.lang.startsWith(l.id));
    if (given) return apply(given.id, given.id);
    if (isDesktop) {
      try {
        const v = await invoke<{ preference: Preference; resolved: Locale }>("language_get");
        apply(v.preference, v.resolved);
        return;
      } catch {
        /* fall back to the browser's language */
      }
    }
    let saved: Preference = "system";
    try {
      saved = (localStorage.getItem(STORAGE_KEY) as Preference | null) ?? "system";
    } catch {
      /* storage unavailable */
    }
    apply(saved);
  },
  async setPreference(p: Preference) {
    if (isDesktop) {
      const v = await invoke<{ preference: Preference; resolved: Locale }>("language_set", { preference: p });
      apply(v.preference, v.resolved);
      return;
    }
    try {
      localStorage.setItem(STORAGE_KEY, p);
    } catch {
      /* not remembered */
    }
    apply(p);
  },
  get preference() {
    return preference;
  },
  get locale() {
    return locale;
  },
};

/** Messages for code outside React components (stores, formatters, mocks). */
export const getT = (): Messages => catalogs[locale];
export const getLocale = (): Locale => locale;
/** BCP 47 tag for Intl / toLocale…String. */
export const intlTag = (l: Locale = locale) => LANGUAGES.find((x) => x.id === l)?.intl ?? "en-GB";

/** The messages in the current language; re-renders when it changes. */
export function useT(): Messages {
  return catalogs[useSyncExternalStore(subscribe, () => locale)];
}

export function useLocale(): Locale {
  return useSyncExternalStore(subscribe, () => locale);
}

export function usePreference(): Preference {
  return useSyncExternalStore(subscribe, () => preference);
}
