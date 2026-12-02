// Turns the live report into a compact, privacy-conscious text block for the
// AI. The exact same text is shown to the user under "Data sent", so there are
// no surprises about what leaves the machine.
//
// Deliberately NOT included: machine name, executable paths, command lines,
// user names.

import { cachedIdentity } from "./identity";
import type { View } from "../components/Sidebar";
import type { HistoryPoint } from "../hooks/useReport";
import { bytes, duration, pct, ratio, rate } from "./format";
import type { AppGroup, Background, Report } from "./types";
import { scanStore } from "./scanStore";
import { cachedInventory } from "./inventory";
import { cachedHealth, healthLines } from "./health";
import { activity } from "./activity";
import { servicesSnapshot } from "./servicesStore";
import type { ServiceRow } from "./services";
import { softwareSnapshot } from "./softwareStore";
import { timelineSnapshot } from "./history";
import { shownReport } from "./weekly";
import { optimizerLines, optimizerSnapshot } from "./optimizer";
import { crashDossier } from "./crashes";
import { thermalLines } from "./thermal";
import { getT } from "../i18n";

export interface AiFocus {
  view: View;
  appKey?: string;
  /** A Windows service to present (its name). */
  serviceName?: string;
}

/** A service of the last list seen, by name (case-insensitive, as Windows). */
export const findService = (name: string) => {
  const n = name.toLowerCase();
  return servicesSnapshot().find((s) => s.name.toLowerCase() === n);
};

const BASE_PROMPT = `You are the performance assistant built into Vigil, a desktop app that explains in plain language why a computer is slow. The user is usually a professional on a work laptop, not necessarily a systems expert.

You receive live measurements inside <vigil_data> tags. Base every statement on that data; if something cannot be known from it, say so rather than guessing. Process names are given as recognised by Vigil.

How to answer:
- Start with a one or two sentence verdict: what is (or is not) slowing the computer down.
- Then give concrete, prioritised actions the user can take today, each with the expected benefit (e.g. "frees about 3 GB").
- Explain jargon in a few words when you use it.
- Flag actions that need administrator rights or IT approval on a managed work computer, and never suggest disabling security software.
- Do not recommend ending Windows system processes.
- Use short Markdown: a few headings or a numbered list, no tables unless comparing several apps. Aim for under 250 words unless the user asks for more.`;

/**
 * The system prompt of every request (all providers, Copilot included, receive it).
 * The data block stays in English; the answer follows the user's language: the
 * `ai.answerLanguage` line (empty in English) is the single place that says so.
 * Read at send time, never at module load: the language can change at runtime.
 */
export function systemPrompt(): string {
  const language = getT().ai.answerLanguage;
  return language ? `${BASE_PROMPT}\n\n${language}` : BASE_PROMPT;
}

const MAX_APPS: Record<View, number> = { overview: 12, apps: 25, memory: 15, storage: 5, system: 5, crashes: 6, insights: 10, activity: 8, timeline: 8, weekly: 8, services: 5, updates: 5, learn: 6 };

export function buildContext(report: Report, history: HistoryPoint[], focus: AiFocus): string {
  const { machine, cpu, memory, health } = report;
  const lines: string[] = [];
  const push = (s = "") => lines.push(s);

  push(`Snapshot: ${new Date(report.timestampMs).toLocaleString("en-GB")} (local time)`);
  push(`User is looking at: ${VIEW_LABEL[focus.view]}`);
  push(
    `Machine: ${machine.osName}; ${machine.cpuBrand}; ${machine.logicalCores} logical cores; ` +
      `${bytes(memory.total)} RAM; running for ${duration(report.uptimeSecs)}`,
  );
  push(`Vigil's verdict: ${health.headline} — ${health.subline}`);
  push();

  push(`Processor: ${pct(cpu.usage)} now${trend(history, (h) => h.cpu)}`);
  push(
    `Physical memory: ${bytes(memory.used)} of ${bytes(memory.total)} used (${pct(ratio(memory.used, memory.total))}), ` +
      `${bytes(memory.available)} available${trend(history, (h) => h.memory)}`,
  );
  const c = memory.commit;
  if (c) {
    push(
      `Virtual memory (commit): ${bytes(c.total)} of ${bytes(c.limit)} limit (${pct(ratio(c.total, c.limit))}), ` +
        `peak ${bytes(c.peak)}`,
    );
    if (focus.view === "memory" || focus.view === "overview") {
      push(
        `Memory detail: apps' working sets ${bytes(memory.usedByApps)}, file cache ${bytes(c.systemCache)}, ` +
          `kernel paged ${bytes(c.kernelPaged)}, kernel non-paged ${bytes(c.kernelNonpaged)}, ` +
          `${c.threadCount} threads, ${c.handleCount} handles`,
      );
    }
  } else if (memory.swapTotal > 0) {
    push(`Swap: ${bytes(memory.swapUsed)} of ${bytes(memory.swapTotal)} used`);
  }
  if (focus.view === "memory") optimizerLines(optimizerSnapshot()).forEach((l) => push(l));
  push();

  const limit = MAX_APPS[focus.view];
  const byMemory = [...report.apps].sort((a, b) => b.memory - a.memory).slice(0, limit);
  push(`Top apps by physical memory (name | category | processes | CPU | RAM | virtual | disk):`);
  byMemory.forEach((a) => push(`- ${appLine(a)}`));

  const byCpu = [...report.apps]
    .sort((a, b) => b.cpu - a.cpu)
    .filter((a) => a.cpu >= 1 && !byMemory.includes(a))
    .slice(0, 8);
  if (byCpu.length) {
    push(`Other apps using the processor:`);
    byCpu.forEach((a) => push(`- ${appLine(a)}`));
  }
  push(...backgroundLines(report));
  const busyDisk = report.apps.filter((a) => a.diskRead + a.diskWrite >= 5 * 1024 * 1024).slice(0, 6);
  if (busyDisk.length) {
    push(`Disk activity: ${busyDisk.map((a) => `${a.displayName} ${rate(a.diskRead + a.diskWrite)}`).join("; ")}`);
  }
  const net = report.network;
  push(`Network, whole PC: ${rate(net.received)} received, ${rate(net.sent)} sent`);
  if (net.perApp) {
    const busyNet = [...report.apps]
      .filter((a) => a.net.received + a.net.sent >= 50 * 1024)
      .sort((a, b) => b.net.received + b.net.sent - (a.net.received + a.net.sent))
      .slice(0, 6);
    if (busyNet.length) {
      push(`Network per app (received / sent): ${busyNet.map((a) => `${a.displayName} ${rate(a.net.received)} / ${rate(a.net.sent)}`).join("; ")}`);
    }
  } else {
    // Bytes per app need Windows' network trace (admin): connections are what we know.
    const connected = [...report.apps]
      .filter((a) => a.net.connections > 0)
      .sort((a, b) => b.net.connections - a.net.connections)
      .slice(0, 6);
    if (connected.length) {
      push(`Open network connections per app (traffic per app not measured): ${connected.map((a) => `${a.displayName} ${a.net.connections}`).join("; ")}`);
    }
  }
  push(`Total: ${report.apps.length} apps, ${report.apps.reduce((n, a) => n + a.processCount, 0)} processes`);
  push();

  if (report.insights.length) {
    push(`Vigil's own observations:`);
    report.insights.forEach((i) => {
      const detail = focus.view === "insights" ? ` — ${i.detail}` : "";
      push(`- [${i.severity}] ${i.title}${detail}`);
    });
  } else {
    push(`Vigil's own observations: none, nothing unusual.`);
  }

  if (focus.view === "storage") {
    push();
    lines.push(...storageLines());
  }
  if (focus.view === "updates") {
    push();
    lines.push(...softwareLines());
  }
  if (focus.view === "services") {
    push();
    lines.push(...servicesLines());
  }
  if (focus.view === "timeline") {
    push();
    lines.push(...timelineLines());
  }
  if (focus.view === "weekly") {
    push();
    lines.push(...weeklyLines());
  }
  if (focus.view === "activity") {
    push();
    lines.push(...activityLines());
  }
  if (focus.view === "system" || focus.view === "overview") {
    push();
    lines.push(...systemLines(focus.view === "system"));
  }
  const temps = thermalLines();
  if (temps.length && (focus.view === "overview" || focus.view === "system" || focus.view === "crashes")) {
    push();
    push("Temperatures now (thresholds depend on the part):");
    temps.forEach((l) => push(`- ${l}`));
  }
  if (focus.view === "crashes") {
    push();
    const dossier = crashDossier();
    lines.push(dossier ?? "Crash data: not read yet.");
  }

  const service = focus.serviceName ? findService(focus.serviceName) : undefined;
  if (service) {
    push();
    lines.push(...serviceFocusLines(service, report));
  }

  const app = focus.appKey ? report.apps.find((a) => a.key === focus.appKey) : undefined;
  if (app) {
    push();
    push(`Focus app: ${app.displayName}`);
    if (app.description) push(`What it is: ${app.description}`);
    // Identity card, if it was opened: facts only, never the file path.
    const card = cachedIdentity(app.key);
    if (card) {
      const f = card.facts;
      if (f?.version.product) push(`Product: ${f.version.product}`);
      if (f?.version.company) push(`Publisher: ${f.version.company}`);
      if (f) push(`Signature: ${f.signature.state}${f.signature.signer ? ` (${f.signature.signer})` : ""}; location: ${f.location}`);
      if (f?.installed) push(`Installed program: ${f.installed.name}`);
      if (card.packageDescription) push(`Package description: ${card.packageDescription}`);
      if (card.online?.found) push(`Encyclopedia: ${card.online.extract ?? card.online.description}`);
      if (card.caution) push(`Vigil's caution: ${card.caution.reason}`);
    }
    push(`Footprint: ${app.summary}`);
    push(`Its processes (pid | CPU | RAM | virtual | running for):`);
    app.processes.slice(0, 15).forEach((p) =>
      push(`- ${p.pid} | ${pct(p.cpu, 1)} | ${bytes(p.memory)} | ${bytes(p.virtualMemory)} | ${duration(p.runTimeSecs)}`),
    );
    if (app.processes.length > 15) push(`- …and ${app.processes.length - 15} more`);
  }

  return lines.join("\n");
}

/** The instruction behind the "Analyze" button. */
export function analyzeInstruction(focus: AiFocus, report: Report): string {
  const service = focus.serviceName ? findService(focus.serviceName) : undefined;
  if (service) return getT().ai.analyzeService(service.displayName, service.name);
  const app = focus.appKey ? report.apps.find((a) => a.key === focus.appKey) : undefined;
  if (app) {
    return getT().ai.analyzeApp(app.displayName);
  }
  return getT().ai.instructions[focus.view];
}

/** Suggestion chips shown in the empty panel (in the user's language). */
export const suggestions = (view: View): string[] => getT().ai.suggestions[view];

const VIEW_LABEL: Record<View, string> = {
  overview: "the overview (health, gauges, top consumers)",
  apps: "the list of apps and their processes",
  memory: "the memory breakdown",
  storage: "disk space usage (folder sizes, largest files)",
  system: "hardware and software inventory",
  crashes: "the crash investigation (blue screens and unexpected shutdowns from the Windows event logs, with the events just before each one)",
  activity: "the activity history (problems, resolutions, actions)",
  services: "the list of Windows services",
  updates: "installed software and available updates",
  insights: "Vigil's observations",
  learn: "the glossary",
  timeline: "the timeline of the past hours/days (load over time, slowdowns and their causes)",
  weekly: "the weekly report (the past week summarised, with recommendations)",
};

/** Background work forced on the PC (IT agents, Windows maintenance), in English for the model. */
function backgroundLines(report: Report): string[] {
  const bg = report.background;
  if (!bg) return [];
  const name = (b: Background) => (b.via && b.via !== b.activity ? `${b.via} → ${b.activity}` : b.activity);
  const out = [
    `Background work forced on the PC (IT agents, Group Policy, installers, Windows maintenance): CPU ${pct(bg.cpu, 1)}, disk ${rate(bg.disk)}` +
      (bg.main ? `, mostly ${name(bg.main)}` : "") +
      `; ordinary background services: CPU ${pct(bg.serviceCpu, 1)}.`,
  ];
  if (bg.episode) {
    out.push(
      `Background episode in progress since ${Math.max(1, Math.round((report.timestampMs - bg.episode.from) / 60_000))} min: ${name(bg.episode.main)} (${bg.episode.process}), started by IT or Windows; the user usually cannot stop it.`,
    );
  }
  const managed = report.apps.filter((a) => a.background && a.background.activity !== "service" && (a.cpu >= 1 || a.diskRead + a.diskWrite >= 1024 * 1024));
  if (managed.length) out.push(`Busy background apps: ${managed.map((a) => `${a.displayName} [${name(a.background!)}] CPU ${pct(a.cpu, 1)}`).join("; ")}`);
  return out;
}

function appLine(a: AppGroup): string {
  return [
    a.displayName + (a.background ? ` [background: ${a.background.activity}]` : ""),
    a.category,
    a.processCount,
    pct(a.cpu, 1),
    bytes(a.memory),
    bytes(a.virtualMemory),
    rate(a.diskRead + a.diskWrite),
  ].join(" | ");
}

function trend(history: HistoryPoint[], pick: (h: HistoryPoint) => number): string {
  if (history.length < 5) return "";
  const values = history.map(pick);
  const avg = values.reduce((s, v) => s + v, 0) / values.length;
  const max = Math.max(...values);
  const minutes = Math.max(1, Math.round((history[history.length - 1].t - history[0].t) / 60000));
  return `; over the last ${minutes} min: average ${pct(avg)}, peak ${pct(max)}`;
}

/** Disk scan results, with the user's profile folder masked. */
function storageLines(): string[] {
  const scan = scanStore.get();
  if (scan.phase !== "done" || !scan.summary) return ["Disk scan: none has been run yet."];
  const root = scan.summary.root;
  const out = [
    `Disk scan of ${mask(root.path)}: ${bytes(root.size)}, ${root.files} files, ${root.dirs} folders` +
      (scan.summary.inaccessible ? ` (${scan.summary.inaccessible} folders unreadable without admin rights)` : ""),
    `Biggest folders inside it:`,
    ...scan.topFolders.slice(0, 15).map((d) => `- ${mask(d.path)} | ${bytes(d.size)} | ${d.files} files`),
    `Largest files:`,
    ...scan.largestFiles.slice(0, 15).map((f) => `- ${mask(f.path)} | ${bytes(f.size)}`),
  ];
  return out;
}

/** Replaces C:\Users\name or /home/name with a placeholder. */
function mask(path: string): string {
  return path.replace(/([A-Za-z]:\\Users\\)[^\\"\s]+/g, "%USERPROFILE%").replace(/^\/(home|Users)\/[^/]+/, "~");
}

/** Hardware/software inventory, without private fields; big tables trimmed. */
function systemLines(detailed: boolean): string[] {
  // The health check (verdict, problems, what to plan for) comes first: it is
  // what the user sees at the top of System info.
  const health = cachedHealth();
  const checks = detailed && health ? [...healthLines(health), ""] : [];
  const inv = cachedInventory();
  if (!inv) return checks;
  const out = [...checks, "Hardware & software inventory:"];
  for (const section of inv.sections) {
    for (const g of section.groups) {
      if (!detailed && g.id !== "overview") continue;
      out.push(`[${g.title}]${g.summary ? ` ${g.summary}` : ""}`);
      g.fields.filter((f) => !f.private).forEach((f) => out.push(`- ${f.label}: ${f.value}`));
      if (g.table && detailed) {
        // Installed programs and services are long and rarely useful here.
        if (g.id === "programs" || g.id === "services") {
          out.push(`- (${g.table.rows.length} entries, not listed)`);
        } else if (g.id !== "network") {
          out.push(`- ${g.table.columns.join(" | ")}`);
          g.table.rows.slice(0, 20).forEach((r) => out.push(`- ${mask(r.join(" | "))}`));
        }
      }
    }
  }
  return out;
}

/** The last 24 h of the activity journal, newest last. */
function activityLines(): string[] {
  const since = Date.now() - 24 * 3600_000;
  const events = activity.get().events.filter((e) => e.atMs >= since).slice(-40);
  if (events.length === 0) return ["Activity history: nothing recorded in the last 24 hours."];
  return [
    "Activity history (last 24 h, oldest first):",
    ...events.map(
      (e) =>
        `- ${new Date(e.atMs).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })} [${e.kind}/${e.level}] ${e.title} — ${mask(e.body.split("\n\n")[0])}`,
    ),
  ];
}

/** Running / automatic services, third-party ones and Vigil's advice. */
function servicesLines(): string[] {
  const rows = servicesSnapshot();
  if (rows.length === 0) return ["Services: not loaded."];
  const interesting = rows.filter(
    (s) => s.orphan || s.thirdParty || s.advice?.risk === "safe" || s.advice?.risk === "onDemand" || s.memory > 50 * 1024 * 1024,
  );
  const orphans = rows.filter((s) => s.orphan);
  return [
    `Services: ${rows.length} total, ${rows.filter((s) => s.state === "Running").length} running.`,
    orphans.length
      ? `Orphan services (their program no longer exists; Vigil can delete them after backing up their configuration): ${orphans.map((s) => `${s.displayName} (${s.name})`).join(", ")}.`
      : "No orphan services.",
    "Notable services (display name | name | state | start type | memory | publisher | Vigil's note):",
    ...interesting.slice(0, 40).map(
      (s) =>
        `- ${s.displayName} | ${s.name} | ${s.state} | ${s.startType} | ${s.memory ? bytes(s.memory) + (s.sharedProcess ? " (shared host)" : "") : "-"} | ${s.thirdParty ? "third-party" : "Windows"} | ${s.advice ? s.advice.risk : ""}`,
    ),
  ];
}

/** Everything Vigil knows about one service, without paths or command lines. */
function serviceFocusLines(s: ServiceRow, report: Report): string[] {
  const program = s.binaryPath ? programName(s.binaryPath) : "";
  const out = [
    `Focus service: ${s.displayName} (service name: ${s.name})`,
    s.description ? `Windows' description: ${s.description}` : "Windows' description: none.",
    `State: ${s.state}; starts: ${s.startType}; runs as: ${accountKind(s.account)}`,
    `Publisher: ${s.thirdParty ? "not Microsoft (third-party)" : "Microsoft / Windows"}`,
  ];
  if (program) out.push(`Program file: ${program}${s.sharedProcess ? " (a host shared with other services)" : ""}`);
  if (s.orphan) out.push("Its program no longer exists on disk (orphan service).");
  if (s.pid) {
    const proc = report.apps.flatMap((a) => a.processes.map((p) => ({ a, p }))).find((x) => x.p.pid === s.pid);
    out.push(
      `Its process: ${proc ? `${proc.a.displayName}, ` : ""}memory ${s.memory ? bytes(s.memory) : "unknown"}, CPU ${pct(s.cpu, 1)}` +
        (s.sharedProcess ? " (the shared host process, not this service alone)" : ""),
    );
    if (s.sharedProcess) {
      const others = servicesSnapshot()
        .filter((o) => o.pid === s.pid && o.name !== s.name)
        .map((o) => o.displayName);
      if (others.length) out.push(`Shares its process with: ${others.slice(0, 12).join(", ")}${others.length > 12 ? "…" : ""}`);
    }
  }
  if (s.advice) out.push(`Vigil's note (${s.advice.risk}): ${s.advice.summary} ${s.advice.tip}`);
  else out.push("Vigil has no note on this service.");
  return out;
}

/** The account a service runs as, without a user name. */
function accountKind(account: string): string {
  const a = account.trim();
  if (!a) return "unknown";
  if (/^(LocalSystem|NT AUTHORITY\\|NT SERVICE\\)/i.test(a)) return a;
  return "a user account (name withheld)";
}

/** "C:\Windows\System32\svchost.exe -k netsvcs -p" → "svchost.exe": never a path. */
function programName(binaryPath: string): string {
  const p = binaryPath.trim();
  const exe = p.startsWith('"') ? p.slice(1).split('"')[0] : (p.match(/^.*?\.exe/i)?.[0] ?? p.split(" ")[0]);
  return exe.split(/[\\/]/).pop() ?? "";
}

/** Installed apps with an update (and the user's rules). */
function softwareLines(): string[] {
  const { apps, policies } = softwareSnapshot();
  if (apps.length === 0) return ["Software: not checked yet."];
  const withUpdate = apps.filter((a) => a.hasUpdate);
  return [
    `Installed apps known to package managers: ${apps.length}; with an update: ${withUpdate.length}.`,
    "Updates (name | installed → available | manager | user's rule):",
    ...withUpdate.slice(0, 40).map((a) => {
      const p = policies[`${a.manager}:${a.id}`];
      const rule = !p || p.mode === "latest" ? "latest" : p.mode === "major" ? `stay on ${p.major}.x` : "ignored";
      return `- ${a.name} | ${a.installed_version ?? "?"} → ${a.available_version ?? "?"} | ${a.manager} | ${rule}`;
    }),
  ];
}

/** The period shown in the Timeline view, and the slowdowns found in it. */
function timelineLines(): string[] {
  const tl = timelineSnapshot();
  if (!tl) return ["Timeline: not loaded yet."];
  const at = (ms: number) => new Date(ms).toLocaleString("en-GB", { weekday: "short", hour: "2-digit", minute: "2-digit" });
  const hours = Math.round((tl.to - tl.from) / 3600_000);
  const missing = tl.gaps.reduce((s, g) => s + (Math.min(g.to, tl.to) - Math.max(g.from, tl.from)), 0);
  const measured = tl.points.filter((p) => p.cpu !== null);
  const avg = (f: (p: (typeof measured)[number]) => number | null) =>
    measured.length ? measured.reduce((s, p) => s + (f(p) ?? 0), 0) / measured.length : 0;
  const out = [
    `Timeline of the last ${hours} h (local time), measured ${Math.round((tl.to - tl.from - missing) / 60_000)} min of it:`,
    `Averages: CPU ${pct(avg((p) => p.cpu))}, memory ${pct(avg((p) => p.memory))}, peak CPU ${pct(Math.max(0, ...measured.map((p) => p.cpu ?? 0)))}`,
  ];
  if (!tl.episodes.length) {
    out.push("Slowdowns: none (the PC was never strained for a minute or more).");
    return out;
  }
  out.push(`Slowdowns (${tl.episodes.length}), oldest first:`);
  tl.episodes.slice(-15).forEach((e) => {
    const who = e.culprits.map((c) => `${c.name} (CPU ${pct(c.cpu)}, ${bytes(c.memory)})`).join("; ");
    const bg = e.background ? ` — caused by background work: ${e.background.activity} (${pct(e.background.cpu)} CPU)` : "";
    out.push(`- ${at(e.from)}, ${Math.max(1, Math.round((e.to - e.from) / 60_000))} min, ${e.strains.join("+")}: ${who || "no single app"}${bg}`);
  });
  return out;
}

/** The weekly report on screen: figures, culprits, health, updates, advice. */
function weeklyLines(): string[] {
  const r = shownReport();
  if (!r) return ["Weekly report: none yet."];
  const s = r.stats;
  const day = (ms: number) => new Date(ms).toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" });
  const h = (ms: number) => `${(ms / 3_600_000).toFixed(1)} h`;
  const out = [
    `Weekly report ${day(r.from)} to ${day(r.to - 1)}${r.manual ? " (made on request, last 7 days)" : ""}: verdict ${r.verdict}.`,
    `Measured ${h(s.measuredMs)}; ${s.slowdowns} slowdowns (${h(s.slowdownMs)}); average CPU ${s.avgCpu === null ? "?" : pct(s.avgCpu)}, memory ${s.avgMemory === null ? "?" : pct(s.avgMemory)}; network ${bytes(s.network)}; problems announced ${s.problems}; memory leaks ${s.leaks}.`,
  ];
  if (r.previous) out.push(`Previous week: ${r.previous.slowdowns} slowdowns (${h(r.previous.slowdownMs)}), measured ${h(r.previous.measuredMs)}.`);
  out.push(`Per day (measured / slowed down): ${r.days.map((d) => `${day(d.start)} ${h(d.measuredMs)}/${Math.round(d.slowdownMs / 60_000)} min`).join("; ")}`);
  if (r.culprits.length) out.push(`Most often involved in slowdowns: ${r.culprits.map((c) => `${c.name} (${c.slowdowns}×)`).join(", ")}`);
  if (r.topCpu.length) out.push(`Top CPU (week average): ${r.topCpu.map((a) => `${a.name} ${pct(a.cpu, 1)}`).join(", ")}`);
  if (r.topMemory.length) out.push(`Top memory (average while running): ${r.topMemory.map((a) => `${a.name} ${bytes(a.memory)}`).join(", ")}`);
  if (r.leaks.length) out.push(`Memory leaks: ${r.leaks.map((l) => l.name).join(", ")}`);
  if (r.background?.length)
    out.push(`Forced background work (IT / Windows) this week: ${r.background.map((b) => `${b.activity} ${b.episodes}× (${Math.round(b.ms / 60_000)} min)`).join(", ")}`);
  r.health.forEach((x) => out.push(`Health ${x.status}${x.anticipate ? " (to plan)" : ""}: ${x.title} — ${x.summary}`));
  if (r.updates.length) out.push(`Pending updates (${r.updates.length}): ${r.updates.slice(0, 10).map((u) => `${u.name}${u.important ? " [important]" : ""}`).join(", ")}`);
  if (r.drive) out.push(`System drive: ${bytes(r.drive.free)} free of ${bytes(r.drive.total)}${r.drive.change !== null ? `, ${r.drive.change < 0 ? "lost" : "gained"} ${bytes(Math.abs(r.drive.change))} this week` : ""}.`);
  r.recommendations.forEach((x, i) => out.push(`Recommendation ${i + 1}: ${x.title} — ${x.detail}`));
  return out;
}
