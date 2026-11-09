// Installed software & updates — the former Ressac app (src-tauri/src/software.rs).

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isDesktop } from "./backend";

export interface SoftwareApp {
  name: string;
  id: string;
  manager: string;
  installed_version: string | null;
  available_version: string | null;
  source: string | null;
  publisher: string | null;
  can_upgrade: boolean;
  hasUpdate: boolean;
  alsoIn: string[];
}

export interface Scan {
  apps: SoftwareApp[];
  errors: { manager: string; message: string }[];
  refreshedMs: number;
}

export type Policy = { mode: "latest" } | { mode: "major"; major: string } | { mode: "ignore" };

export interface BackgroundCheck {
  enabled: boolean;
  intervalMinutes: number;
  notify: boolean;
}

export interface SoftwareSettings {
  policies: Record<string, Policy>;
  sources: Record<string, boolean>;
  downloadDir: string | null;
  background: BackgroundCheck;
}

export interface SoftwareView {
  scan: Scan | null;
  settings: SoftwareSettings;
  sources: { id: string; available: boolean }[];
  scanning: boolean;
  downloadDir: string;
}

export interface InstallerFile {
  /** Package id (its folder), when Vigil downloaded it. */
  id: string | null;
  name: string;
  path: string;
  bytes: number;
  modifiedMs: number;
}

export interface DetailField {
  label: string;
  value: string;
}

export const appKey = (a: SoftwareApp) => `${a.manager}:${a.id}`;

export const MANAGER_LABEL: Record<string, string> = { winget: "winget", choco: "Chocolatey", "*": "" };

// ---------- version helpers (same rules as Rust's software::policy) ----------

export function compareVersions(a: string, b: string): number {
  const split = (v: string) => v.split(/[^0-9A-Za-z]+/).filter(Boolean);
  const [pa, pb] = [split(a), split(b)];
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const [x, y] = [pa[i], pb[i]];
    if (x === undefined) return -1;
    if (y === undefined) return 1;
    const [nx, ny] = [Number(x), Number(y)];
    const c = Number.isFinite(nx) && Number.isFinite(ny) ? nx - ny : x.localeCompare(y);
    if (c !== 0) return c;
  }
  return 0;
}

export const majorOf = (v: string | null | undefined) => v?.match(/\d+/)?.[0] ?? null;

export function latestOfMajor(versions: string[], major: string, newerThan?: string | null): string | null {
  return (
    versions
      .filter((v) => majorOf(v) === major && (!newerThan || compareVersions(v, newerThan) > 0))
      .sort((a, b) => compareVersions(b, a))[0] ?? null
  );
}

/** Is the update worth offering, given the app's rule? */
export function wantsUpdate(app: SoftwareApp, policy: Policy | undefined): boolean {
  if (!app.hasUpdate) return false;
  if (!policy || policy.mode === "latest") return true;
  if (policy.mode === "ignore") return false;
  return majorOf(app.available_version) === policy.major;
}

// ---------- API ----------

export const softwareApi = {
  state: (): Promise<SoftwareView> => (isDesktop ? invoke("software_state") : preview.state()),
  scan: (): Promise<Scan> => (isDesktop ? invoke("software_scan") : preview.scan()),
  details: (a: SoftwareApp): Promise<DetailField[]> =>
    isDesktop ? invoke("software_details", { manager: a.manager, id: a.id }) : preview.details(a),
  versions: (a: SoftwareApp): Promise<string[]> =>
    isDesktop ? invoke("software_versions", { manager: a.manager, id: a.id }) : preview.versions(a),
  upgrade(a: SoftwareApp, version: string | undefined, onLine: (l: string) => void): Promise<boolean> {
    if (!isDesktop) return preview.upgrade(onLine);
    const ch = new Channel<string>();
    ch.onmessage = onLine;
    return invoke("software_upgrade", { manager: a.manager, id: a.id, name: a.name, version: version ?? null, onProgress: ch });
  },
  download(a: SoftwareApp, version: string | undefined, onLine: (l: string) => void): Promise<string> {
    if (!isDesktop) return preview.upgrade(onLine).then(() => "C:\\Users\\alex\\Downloads\\Vigil");
    const ch = new Channel<string>();
    ch.onmessage = onLine;
    return invoke("software_download", { id: a.id, version: version ?? null, onProgress: ch });
  },
  installInteractive(a: SoftwareApp, version: string | undefined, onLine: (l: string) => void): Promise<void> {
    if (!isDesktop) return preview.upgrade(onLine).then(() => undefined);
    const ch = new Channel<string>();
    ch.onmessage = onLine;
    return invoke("software_install_interactive", { id: a.id, name: a.name, version: version ?? null, onProgress: ch });
  },
  /** Installers in the download folder, newest first. */
  installers: (): Promise<InstallerFile[]> => (isDesktop ? invoke("software_installers") : Promise.resolve(previewInstallers)),
  runInstaller: (path: string) => (isDesktop ? invoke<void>("software_run_installer", { path }) : Promise.resolve()),
  setPolicy: (key: string, policy: Policy | null) =>
    isDesktop ? invoke<void>("software_set_policy", { key, policy }) : Promise.resolve(),
  setSources: (sources: Record<string, boolean>) =>
    isDesktop ? invoke<void>("software_set_sources", { sources }) : Promise.resolve(),
  setBackground: (background: BackgroundCheck) =>
    isDesktop ? invoke<void>("software_set_background", { background }) : Promise.resolve(),
  setDownloadDir: (dir: string | null) =>
    isDesktop ? invoke<void>("software_set_download_dir", { dir }) : Promise.resolve(),
  downloadStats: (): Promise<{ path: string; exists: boolean; files: number; bytes: number }> =>
    isDesktop
      ? invoke("software_download_stats")
      : Promise.resolve({ path: "C:\\Users\\alex\\Downloads\\Vigil", exists: true, files: 6, bytes: 412 * 1024 * 1024 }),
  cleanDownloads: (): Promise<number> => (isDesktop ? invoke("software_clean_downloads") : Promise.resolve(412 * 1024 * 1024)),
  openDownloads: () => (isDesktop ? invoke<void>("software_open_downloads") : Promise.resolve()),
  openUrl: (url: string) => (isDesktop ? invoke<void>("software_open_url", { url }) : Promise.resolve(void window.open(url))),
  icons: (): Promise<{ name: string; url: string }[]> => (isDesktop ? invoke("software_icons") : Promise.resolve([])),
  autostart: (): Promise<boolean> => (isDesktop ? invoke("autostart_enabled") : Promise.resolve(false)),
  setAutostart: (enabled: boolean) => (isDesktop ? invoke<void>("set_autostart", { enabled }) : Promise.resolve()),
  onScan(cb: (s: Scan) => void): () => void {
    if (!isDesktop) return () => {};
    let off: (() => void) | null = null;
    let cancelled = false;
    listen<Scan>("software-scan", (e) => cb(e.payload)).then((fn) => (cancelled ? fn() : (off = fn)));
    return () => {
      cancelled = true;
      off?.();
    };
  },
};

// ---------- Preview ----------

const pkg = (name: string, id: string, installed: string, available: string | null, publisher: string, manager = "winget", alsoIn: string[] = []): SoftwareApp => ({
  name, id, manager, installed_version: installed, available_version: available, source: "winget", publisher,
  can_upgrade: true, hasUpdate: available !== null, alsoIn,
});

const previewApps: SoftwareApp[] = [
  pkg("7-Zip 24.08 (x64)", "7zip.7zip", "24.08", "24.09", "Igor Pavlov", "winget", ["choco"]),
  pkg("Docker Desktop", "Docker.DockerDesktop", "4.36.0", "4.37.1", "Docker Inc."),
  pkg("Git", "Git.Git", "2.47.0", "2.47.1", "The Git Development Community"),
  pkg("Google Chrome", "Google.Chrome", "131.0.6778.86", null, "Google LLC"),
  pkg("Microsoft Teams", "Microsoft.Teams", "24295.605.3225.8804", null, "Microsoft Corporation"),
  pkg("Microsoft Visual Studio Code", "Microsoft.VisualStudioCode", "1.95.3", "1.96.0", "Microsoft Corporation"),
  pkg("Mozilla Firefox (x64 en-US)", "Mozilla.Firefox", "128.5.1", "133.0", "Mozilla"),
  pkg("Node.js", "OpenJS.NodeJS.LTS", "22.11.0", "22.12.0", "OpenJS Foundation"),
  pkg("Notepad++ (64-bit x64)", "Notepad++.Notepad++", "8.7.1", "8.7.4", "Notepad++ Team"),
  pkg("PowerToys (Preview) x64", "Microsoft.PowerToys", "0.86.0", null, "Microsoft Corporation"),
  pkg("Slack", "SlackTechnologies.Slack", "4.41.97", null, "Slack Technologies Inc."),
  pkg("Spotify", "Spotify.Spotify", "1.2.50", null, "Spotify AB"),
  pkg("VLC media player", "VideoLAN.VLC", "3.0.20", "3.0.21", "VideoLAN"),
  pkg("Zoom Workplace", "Zoom.Zoom", "6.2.11", null, "Zoom Communications, Inc."),
];

const previewInstallers: InstallerFile[] = [
  { id: "Docker.DockerDesktop", name: "Docker Desktop_4.37.1_Machine_X64_exe.exe", path: "C:\\Users\\alex\\Downloads\\Vigil\\Docker.DockerDesktop\\Docker Desktop_4.37.1_Machine_X64_exe.exe", bytes: 498 * 1024 * 1024, modifiedMs: Date.now() - 3 * 3600_000 },
  { id: "Notepad++.Notepad++", name: "Notepad++_8.7.4_Machine_X64_nullsoft.exe", path: "C:\\Users\\alex\\Downloads\\Vigil\\Notepad++.Notepad++\\Notepad++_8.7.4_Machine_X64_nullsoft.exe", bytes: 5 * 1024 * 1024, modifiedMs: Date.now() - 26 * 3600_000 },
];

const previewSettings: SoftwareSettings = {
  policies: { "winget:Mozilla.Firefox": { mode: "major", major: "128" }, "winget:Docker.DockerDesktop": { mode: "ignore" } },
  sources: {},
  downloadDir: null,
  background: { enabled: true, intervalMinutes: 360, notify: true },
};

const preview = {
  async state(): Promise<SoftwareView> {
    return {
      scan: { apps: previewApps, errors: [], refreshedMs: Date.now() - 42 * 60_000 },
      settings: previewSettings,
      sources: [{ id: "winget", available: true }, { id: "choco", available: false }],
      scanning: false,
      downloadDir: "C:\\Users\\alex\\Downloads\\Vigil",
    };
  },
  async scan(): Promise<Scan> {
    await new Promise((r) => setTimeout(r, 1500));
    return { apps: previewApps, errors: [], refreshedMs: Date.now() };
  },
  async details(a: SoftwareApp): Promise<DetailField[]> {
    await new Promise((r) => setTimeout(r, 300));
    return [
      { label: "Publisher", value: a.publisher ?? "" },
      { label: "Description", value: `${a.name} — a popular application.` },
      { label: "Homepage", value: "https://example.com" },
      { label: "License", value: "Proprietary" },
    ];
  },
  async versions(a: SoftwareApp): Promise<string[]> {
    if (a.id === "Mozilla.Firefox") return ["133.0", "132.0.2", "128.6.0", "128.5.2", "128.5.1"];
    return a.available_version ? [a.available_version, a.installed_version ?? ""] : [];
  },
  async upgrade(onLine: (l: string) => void): Promise<boolean> {
    for (const l of ["Found package", "Downloading 12 %", "Downloading 64 %", "Downloading 100 %", "Starting package install…", "Successfully installed"]) {
      await new Promise((r) => setTimeout(r, 350));
      onLine(l);
    }
    return true;
  },
};
