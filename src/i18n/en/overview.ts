// Texts of the overview area. English is the reference; fr/overview.ts mirrors these keys.
export const overview = {
  analyzeWithAi: "Analyze with AI",
  status: { busy: "Busy", hot: "Very high" },
  cpu: {
    title: "Processor",
    tip: "How hard the processor is working right now. Sustained values above 80% make everything feel slow.",
    allCoresFree: (cores: number) => `All ${cores} cores have spare capacity.`,
    busyCores: (busy: number, cores: number) => `${busy} of ${cores} cores are more than half busy.`,
  },
  memory: {
    title: "Physical memory",
    tip: "RAM: the fast memory apps use for what they are working on. Above ~85%, Windows starts pushing data to the disk.",
    inUse: (used: string, total: string) => `${used} of ${total} in use`,
    available: (free: string) => `${free} available`,
  },
  virtual: {
    title: "Virtual memory",
    swapTitle: "Swap",
    tip: "Memory apps have reserved (RAM + page file). If it reaches the limit, apps crash or refuse to open.",
    swapTip: "Memory pushed out to disk because RAM was short.",
    reserved: (v: string) => `${v} reserved`,
    limit: (v: string) => `limit ${v}`,
    swapUsed: (used: string, total: string) => `${used} of ${total} used`,
  },
  disk: {
    title: "Disk activity",
    tip: "Data apps read from and write to your drives each second. Long bursts make apps slow to open and save.",
    readWritten: (read: string, written: string) => `${read} read · ${written} written`,
    busiest: (name: string) => `Busiest: ${name}`,
    quiet: "Nothing is using the disk much.",
  },
  network: {
    title: "Network",
    tip: "Data received and sent each second by the whole PC (Internet and local network), and the app using it most.",
    tipConnections:
      "Data received and sent each second by the whole PC. Per-app figures need Windows' network tracing (Vigil run as administrator); meanwhile the app with the most open connections is shown.",
    receivedSent: (down: string, up: string) => `${down} received · ${up} sent`,
    busiest: (name: string) => `Busiest: ${name}`,
    mostConnections: (name: string, n: number) => `Most connections: ${name} (${n})`,
    quiet: "Nothing is using the network much.",
  },
  consumers: {
    title: "Who is using what",
    memory: "Memory",
    processor: "Processor",
    allApps: "All apps →",
    cpu: "CPU",
  },
  noticed: {
    title: "What Vigil noticed",
    allInsights: "All insights →",
    none: "Nothing worth worrying about right now.",
  },
  hero: {
    uptime: (d: string) => `on for ${d}`,
  },
  away: {
    happened: (n: number) => `${n} thing${n > 1 ? "s" : ""} happened while you were away`,
    problems: (n: number) => ` — ${n} problem${n > 1 ? "s" : ""}`,
    latest: (title: string, ago: string) => ` Latest: ${title} (${ago})`,
    see: "See activity →",
  },
  toast: { dismiss: "Dismiss" },
  insightCard: {
    severity: { critical: "Needs attention", warning: "Worth a look", info: "Good to know" },
    askTitle: "Ask the AI about this",
    ask: "Ask AI",
  },
  /** Preview data (src/lib/mock.ts), shown when the UI runs in a browser. */
  mock: {
    apps: {
      chrome: {
        description: "Web browser. Each tab and extension runs in its own process, which is why you see many of them.",
        tip: "Close tabs you are not using, or turn on Memory Saver in Chrome settings → Performance.",
      },
      vmmem: {
        name: "Virtual machines (WSL / Docker)",
        description: "Memory and processor used by a Linux virtual machine — WSL or Docker Desktop.",
        tip: "Limit it with a .wslconfig file (memory=4GB), or run 'wsl --shutdown' when you are done.",
      },
      teams: {
        description: "Chat and meetings. Built on web technologies, so it behaves a lot like a browser.",
        tip: "Teams often holds 1–2 GB. Fully quitting and restarting it once a day releases memory it no longer needs.",
      },
      devenv: { description: "Full IDE. Loading large solutions and background analysis use a lot of memory." },
      defender: {
        description: "Scans files as they are opened or written. Builds and package installs trigger lots of scanning.",
        tip: "If it is busy during builds, ask IT whether your source and package folders can be excluded from real-time scanning.",
      },
      node: { description: "Runs JavaScript tools: dev servers, Angular/React builds, language servers…" },
      code: { description: "Code editor. Extensions and language servers each add their own processes." },
      outlook: { description: "Email and calendar. Indexes and syncs your mailbox in the background." },
      compression: {
        name: "Memory compression",
        description: "Windows squeezes rarely used memory here instead of writing it to disk. Large values mean RAM is tight.",
      },
      svchost: {
        name: "Windows services",
        description: "A shared container that runs dozens of Windows services (updates, networking, audio…).",
      },
      dwm: {
        name: "Desktop Window Manager",
        description: "Draws everything you see on screen, including transparency and animations.",
      },
      explorer: { name: "Windows Explorer", description: "The taskbar, Start menu and file windows." },
      onedrive: { description: "Keeps your files in sync with the cloud. Busy while uploading or downloading." },
      search: {
        name: "Windows Search indexer",
        description: "Builds an index of your files so search is fast. Busy after many files change.",
      },
      spotify: { description: "Music streaming." },
    },
    summary: (memory: string, share: string, cpu: string | null, processes: number) =>
      `Holds ${memory} of memory (${share} of your RAM)` +
      (cpu ? ` and uses ${cpu} of the processor` : " and is barely using the processor") +
      (processes > 1 ? `, spread over ${processes} processes.` : "."),
    memoryTight: {
      title: "Memory is getting tight",
      detail: (used: string, total: string, pct: string) =>
        `${used} of your ${total} of memory is in use (${pct}). When memory runs out, Windows moves data to the disk, which is far slower — this is the most common reason a computer feels sluggish.`,
      suggestion: (list: string[]) => `Close what you are not using. The biggest right now: ${list.join(" and ")}.`,
    },
    defenderBusy: {
      title: "Microsoft Defender Antivirus keeps the processor busy",
      detail: (pct: string) =>
        `It has used ${pct} of the processor on average for the last 60 seconds. Scans files as they are opened or written. Builds and package installs trigger lots of scanning.`,
    },
    appMemory: {
      title: (name: string, memory: string) => `${name} holds ${memory} of memory`,
      detail: (share: string, processes: number) =>
        `That is ${share} of your RAM${processes > 1 ? `, spread over ${processes} processes` : ""}.`,
    },
    chromeProcesses: {
      title: "Google Chrome runs 34 processes",
      detail:
        "Modern apps split themselves into many small processes (one per tab, extension or plugin) so that one crash does not take everything down. Each one has its own overhead, so they add up.",
    },
    health: { headline: "Your PC is busy", subline: "Memory is getting tight." },
  },
};
