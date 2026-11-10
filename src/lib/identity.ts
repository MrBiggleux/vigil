// Identity cards of running apps (src-tauri/src/identity.rs → vigil-core/src/identity).
// Local facts are always on; the online description (Wikidata / Wikipedia) is
// opt-in or on demand. In the browser preview, simulated cards stand in.
//
// React tip: settings and flags live in tiny external stores read with
// useSyncExternalStore, so the Settings dialog, the Apps list and the cards
// stay in sync without props drilling.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { getLocale, getT } from "../i18n";
import { isDesktop } from "./backend";

export type SignState = "signed" | "unsigned" | "invalid" | "unknown";
export type Location = "windows" | "program-files" | "user-programs" | "app-data" | "temp" | "downloads" | "removable" | "other";

export interface ExeFacts {
  path: string;
  version: { description: string | null; product: string | null; company: string | null; version: string | null; originalName: string | null };
  signature: { state: SignState; signer: string | null; catalog: boolean };
  location: Location;
  installed: { name: string; publisher: string | null } | null;
}

export interface OnlineDescription {
  query: string;
  found: boolean;
  title: string | null;
  description: string | null;
  extract: string | null;
  url: string | null;
  source: string | null;
  lang: string;
  fetchedMs: number;
}

export interface AppIdentity {
  key: string;
  name: string;
  facts: ExeFacts | null;
  catalog: string | null;
  package: { manager: string; id: string; name: string } | null;
  packageDescription: string | null;
  packageChecked: boolean;
  online: OnlineDescription | null;
  onlineQuery: string | null;
  synthesis: string;
  caution: { reason: string; advice: string } | null;
  known: boolean;
  checkedMs: number;
}

export interface ExeIdentity {
  pid: number;
  description: string | null;
  company: string | null;
  signer: string | null;
  signState: SignState;
}

export interface IdentitySettings {
  onlineAuto: boolean;
}

export interface IdentityFlag {
  key: string;
  reason: string;
}

// ---------- preview ----------

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

type MockSeed = { facts: ExeFacts; packageId?: string; online?: Omit<OnlineDescription, "fetchedMs" | "lang"> };

const v = (product: string | null, company: string | null, description: string | null, version: string | null): ExeFacts["version"] => ({
  product, company, description, version, originalName: null,
});

/** A few typical cases: Microsoft (catalog-signed), a third party, an unsigned tool in Temp. */
function mockSeed(key: string): MockSeed | null {
  const fr = getLocale() === "fr";
  const seeds: Record<string, MockSeed> = {
    chrome: {
      facts: { path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", version: v("Google Chrome", "Google LLC", "Google Chrome", "131.0.6778.86"), signature: { state: "signed", signer: "Google LLC", catalog: false }, location: "program-files", installed: { name: "Google Chrome", publisher: "Google LLC" } },
      packageId: "Google.Chrome",
    },
    "ms-teams": {
      facts: { path: "C:\\Program Files\\WindowsApps\\MSTeams_24295.605.3225.8804_x64__8wekyb3d8bbwe\\ms-teams.exe", version: v("Microsoft Teams", "Microsoft Corporation", "Microsoft Teams", "24295.605.3225.8804"), signature: { state: "signed", signer: "Microsoft Corporation", catalog: false }, location: "program-files", installed: null },
    },
    msmpeng: {
      facts: { path: "C:\\ProgramData\\Microsoft\\Windows Defender\\Platform\\4.18.24090.11-0\\MsMpEng.exe", version: v("Microsoft® Windows® Operating System", "Microsoft Corporation", "Antimalware Service Executable", "4.18.24090.11"), signature: { state: "signed", signer: "Microsoft Windows Publisher", catalog: true }, location: "other", installed: null },
    },
    spotify: {
      facts: { path: "C:\\Users\\Ann\\AppData\\Roaming\\Spotify\\Spotify.exe", version: v("Spotify", "Spotify Ltd", "Spotify", "1.2.50.335"), signature: { state: "signed", signer: "Spotify AB", catalog: false }, location: "app-data", installed: { name: "Spotify", publisher: "Spotify AB" } },
      packageId: "Spotify.Spotify",
      online: fr
        ? { query: "Spotify", found: true, title: "Spotify", description: "service suédois de streaming musical", extract: "Spotify est un service suédois de streaming musical sous forme de freemium. Il propose plus de 100 millions de titres et des podcasts.", url: "https://fr.wikipedia.org/wiki/Spotify", source: "Wikipedia" }
        : { query: "Spotify", found: true, title: "Spotify", description: "Swedish music streaming service", extract: "Spotify is a Swedish audio streaming and media service provider founded in 2006. It offers over 100 million songs and podcasts.", url: "https://en.wikipedia.org/wiki/Spotify", source: "Wikipedia" },
    },
    corporateagent: {
      facts: { path: "C:\\Program Files\\Contoso\\Agent\\CorporateAgent.exe", version: v("Contoso Endpoint Agent", "Contoso Ltd", "Compliance and inventory agent", "7.4.1.0"), signature: { state: "signed", signer: "Contoso Ltd", catalog: false }, location: "program-files", installed: { name: "Contoso Endpoint Agent", publisher: "Contoso Ltd" } },
    },
    quicktool: {
      facts: { path: "C:\\Users\\Ann\\AppData\\Local\\Temp\\qt4512\\quicktool.exe", version: v(null, null, null, null), signature: { state: "unsigned", signer: null, catalog: false }, location: "temp", installed: null },
    },
  };
  return seeds[key] ?? null;
}

const mockOnline = new Map<string, OnlineDescription>();
const mockPackageChecked = new Set<string>();
const mockFlags: IdentityFlag[] = [];

function mockCard(key: string, name: string, description: string | null): AppIdentity {
  const t = getT().identity.preview;
  const seed = mockSeed(key);
  const f = seed?.facts ?? null;
  const online = mockOnline.get(key) ?? null;
  const pkg = seed?.packageId ? { manager: "winget", id: seed.packageId, name } : null;
  const packageChecked = mockPackageChecked.has(key);
  const packageDescription = packageChecked && pkg ? t.packageDescription(name) : null;
  const known = !!description || !!pkg || !!f?.installed;
  const caution = f && !known && f.signature.state === "unsigned" && ["temp", "app-data", "downloads"].includes(f.location)
    ? { reason: t.cautionReason, advice: t.cautionAdvice }
    : null;
  const product = f?.version.product && !f.version.product.includes("Operating System") ? f.version.product.replace(/®|™/g, "") : name;
  const company = f?.version.company ?? f?.installed?.publisher ?? f?.signature.signer ?? null;
  const desc = description ?? packageDescription ?? online?.extract ?? online?.description ?? (f?.version.description && f.version.description !== product ? f.version.description : null);
  const sign = !f ? "" : f.signature.state === "signed" ? t.signedBy(f.signature.signer ?? "?") : f.signature.state === "unsigned" ? t.unsigned : "";
  const synthesis = [company ? t.itIsBy(product, company) : t.itIs(product), desc ? (desc.endsWith(".") ? desc : `${desc}.`).replace(/^./, (c) => c.toUpperCase()) : "", sign].filter(Boolean).join(" ");
  return {
    key, name, facts: f, catalog: description, package: pkg, packageDescription, packageChecked, online,
    onlineQuery: product, synthesis, caution, known, checkedMs: Date.now(),
  };
}

/** Names and catalog descriptions of the preview's apps (to build simulated cards). */
let previewApps: (key: string) => { name: string; description: string | null } | null = () => null;
export const setPreviewApps = (fn: typeof previewApps) => {
  previewApps = fn;
  // The flagged tool shows on the Apps list once the "background pass" ran.
  if (!mockFlags.length && fn("quicktool")) {
    mockFlags.push({ key: "quicktool", reason: getT().identity.preview.cautionReason });
    publishFlags([...mockFlags]);
  }
};

function previewCard(key: string): AppIdentity | null {
  const a = previewApps(key);
  return a ? mockCard(key, a.name, a.description) : null;
}

// ---------- cards ----------

/** Last card per app, for the AI context (which is built synchronously). */
const cards = new Map<string, AppIdentity>();
const remember = (c: AppIdentity | null) => {
  if (c) cards.set(c.key, c);
  return c;
};
export const cachedIdentity = (key: string) => cards.get(key) ?? null;

export const identityApi = {
  async card(key: string): Promise<AppIdentity | null> {
    if (isDesktop) return remember(await invoke<AppIdentity | null>("app_identity", { key }));
    await sleep(350);
    return remember(previewCard(key));
  },
  /** The package manager's description (a few seconds: it runs winget). */
  async packageDescription(key: string): Promise<AppIdentity | null> {
    if (isDesktop) return remember(await invoke<AppIdentity | null>("app_identity_package", { key }));
    await sleep(900);
    mockPackageChecked.add(key);
    return remember(previewCard(key));
  },
  /** Wikidata / Wikipedia: only the product name is sent. */
  async online(key: string, force = false): Promise<AppIdentity | null> {
    if (isDesktop) return remember(await invoke<AppIdentity | null>("app_identity_online", { key, force }));
    await sleep(1200);
    const seed = mockSeed(key);
    const name = previewApps(key)?.name ?? key;
    mockOnline.set(key, {
      ...(seed?.online ?? { query: name, found: false, title: null, description: null, extract: null, url: null, source: null }),
      lang: getLocale(),
      fetchedMs: Date.now(),
    });
    return remember(previewCard(key));
  },
  async exes(pids: number[]): Promise<ExeIdentity[]> {
    if (isDesktop) return invoke<ExeIdentity[]>("exe_identities", { pids });
    return [];
  },
};

/** Preview: the tooltip data of a process, from its app's simulated card. */
export function previewExe(key: string): ExeIdentity | null {
  const f = mockSeed(key)?.facts;
  return f ? { pid: 0, description: f.version.description, company: f.version.company, signer: f.signature.signer, signState: f.signature.state } : null;
}

// ---------- settings ----------

let settings: IdentitySettings = { onlineAuto: false };
const settingsListeners = new Set<() => void>();
const publishSettings = (s: IdentitySettings) => {
  settings = s;
  settingsListeners.forEach((l) => l());
};
let settingsLoaded = false;

function loadSettings() {
  if (settingsLoaded) return;
  settingsLoaded = true;
  if (!isDesktop) return;
  invoke<IdentitySettings>("identity_settings").then(publishSettings).catch(() => {});
  listen<IdentitySettings>("identity-settings", (e) => publishSettings(e.payload));
}

export function useIdentitySettings(): IdentitySettings {
  loadSettings();
  return useSyncExternalStore(
    (l) => {
      settingsListeners.add(l);
      return () => settingsListeners.delete(l);
    },
    () => settings,
  );
}

export async function setIdentitySettings(s: IdentitySettings) {
  publishSettings(s);
  if (isDesktop) publishSettings(await invoke<IdentitySettings>("identity_set_settings", { settings: s }));
}

// ---------- flags ("À vérifier" on the Apps list) ----------

let flags: IdentityFlag[] = [];
const flagListeners = new Set<() => void>();
function publishFlags(f: IdentityFlag[]) {
  flags = f;
  flagListeners.forEach((l) => l());
}
let flagsLoaded = false;

function loadFlags() {
  if (flagsLoaded) return;
  flagsLoaded = true;
  if (!isDesktop) return;
  invoke<IdentityFlag[]>("identity_flags").then(publishFlags).catch(() => {});
  listen<IdentityFlag[]>("identity-flags", (e) => publishFlags(e.payload));
}

export function useIdentityFlags(): IdentityFlag[] {
  loadFlags();
  return useSyncExternalStore(
    (l) => {
      flagListeners.add(l);
      return () => flagListeners.delete(l);
    },
    () => flags,
  );
}
