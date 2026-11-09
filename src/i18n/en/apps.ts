// Texts of the apps area. English is the reference; fr/apps.ts mirrors these keys.
export const apps = {
  title: "Apps",
  intro: (apps: number, processes: number) =>
    `${apps} apps running as ${processes} processes. Click a row to see what it is and the processes behind it.`,
  search: "Find an app…",
  sorts: { memory: "Memory", cpu: "Processor", virtualMemory: "Virtual memory", disk: "Disk" },
  /** The sort, inside a sentence ("the biggest apps by …"). */
  sortsInline: { memory: "memory", cpu: "processor", virtualMemory: "virtual memory", disk: "disk" },
  pause: "❚❚ Pause sorting",
  resume: "▶ Resume sorting",
  pauseTip: "Keep rows in place while you read (they still update).",
  resumeTip: "Rows keep their place. Click to sort live again.",
  chart: {
    titles: {
      cpu: "Processor use over time",
      memory: "Memory use over time",
      virtualMemory: "Virtual memory over time",
      disk: "Disk activity over time",
    },
    intro: (count: number, by: string, minutes: number) =>
      `The whole PC and the ${count} biggest apps by ${by}` +
      (minutes > 0 ? `, over the last ${minutes} min` : "") +
      " — since Vigil opened, up to 10 minutes. Hover to compare.",
    collecting: "Collecting a few measurements…",
    label: (title: string, names: string) => `${title} for ${names}`,
    processor: "Processor",
    memory: "Memory",
    appCpuLabel: (name: string) => `${name}: processor use over time`,
    appMemoryLabel: (name: string) => `${name}: memory use over time`,
  },
  columns: {
    app: "App",
    processor: "Processor",
    processorTip: "Share of the whole processor this app uses right now.",
    memory: "Memory",
    memoryTip:
      "RAM used by the app and the helper processes it started (private working set) — the same figure as Task Manager.",
    virtual: "Virtual",
    virtualTip: "Memory the app has reserved. It counts against the commit limit even when not in RAM.",
    disk: "Disk",
    diskTip: "Data read from and written to the drive each second.",
  },
  inChart: "Shown in the chart above",
  askAbout: (name: string) => `Ask AI about ${name}`,
  ramShare: (pct: string, category: string) => `${pct} of your RAM · category: ${category}`,
  categories: {
    browser: "browser",
    communication: "communication",
    office: "office",
    development: "development",
    media: "media",
    security: "security",
    system: "system",
    background: "background",
    other: "other",
  },
  noMatch: (q: string) => `No app matches “${q}”.`,
  proc: {
    endTask: "End task",
    endAppTitle: (name: string) => `End ${name}?`,
    endAppDetail: (name: string, count: number) =>
      `All ${count} of its processes will be closed. Unsaved work in ${name} will be lost.`,
    process: "Process",
    pid: "PID",
    cpu: "CPU",
    memory: "Memory",
    commandLine: "Command line",
    clickToCopy: "Click to copy",
    notAvailable: "Not available (protected process)",
    end: "End",
    endTree: "End tree",
    endOneTitle: (name: string) => `End ${name}?`,
    endOneDetail: (pid: number) => `Process ${pid} will be closed immediately.`,
    endTreeTitle: (name: string) => `End ${name} and everything it started?`,
    endTreeDetail: (pid: number) => `Process ${pid} and all its child processes will be closed immediately.`,
    showMore: (n: number) => `Show ${n} more processes`,
    protectedNote: "Protected Windows processes are never ended.",
    ending: "Ending…",
  },
  /** Result of ending processes (src/lib/control.ts). */
  endResult: {
    ended: (n: number) => `Ended ${n} process${n > 1 ? "es" : ""}.`,
    failed: (n: number) =>
      `${n} could not be ended (they may run as administrator — start Vigil as administrator to end them).`,
    refused: (n: number) => `${n} protected Windows process${n > 1 ? "es were" : " was"} left alone.`,
    nothing: "Nothing to end.",
  },
};
