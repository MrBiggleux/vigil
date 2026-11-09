// Simulated "busy office PC" used when the UI runs outside the desktop app.

import type { AppGroup, Category, Insight, ProcessInfo, Report } from "./types";
import type { ReportSource } from "./backend";
import { bytes, share } from "./format";

const MB = 1024 * 1024;
const GB = 1024 * MB;
const TOTAL = 16 * GB;

interface Seed {
  key: string;
  name: string;
  category: Category;
  processes: number;
  memory: number;
  cpu: number;
  description?: string;
  tip?: string;
  disk?: number;
}

const SEEDS: Seed[] = [
  { key: "chrome", name: "Google Chrome", category: "browser", processes: 34, memory: 2.6 * GB, cpu: 6,
    description: "Web browser. Each tab and extension runs in its own process, which is why you see many of them.",
    tip: "Close tabs you are not using, or turn on Memory Saver in Chrome settings → Performance." },
  { key: "vmmem", name: "Virtual machines (WSL / Docker)", category: "development", processes: 1, memory: 3.1 * GB, cpu: 4,
    description: "Memory and processor used by a Linux virtual machine — WSL or Docker Desktop.",
    tip: "Limit it with a .wslconfig file (memory=4GB), or run 'wsl --shutdown' when you are done." },
  { key: "ms-teams", name: "Microsoft Teams", category: "communication", processes: 9, memory: 1.7 * GB, cpu: 3,
    description: "Chat and meetings. Built on web technologies, so it behaves a lot like a browser.",
    tip: "Teams often holds 1–2 GB. Fully quitting and restarting it once a day releases memory it no longer needs." },
  { key: "devenv", name: "Visual Studio", category: "development", processes: 1, memory: 1.4 * GB, cpu: 2,
    description: "Full IDE. Loading large solutions and background analysis use a lot of memory." },
  { key: "msmpeng", name: "Microsoft Defender Antivirus", category: "security", processes: 1, memory: 380 * MB, cpu: 24, disk: 40 * MB,
    description: "Scans files as they are opened or written. Builds and package installs trigger lots of scanning.",
    tip: "If it is busy during builds, ask IT whether your source and package folders can be excluded from real-time scanning." },
  { key: "node", name: "Node.js", category: "development", processes: 4, memory: 900 * MB, cpu: 5,
    description: "Runs JavaScript tools: dev servers, Angular/React builds, language servers…" },
  { key: "code", name: "Visual Studio Code", category: "development", processes: 11, memory: 850 * MB, cpu: 2,
    description: "Code editor. Extensions and language servers each add their own processes." },
  { key: "outlook", name: "Microsoft Outlook (classic)", category: "office", processes: 1, memory: 520 * MB, cpu: 1,
    description: "Email and calendar. Indexes and syncs your mailbox in the background." },
  { key: "memory compression", name: "Memory compression", category: "system", processes: 1, memory: 610 * MB, cpu: 0.3,
    description: "Windows squeezes rarely used memory here instead of writing it to disk. Large values mean RAM is tight." },
  { key: "svchost", name: "Windows services", category: "system", processes: 82, memory: 760 * MB, cpu: 1.5,
    description: "A shared container that runs dozens of Windows services (updates, networking, audio…)." },
  { key: "dwm", name: "Desktop Window Manager", category: "system", processes: 1, memory: 140 * MB, cpu: 2,
    description: "Draws everything you see on screen, including transparency and animations." },
  { key: "explorer", name: "Windows Explorer", category: "system", processes: 1, memory: 210 * MB, cpu: 0.4,
    description: "The taskbar, Start menu and file windows." },
  { key: "onedrive", name: "Microsoft OneDrive", category: "background", processes: 1, memory: 120 * MB, cpu: 0.2,
    description: "Keeps your files in sync with the cloud. Busy while uploading or downloading." },
  { key: "searchindexer", name: "Windows Search indexer", category: "background", processes: 1, memory: 60 * MB, cpu: 0.6,
    description: "Builds an index of your files so search is fast. Busy after many files change." },
  { key: "spotify", name: "Spotify", category: "media", processes: 6, memory: 330 * MB, cpu: 0.5,
    description: "Music streaming." },
  { key: "corporateagent", name: "CorporateAgent", category: "other", processes: 2, memory: 95 * MB, cpu: 0.8 },
];

const jitter = (value: number, amount: number) => Math.max(0, value * (1 + (Math.random() - 0.5) * amount));

function buildApp(seed: Seed, pidBase: number): AppGroup {
  const memory = jitter(seed.memory, 0.04);
  const cpu = Math.min(100, jitter(seed.cpu, 0.9));
  const processes: ProcessInfo[] = Array.from({ length: seed.processes }, (_, i) => {
    const weight = i === 0 ? 0.4 : 0.6 / Math.max(1, seed.processes - 1);
    const m = seed.processes === 1 ? memory : memory * weight;
    const helper = seed.key === "ms-teams" && i > 0;
    const name = helper ? "msedgewebview2.exe" : `${seed.key}.exe`;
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
      runTimeSecs: 3600 + i * 120,
    };
  });
  const disk = seed.disk ? jitter(seed.disk, 1) : 0;
  const memPct = (memory / TOTAL) * 100;
  return {
    key: seed.key,
    displayName: seed.name,
    description: seed.description ?? null,
    tip: seed.tip ?? null,
    category: seed.category,
    cpu,
    memory,
    virtualMemory: memory * 1.6,
    diskRead: disk * 0.8,
    diskWrite: disk * 0.2,
    processCount: seed.processes,
    summary:
      `Holds ${bytes(memory)} of memory (${share(memPct)} of your RAM)` +
      (cpu >= 1 ? ` and uses ${cpu.toFixed(0)}% of the processor` : " and is barely using the processor") +
      (seed.processes > 1 ? `, spread over ${seed.processes} processes.` : "."),
    processes,
  };
}

function buildReport(): Report {
  const apps = SEEDS.map((s, i) => buildApp(s, 1000 + i * 400)).sort((a, b) => b.memory - a.memory);
  const usedByApps = apps.reduce((sum, a) => sum + a.memory, 0);
  const used = jitter(TOTAL * 0.84, 0.02);
  const cpuUsage = Math.min(100, apps.reduce((s, a) => s + a.cpu, 0) + jitter(4, 1));
  const top = apps.slice(0, 2);
  const usedPct = (used / TOTAL) * 100;

  const insights: Insight[] = [
    {
      id: "memory-pressure",
      severity: "warning",
      title: "Memory is getting tight",
      detail: `${bytes(used)} of your ${bytes(TOTAL)} of memory is in use (${usedPct.toFixed(0)}%). When memory runs out, Windows moves data to the disk, which is far slower — this is the most common reason a computer feels sluggish.`,
      suggestion: `Close what you are not using. The biggest right now: ${top.map((a) => `${a.displayName} (${bytes(a.memory)})`).join(" and ")}.`,
      appKey: null,
    },
    {
      id: "app-cpu:msmpeng",
      severity: "info",
      title: "Microsoft Defender Antivirus keeps the processor busy",
      detail: "It has used 23% of the processor on average for the last 60 seconds. Scans files as they are opened or written. Builds and package installs trigger lots of scanning.",
      suggestion: SEEDS.find((s) => s.key === "msmpeng")!.tip!,
      appKey: "msmpeng",
    },
    ...apps.slice(0, 3).map<Insight>((a) => ({
      id: `app-mem:${a.key}`,
      severity: "info",
      title: `${a.displayName} holds ${bytes(a.memory)} of memory`,
      detail: `That is ${share((a.memory / TOTAL) * 100)} of your RAM${a.processCount > 1 ? `, spread over ${a.processCount} processes` : ""}. ${a.description ?? ""}`,
      suggestion: a.tip,
      appKey: a.key,
    })),
    {
      id: "app-procs:chrome",
      severity: "info",
      title: "Google Chrome runs 34 processes",
      detail: "Modern apps split themselves into many small processes (one per tab, extension or plugin) so that one crash does not take everything down. Each one has its own overhead, so they add up.",
      suggestion: SEEDS[0].tip!,
      appKey: "chrome",
    },
  ];

  const commitTotal = jitter(18.6 * GB, 0.02);
  return {
    timestampMs: Date.now(),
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
      headline: "Your PC is busy",
      subline: "Memory is getting tight.",
    },
  };
}

export class MockSource implements ReportSource {
  private interval = 1500;

  async latest() {
    return buildReport();
  }

  subscribe(onReport: (report: Report) => void) {
    let timer: number;
    const tick = () => {
      onReport(buildReport());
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
