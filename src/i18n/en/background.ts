// Background work forced on the PC (vigil-core background.rs): Group Policy,
// management agents, silent installs, Windows maintenance…
import type { BgActivity } from "../../lib/types";

const activities: Record<BgActivity, { name: string; explain: string }> = {
  groupPolicy: {
    name: "Group Policy",
    explain: "Windows applies the rules set by your IT department: security settings, scripts, network drives.",
  },
  configManager: {
    name: "Configuration Manager",
    explain: "IT's management agent: it installs apps and updates, runs scripts and checks the PC's compliance.",
  },
  intune: { name: "Microsoft Intune", explain: "IT's cloud management: it deploys apps, scripts and settings to the PC." },
  installer: { name: "Silent installation", explain: "An app is being installed or updated without a window (Windows Installer)." },
  windowsUpdate: { name: "Windows Update", explain: "Windows prepares or installs updates: unpacking, checking and optimising files." },
  defender: { name: "Antivirus scan", explain: "Microsoft Defender checks files for threats, sometimes a full scan planned by IT." },
  office: { name: "Office update", explain: "Microsoft 365 / Office downloads and applies its updates." },
  updater: { name: "App updater", explain: "An app's own updater (browser, meeting app…) checks for or installs a new version." },
  securityAgent: { name: "Security or inventory agent", explain: "Software installed by IT to protect or inventory the PC." },
  telemetry: { name: "Windows telemetry", explain: "Windows gathers compatibility and usage data for Microsoft." },
  dotNet: { name: ".NET optimisation", explain: "After an update, Windows pre-compiles .NET programs so they start faster." },
  indexing: { name: "Search indexing", explain: "Windows indexes files and e-mails so searching them is instant." },
  script: { name: "Background script", explain: "A script runs without a window, often pushed by IT." },
  service: { name: "Background service", explain: "A Windows or app service: it runs without a window, outside your session." },
};

export const background = {
  activities,
  /** Pill on an app row. */
  pill: "Background",
  forcedPill: "Forced",
  launchedBy: (name: string) => `launched by ${name}`,
  /** Tooltip of the pill. */
  tip: (name: string, explain: string, via: string | null) => (via ? `${name}, launched by ${via}. ${explain}` : `${name}. ${explain}`),
  filters: { all: "All", mine: "My apps", background: "Background" },
  filterTip: "Background: services, IT agents and Windows maintenance, which run without a window, often outside your session.",
  noneHere: "Nothing in the background matches.",
  /** Banner while an episode runs. */
  now: (what: string, figures: string, since: string) => `Background work is slowing the PC: ${what} has been using ${figures} for ${since}.`,
  nowHint: "Started by IT or by Windows: you usually can't stop it. Vigil keeps a record in Activity, and the weekly report sums it up.",
  figures: (cpu: string | null, disk: string | null) =>
    cpu && disk ? `${cpu} of the processor and ${disk} of disk` : cpu ? `${cpu} of the processor` : disk ? `${disk} of disk` : "few resources",
  timeline: {
    series: "Forced background work",
    seriesHint: "Dashed: the share taken by background work forced on the PC (IT agents, Windows maintenance).",
    moment: (name: string, cpu: string) => `Background: ${name}, ${cpu} of the processor`,
    cause: "Background",
    /** Preview data only (the desktop app gets these sentences from the engine). */
    causeTitle: (name: string) => `Processor saturated by background work: ${name}`,
    causeDetail: (name: string, share: string) => `Cause: ${name}, running in the background (${share} of the processor on average).`,
  },
  weekly: {
    title: "Forced background work",
    hint: "Work started by IT or Windows that slowed the PC: worth showing IT if it keeps landing during working hours.",
    row: (episodes: number, duration: string) => `${episodes === 1 ? "1 time" : `${episodes} times`} · ${duration}`,
    copyTitle: "Forced background work",
    /** Preview data only. */
    summary: (n: number, total: string, name: string) =>
      `Background work forced on the PC slowed it down ${n === 1 ? "1 time" : `${n} times`} (${total} in all), mostly ${name}.`,
  },
  activityFilter: "Background",
  /** Preview data only (the desktop app gets these events from the engine). */
  preview: {
    episode: {
      title: "Background work: Configuration Manager (11 min)",
      body: "Configuration Manager → Silent installation (msiexec.exe) ran for 11 min: 34% of the processor and 52 MB/s of disk on average, peaks at 71% of the processor and 140 MB/s of disk. Also busy: Windows Update.\n\nIT's management agent: it installs apps and updates, runs scripts and checks the PC's compliance.",
    },
    policy: {
      title: "Group Policy applied: 3 min",
      body: "Windows spent 3 min applying the computer policies set by IT. Windows applies the rules set by your IT department: security settings, scripts, network drives.",
    },
  },
};
