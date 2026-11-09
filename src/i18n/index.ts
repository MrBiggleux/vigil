// Vigil's languages. English is the reference: every French namespace must have
// exactly the same keys (TypeScript checks it), so a missing translation doesn't compile.
//
// React tip: the current language lives in a tiny external store read with
// useSyncExternalStore — the same pattern as scanStore and activity.

import { invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { isDesktop } from "../lib/backend";
import { en } from "./en";
import { fr } from "./fr";

export type Locale = "en" | "fr";
export type Preference = "system" | Locale;
export type Messages = typeof en;

const catalogs: Record<Locale, Messages> = { en, fr };
const STORAGE_KEY = "vigil.language";

const systemLocale = (): Locale => (navigator.language?.toLowerCase().startsWith("fr") ? "fr" : "en");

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
export const intlTag = (l: Locale = locale) => (l === "fr" ? "fr-FR" : "en-GB");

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
