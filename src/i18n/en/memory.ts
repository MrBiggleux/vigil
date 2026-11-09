// Texts of the memory area. English is the reference; fr/memory.ts mirrors these keys.
export const memory = {
  title: "Memory",
  intro: (total: string, pct: string, share: string) => `You have ${total} of RAM. ${pct} is in use — ${share} of it.`,
  segments: {
    apps: { label: "Apps", explain: "Memory your apps are actively using (their working sets)." },
    kernel: { label: "Windows & drivers", explain: "Memory used by Windows itself and hardware drivers." },
    other: { label: "Other in use", explain: "Shared memory, compressed memory and system bookkeeping." },
    free: {
      label: "Available",
      explain: "Ready for new work. Part of it may hold cached files, handed back instantly when needed.",
    },
  },
  whereTitle: "Where your RAM goes",
  whereTip: "Physical memory, split by who is using it. Similar to RAMMap's 'Use Counts' view, simplified.",
  commit: {
    title: "Virtual memory (commit)",
    tip: "Total memory apps have reserved. Windows must be able to back every reservation with RAM or the page file.",
    ramMarker: "Size of your RAM",
    reserved: (v: string) => `${v} reserved`,
    formula: (ram: string, pageFile: string, limit: string) => `RAM ${ram} + page file ${pageFile} = limit ${limit}`,
    plenty: "Plenty of headroom: apps can reserve more memory without trouble.",
    close: "Getting close to the limit. If it fills up, apps may fail to open or crash with 'out of memory' errors.",
    almost: "Almost at the limit. Close apps now to avoid crashes.",
    marker: "The marker shows the size of your RAM: anything reserved beyond it can only live in the page file.",
    peak: "Peak since start-up",
    fileCache: "File cache",
    threads: "Threads",
    handles: "Handles",
  },
  swap: {
    title: "Swap",
    text: (used: string, total: string) =>
      `${used} of ${total} of swap is in use. Swap is disk space used as overflow when RAM runs short. Detailed virtual memory figures are available on Windows.`,
  },
  biggest: {
    title: "Biggest memory users",
    tip: "Solid bar: physical memory (RAM) in use. Light bar: memory reserved (virtual).",
  },
};
