// Timeline view: what the PC did over the past hours and days.

export const timeline = {
  title: "Timeline",
  subtitle:
    "What your PC did, minute by minute, even while Vigil was in the tray. Click a moment to see what was running then.",
  ranges: { h1: "1 h", h6: "6 h", h24: "24 h", d7: "7 days" },
  rangeLabel: "Period",
  loading: "Reading the history…",
  noData: "Nothing recorded yet for this period. Vigil keeps a sample every 15 seconds while it runs; come back in a few minutes.",
  coverage: (measured: string, total: string) => `Measured ${measured} out of ${total}`,
  slowdownCount: (n: number) => (n === 0 ? "No slowdown" : n === 1 ? "1 slowdown" : `${n} slowdowns`),
  charts: {
    load: "Processor and memory",
    loadHint: "Averages per point. Amber: slowdowns; grey: no measurements (Vigil closed or PC asleep).",
    io: "Disk and network",
    ioHint: "Data read and written on disk, and received + sent on the network, per second.",
    cpu: "Processor",
    memory: "Memory",
    commit: "Virtual memory",
    disk: "Disk",
    network: "Network",
  },
  episodes: {
    title: "Slowdowns",
    hint: "Moments when the PC was strained for at least a minute, and why.",
    none: "No slowdown in this period: the PC kept up.",
    strains: { cpu: "Processor", memory: "Memory", commit: "Virtual memory" },
    show: "Show",
  },
  moment: {
    pick: "Click the chart to see what was running at that moment.",
    pickHint: "Slowdowns are listed below; click one to jump to it.",
    title: (when: string) => when,
    running: "What was running",
    runningHint: "The apps that stood out at that moment (processor, memory, disk or network).",
    events: "In the activity journal around then",
    noEvents: "Nothing recorded in the journal around then.",
    noSample: "No measurement at that moment: Vigil was not running or the PC was asleep.",
    during: "During a slowdown",
    figures: { cpu: "Processor", memory: "Memory", disk: "Disk", network: "Network" },
  },
  gap: "No measurements",
  today: "today",
  yesterday: "yesterday",
  /** Preview data only (the desktop app writes these texts from real measurements). */
  mock: {
    cpu: {
      title: "Processor saturated",
      detail: (level: string, minutes: string, who: string) =>
        `The processor averaged ${level} for ${minutes}, mostly because of ${who}.`,
    },
    memory: {
      title: "Memory almost full",
      detail: (level: string, minutes: string, who: string) =>
        `Memory was ${level} full for ${minutes}. The biggest users: ${who}.`,
    },
    commit: {
      title: "Virtual memory near its limit",
      detail: (level: string, minutes: string, who: string) =>
        `Reserved memory reached ${level} of its limit for ${minutes}; apps may have failed to open. The biggest users: ${who}.`,
    },
  },
};
