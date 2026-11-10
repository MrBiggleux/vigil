// Simulated "busy office PC" used when the UI runs outside the desktop app.

import type { AppGroup, Background, BackgroundView, Category, Insight, ProcessDetails, ProcessInfo, Report } from "./types";
import type { ReportSource } from "./backend";
import { bytes, pct, share } from "./format";
import { getT, type Messages } from "../i18n";

const MB = 1024 * 1024;
const GB = 1024 * MB;
const TOTAL = 16 * GB;

type MockApps = Messages["overview"]["mock"]["apps"];

interface Seed {
  key: string;
  name: string;
  category: Category;
  processes: number;
  memory: number;
  cpu: number;
  /** Where its texts are in overview.mock.apps (read at each report, so they follow the language). */
  texts?: keyof MockApps;
  disk?: number;
  /** Network bytes/s (received + sent). */
  net?: number;
  /** Background work: every process of the app, unless `child` says otherwise. */
  bg?: Background;
  /** Name and background of the helper processes (e.g. msiexec launched by the agent). */
  child?: [name: string, bg: Background];
}

/** A seed's name, description and tip in the current language. */
function textsOf(seed: Seed): { name: string; description: string | null; tip: string | null } {
  const t: { name?: string; description?: string; tip?: string } = seed.texts ? getT().overview.mock.apps[seed.texts] : {};
  return { name: t.name ?? seed.name, description: t.description ?? null, tip: t.tip ?? null };
}

const SEEDS: Seed[] = [
  { key: "chrome", name: "Google Chrome", category: "browser", processes: 34, memory: 2.6 * GB, cpu: 6, texts: "chrome", net: 900_000 },
  { key: "vmmem", name: "Virtual machines (WSL / Docker)", category: "development", processes: 1, memory: 3.1 * GB, cpu: 4, texts: "vmmem" },
  { key: "ms-teams", name: "Microsoft Teams", category: "communication", processes: 9, memory: 1.7 * GB, cpu: 3, texts: "teams", net: 350_000 },
  { key: "devenv", name: "Visual Studio", category: "development", processes: 1, memory: 1.4 * GB, cpu: 2, texts: "devenv" },
  { key: "msmpeng", name: "Microsoft Defender Antivirus", category: "security", processes: 1, memory: 380 * MB, cpu: 6, disk: 4 * MB, texts: "defender", bg: { activity: "defender" } },
  { key: "ccmexec", name: "Configuration Manager", category: "background", processes: 3, memory: 190 * MB, cpu: 31, disk: 45 * MB, bg: { activity: "configManager" }, child: ["msiexec.exe", { activity: "installer", via: "configManager" }] },
  { key: "tiworker", name: "Windows Modules Installer Worker", category: "system", processes: 1, memory: 240 * MB, cpu: 5, disk: 6 * MB, bg: { activity: "windowsUpdate" } },
  { key: "node", name: "Node.js", category: "development", processes: 4, memory: 900 * MB, cpu: 5, texts: "node" },
  { key: "code", name: "Visual Studio Code", category: "development", processes: 11, memory: 850 * MB, cpu: 2, texts: "code" },
  { key: "outlook", name: "Microsoft Outlook (classic)", category: "office", processes: 1, memory: 520 * MB, cpu: 1, texts: "outlook" },
  { key: "memory compression", name: "Memory compression", category: "system", processes: 1, memory: 610 * MB, cpu: 0.3, texts: "compression" },
  { key: "svchost", name: "Windows services", category: "system", processes: 82, memory: 760 * MB, cpu: 1.5, texts: "svchost", bg: { activity: "service" } },
  { key: "dwm", name: "Desktop Window Manager", category: "system", processes: 1, memory: 140 * MB, cpu: 2, texts: "dwm" },
  { key: "explorer", name: "Windows Explorer", category: "system", processes: 1, memory: 210 * MB, cpu: 0.4, texts: "explorer" },
  { key: "onedrive", name: "Microsoft OneDrive", category: "background", processes: 1, memory: 120 * MB, cpu: 0.2, texts: "onedrive", net: 1_400_000 },
  { key: "searchindexer", name: "Windows Search indexer", category: "background", processes: 1, memory: 60 * MB, cpu: 0.6, texts: "search", bg: { activity: "indexing" } },
  { key: "spotify", name: "Spotify", category: "media", processes: 6, memory: 330 * MB, cpu: 0.5, texts: "spotify", net: 40_000 },
  { key: "quicktool", name: "QuickTool", category: "other", processes: 1, memory: 38 * MB, cpu: 0.3 },
  { key: "corporateagent", name: "CorporateAgent", category: "other", processes: 2, memory: 95 * MB, cpu: 0.8, bg: { activity: "service" } },
];

/** `?nonettrace` in the address previews a PC where per-app network bytes aren't measured. */
const NET_TRACE = typeof location === "undefined" || !new URLSearchParams(location.search).has("nonettrace");

const PARAMS = typeof location === "undefined" ? new URLSearchParams() : new URLSearchParams(location.search);
/**
 * `?stress`: a busy work PC at real scale (about 120 apps and 350 processes),
 * to measure Vigil's own footprint. `?tick=250` speeds the reports up to
 * simulate hours in minutes.
 */
const STRESS = PARAMS.has("stress");
const TICK_MS = Number(PARAMS.get("tick")) || 1500;

const STRESS_CATEGORIES: Category[] = ["background", "system", "other", "development", "office", "media"];
const STRESS_SEEDS: Seed[] = STRESS
  ? Array.from({ length: 104 }, (_, i) => ({
      key: `tool-${i}`,
      name: `Tool ${i}`,
      category: STRESS_CATEGORIES[i % STRESS_CATEGORIES.length],
      processes: i % 9 === 0 ? 8 : i % 3 === 0 ? 3 : 1,
      memory: (20 + ((i * 37) % 300)) * MB,
      cpu: (i % 7) * 0.15,
      disk: i % 11 === 0 ? 400_000 : undefined,
      net: i % 13 === 0 ? 30_000 : undefined,
    }))
  : [];

const jitter = (value: number, amount: number) => Math.max(0, value * (1 + (Math.random() - 0.5) * amount));

function buildApp(seed: Seed, pidBase: number): AppGroup {
  const memory = jitter(seed.memory, 0.04);
  const cpu = Math.min(100, jitter(seed.cpu, 0.9));
  const processes: ProcessInfo[] = Array.from({ length: seed.processes }, (_, i) => {
    const weight = i === 0 ? 0.4 : 0.6 / Math.max(1, seed.processes - 1);
    const m = seed.processes === 1 ? memory : memory * weight;
    const helper = seed.key === "ms-teams" && i > 0;
    const child = i > 0 ? seed.child : undefined;
    const name = helper ? "msedgewebview2.exe" : child ? child[0] : `${seed.key}.exe`;
    const exe = `C:\\Program Files\\${seed.name}\\${name}`;
    return {
      pid: pidBase + i * 4,
      parentPid: i === 0 ? null : pidBase,
      name,
      exe,
      workingSet: m * 1.4,
      startedAt: 1_700_000_000 + i,
      depth: i === 0 ? 0 : 1,
      commandLine:
        i === 0
          ? `"${exe}"`
          : helper
            ? `"${exe}" --embedded-browser-webview=1 --webview-exe-name=ms-teams.exe --type=renderer --lang=en-US`
            : `"${exe}" --type=renderer --enable-features=MemorySaver --renderer-client-id=${i + 4}`,
      cpu: seed.processes === 1 ? cpu : cpu * weight,
      memory: m,
      virtualMemory: m * 1.6,
      diskRead: 0,
      diskWrite: 0,
      net: { received: 0, sent: 0, connections: i === 0 ? (seed.net ? 6 : 1) : 0 },
      ...(seed.bg ? { background: child ? child[1] : seed.bg } : {}),
      runTimeSecs: 3600 + i * 120,
    };
  });
  const disk = seed.disk ? jitter(seed.disk, 1) : 0;
  const netRate = seed.net && NET_TRACE ? jitter(seed.net, 1.2) : 0;
  if (disk) {
    const busy = processes[seed.child && processes.length > 1 ? 1 : 0];
    busy.diskRead = disk * 0.8;
    busy.diskWrite = disk * 0.2;
  }
  if (netRate) {
    processes[0].net.received = netRate * 0.85;
    processes[0].net.sent = netRate * 0.15;
  }
  const memPct = (memory / TOTAL) * 100;
  const texts = textsOf(seed);
  return {
    key: seed.key,
    displayName: texts.name,
    description: texts.description,
    tip: texts.tip,
    category: seed.category,
    cpu,
    memory,
    virtualMemory: memory * 1.6,
    diskRead: disk * 0.8,
    diskWrite: disk * 0.2,
    net: { received: netRate * 0.85, sent: netRate * 0.15, connections: seed.net ? 6 : 1 },
    // Like the engine: the busy managed part names the app.
    ...(seed.bg ? { background: seed.child && seed.bg.activity !== "service" ? seed.child[1] : seed.bg } : {}),
    processCount: seed.processes,
    summary: getT().overview.mock.summary(bytes(memory), share(memPct), cpu >= 1 ? pct(cpu) : null, seed.processes),
    processes,
  };
}

function buildReport(): Report {
  const t = getT().overview.mock;
  const apps = [...SEEDS, ...STRESS_SEEDS].map((s, i) => buildApp(s, 1000 + i * 400)).sort((a, b) => b.memory - a.memory);
  const usedByApps = apps.reduce((sum, a) => sum + a.memory, 0);
  const used = jitter(TOTAL * 0.84, 0.02);
  const cpuUsage = Math.min(100, apps.reduce((s, a) => s + a.cpu, 0) + jitter(4, 1));
  const top = apps.slice(0, 2);
  const usedPct = (used / TOTAL) * 100;

  const insights: Insight[] = [
    {
      id: "memory-pressure",
      severity: "warning",
      title: t.memoryTight.title,
      detail: t.memoryTight.detail(bytes(used), bytes(TOTAL), pct(usedPct)),
      suggestion: t.memoryTight.suggestion(top.map((a) => `${a.displayName} (${bytes(a.memory)})`)),
      appKey: null,
    },
    {
      id: "app-cpu:msmpeng",
      severity: "info",
      title: t.defenderBusy.title,
      detail: t.defenderBusy.detail(pct(23)),
      suggestion: t.apps.defender.tip,
      appKey: "msmpeng",
    },
    ...apps.slice(0, 3).map<Insight>((a) => ({
      id: `app-mem:${a.key}`,
      severity: "info",
      title: t.appMemory.title(a.displayName, bytes(a.memory)),
      detail: `${t.appMemory.detail(share((a.memory / TOTAL) * 100), a.processCount)} ${a.description ?? ""}`,
      suggestion: a.tip,
      appKey: a.key,
    })),
    {
      id: "app-procs:chrome",
      severity: "info",
      title: t.chromeProcesses.title,
      detail: t.chromeProcesses.detail,
      suggestion: t.apps.chrome.tip,
      appKey: "chrome",
    },
  ];

  const commitTotal = jitter(18.6 * GB, 0.02);
  return {
    timestampMs: Date.now(),
    network: {
      received: apps.reduce((s, a) => s + a.net.received, 0) + jitter(NET_TRACE ? 20_000 : 2_400_000, 1),
      sent: apps.reduce((s, a) => s + a.net.sent, 0) + jitter(5_000, 1),
      perApp: NET_TRACE,
    },
    uptimeSecs: 4 * 86400 + 3 * 3600 + 1200,
    machine: {
      hostName: "WORK-LAPTOP",
      osName: "Windows 11 Enterprise 24H2",
      cpuBrand: "Intel(R) Core(TM) i7-1365U",
      logicalCores: 12,
      physicalCores: 10,
    },
    cpu: {
      usage: cpuUsage,
      perCore: Array.from({ length: 12 }, () => Math.min(100, jitter(cpuUsage, 1.2))),
    },
    memory: {
      total: TOTAL,
      used,
      available: TOTAL - used,
      swapTotal: 8 * GB,
      swapUsed: 2.1 * GB,
      usedByApps,
      commit: {
        total: commitTotal,
        limit: TOTAL + 8 * GB,
        peak: commitTotal * 1.08,
        systemCache: 1.9 * GB,
        kernelPaged: 640 * MB,
        kernelNonpaged: 410 * MB,
        handleCount: 128_400,
        threadCount: 4_310,
      },
    },
    apps,
    insights,
    health: {
      status: "busy",
      headline: t.health.headline,
      subline: t.health.subline,
    },
    background: backgroundOf(apps),
  };
}

/** The preview's Configuration Manager deployment started three minutes before the page. */
const EPISODE_FROM = Date.now() - 3 * 60_000;

function backgroundOf(apps: AppGroup[]): BackgroundView {
  let cpu = 0;
  let disk = 0;
  let serviceCpu = 0;
  let serviceDisk = 0;
  for (const p of apps.flatMap((a) => a.processes)) {
    if (!p.background) continue;
    if (p.background.activity === "service") {
      serviceCpu += p.cpu;
      serviceDisk += p.diskRead + p.diskWrite;
    } else {
      cpu += p.cpu;
      disk += p.diskRead + p.diskWrite;
    }
  }
  const main: Background = { activity: "installer", via: "configManager" };
  return {
    cpu: Math.min(100, cpu),
    disk,
    serviceCpu,
    serviceDisk,
    main,
    episode: { from: EPISODE_FROM, main, process: "msiexec.exe", cpu: Math.min(100, cpu), disk },
  };
}

export class MockSource implements ReportSource {
  private interval = TICK_MS;
  private details = new Map<number, ProcessDetails>();

  /** Like the desktop app: paths and command lines stay out of the live report. */
  private next(): Report {
    const report = buildReport();
    this.details.clear();
    for (const app of report.apps) {
      app.processes = app.processes.map(({ exe, commandLine, ...p }) => {
        this.details.set(p.pid, { pid: p.pid, exe: exe ?? null, commandLine: commandLine ?? "" });
        return p;
      });
    }
    return report;
  }

  async latest() {
    return this.next();
  }

  async processDetails(pids: number[]) {
    return pids.flatMap((pid) => this.details.get(pid) ?? []);
  }

  subscribe(onReport: (report: Report) => void) {
    let timer: number;
    const tick = () => {
      onReport(this.next());
      timer = window.setTimeout(tick, this.interval);
    };
    timer = window.setTimeout(tick, this.interval);
    return () => window.clearTimeout(timer);
  }

  async getInterval() {
    return this.interval;
  }

  async setInterval(ms: number) {
    this.interval = ms;
    return ms;
  }
}
