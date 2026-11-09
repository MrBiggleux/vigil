// Turns the live report into a compact, privacy-conscious text block for the
// AI. The exact same text is shown to the user under "Data sent", so there are
// no surprises about what leaves the machine.
//
// Deliberately NOT included: machine name, executable paths, command lines,
// user names.

import type { View } from "../components/Sidebar";
import type { HistoryPoint } from "../hooks/useReport";
import { bytes, duration, pct, ratio, rate } from "./format";
import type { AppGroup, Report } from "./types";
import { scanStore } from "./scanStore";
import { cachedInventory } from "./inventory";
import { activity } from "./activity";
import { servicesSnapshot } from "./servicesStore";
import { softwareSnapshot } from "./softwareStore";

export interface AiFocus {
  view: View;
  appKey?: string;
}

export const SYSTEM_PROMPT = `You are the performance assistant built into Vigil, a desktop app that explains in plain English why a computer is slow. The user is usually a professional on a work laptop, not necessarily a systems expert.

You receive live measurements inside <vigil_data> tags. Base every statement on that data; if something cannot be known from it, say so rather than guessing. Process names are given as recognised by Vigil.

How to answer:
- Start with a one or two sentence verdict: what is (or is not) slowing the computer down.
- Then give concrete, prioritised actions the user can take today, each with the expected benefit (e.g. "frees about 3 GB").
- Explain jargon in a few words when you use it.
- Flag actions that need administrator rights or IT approval on a managed work computer, and never suggest disabling security software.
- Do not recommend ending Windows system processes.
- Use short Markdown: a few headings or a numbered list, no tables unless comparing several apps. Aim for under 250 words unless the user asks for more.`;

const MAX_APPS: Record<View, number> = { overview: 12, apps: 25, memory: 15, storage: 5, system: 5, insights: 10, activity: 8, services: 5, updates: 5, learn: 6 };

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
  const busyDisk = report.apps.filter((a) => a.diskRead + a.diskWrite >= 5 * 1024 * 1024).slice(0, 6);
  if (busyDisk.length) {
    push(`Disk activity: ${busyDisk.map((a) => `${a.displayName} ${rate(a.diskRead + a.diskWrite)}`).join("; ")}`);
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
  if (focus.view === "activity") {
    push();
    lines.push(...activityLines());
  }
  if (focus.view === "system" || focus.view === "overview") {
    push();
    lines.push(...systemLines(focus.view === "system"));
  }

  const app = focus.appKey ? report.apps.find((a) => a.key === focus.appKey) : undefined;
  if (app) {
    push();
    push(`Focus app: ${app.displayName}`);
    if (app.description) push(`What it is: ${app.description}`);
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
  const app = focus.appKey ? report.apps.find((a) => a.key === focus.appKey) : undefined;
  if (app) {
    return `Look at ${app.displayName}. Is its resource use normal for this kind of app, is it part of why my computer is slow, and what can I do about it?`;
  }
  return INSTRUCTIONS[focus.view];
}

export const SUGGESTIONS: Record<View, string[]> = {
  overview: ["Why does my PC feel slow right now?", "What should I close first?", "Is anything abnormal?"],
  apps: ["Which app is the biggest problem?", "Which of these can I safely close?", "Why so many processes?"],
  memory: ["Do I need more RAM?", "Why is so much memory in use?", "Should I change my page file?"],
  updates: ["Which updates are important?", "Is it safe to update everything now?", "Which apps do I rarely need?"],
  services: ["Which services can I set to Manual?", "What is this third-party service?", "Is anything here slowing my PC?"],
  activity: ["Summarize what happened while I was away", "Is there a pattern in these problems?"],
  system: ["Is this computer good enough for my work?", "What would make it faster?", "Anything outdated or worn out?"],
  storage: ["What can I safely delete?", "Why is this folder so big?", "Is it worth cleaning my temp files?"],
  insights: ["Which of these matters most?", "Explain these observations simply"],
  learn: ["Explain virtual memory with an analogy", "What is the difference between RAM and commit?"],
};

const VIEW_LABEL: Record<View, string> = {
  overview: "the overview (health, gauges, top consumers)",
  apps: "the list of apps and their processes",
  memory: "the memory breakdown",
  storage: "disk space usage (folder sizes, largest files)",
  system: "hardware and software inventory",
  activity: "the activity history (problems, resolutions, actions)",
  services: "the list of Windows services",
  updates: "installed software and available updates",
  insights: "Vigil's observations",
  learn: "the glossary",
};

const INSTRUCTIONS: Record<View, string> = {
  overview: "Analyze my computer's current state. What is slowing it down, if anything, and what should I do first?",
  apps: "Review the apps currently running. Which ones are worth closing or reconfiguring, and why?",
  memory: "Analyze my memory situation. Is memory the bottleneck, where does it go, and how can I free some?",
  updates:
    "Look at my available software updates. Which are worth installing now (security fixes, browsers, runtimes), which can wait, and are there risks (major versions, apps that need closing first)? Mention when IT approval is likely needed on a work PC.",
  services:
    "Review my Windows services. Which running or automatic services are worth setting to Manual or Disabled to save resources, which must I keep, and what do the third-party ones do? Mention when IT approval is likely needed.",
  activity:
    "Summarize what happened on my PC recently from the activity history: what went wrong, what fixed itself, what I did, and whether anything needs attention now.",
  system:
    "Review this computer's hardware and software. Is it adequate for professional work, what is outdated or worn, and what would bring the biggest improvement?",
  storage:
    "Look at what fills my disk. Which folders or files are worth cleaning, which must not be touched, and how (built-in tools first)?",
  insights: "Go through Vigil's observations: which ones matter, which can I ignore, and what should I do?",
  learn: "Based on my current numbers, explain the most important concepts to understand my computer's performance.",
};

function appLine(a: AppGroup): string {
  return [
    a.displayName,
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
  const inv = cachedInventory();
  if (!inv) return [];
  const out = ["Hardware & software inventory:"];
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
    (s) => s.thirdParty || s.advice?.risk === "safe" || s.advice?.risk === "onDemand" || s.memory > 50 * 1024 * 1024,
  );
  return [
    `Services: ${rows.length} total, ${rows.filter((s) => s.state === "Running").length} running.`,
    "Notable services (display name | name | state | start type | memory | publisher | Vigil's note):",
    ...interesting.slice(0, 40).map(
      (s) =>
        `- ${s.displayName} | ${s.name} | ${s.state} | ${s.startType} | ${s.memory ? bytes(s.memory) + (s.sharedProcess ? " (shared host)" : "") : "-"} | ${s.thirdParty ? "third-party" : "Windows"} | ${s.advice ? s.advice.risk : ""}`,
    ),
  ];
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
